import {note as quotaNote} from "./meter.js";
function reminder(res: import("express").Response,body: Record<string,any>,result: TurnResult) {
    let text="";
    try{text=quotaNote(res.locals.meter)}catch{return ""}
    if(!text)return "";
    if(body.tools?.length || body.tool_choice || body.functions || body.response_format || body.text?.format || body.format){
        if(!res.headersSent)res.setHeader("X-WD-Quota-Notice",encodeURIComponent(text));
        else try{res.addTrailers?.({"X-WD-Quota-Notice":encodeURIComponent(text)})}catch{}
        return "";
    }
    result.text+=text;
    return text;
}
import { adminConfig, reportUsage } from './admin.js';
export function defaultReasoningForRequest(body: Record<string,any>) {
    const declared = [body.reasoning?.effort, body.reasoning_effort, body.options?.reasoning_effort, body.think];
    return declared.some(v => v != null && !['', 'auto', 'default'].includes(String(v).trim().toLowerCase())) ? undefined : 'low';
}
/**
 * Express route handlers for the codex-proxy.
 */

import { Router, type Request, type Response } from "express";
import { v4 as uuid } from "uuid";
import {
  AVAILABLE_MODELS,
  resolveModel,
  chatRequestToOptions,
  responsesRequestToOptions,
  canonicalModelLabel,
  requestedFunctionTool,
  shouldEmulateOperationalTools,
  extractProxyToolCall,
  extractAllProxyToolCalls,
} from "../adapter/openai-to-codex.js";
import {
  turnResultToChatCompletion,
  turnResultToToolCallChatCompletion,
  turnResultToSpecificToolCallChatCompletion,
  turnResultToMultiToolCallChatCompletion,
  makeToolCall,
  makeChatToolCallChunk,
  makeChatCompletionChunk,
  turnResultUsageToOpenAI,
  chunkToSSE,
  SSE_DONE,
  turnResultToResponseObject,
  makeResponseDoneEvent,
  makeResponseStreamEvent,
  makeResponseTextDeltaEvent,
  makeResponseTextDoneEvent,
} from "../adapter/codex-to-openai.js";
import { CodexSubprocess, type CodexSubprocessOptions, type DeltaCallback, type NotificationCallback, type TurnResult } from "../subprocess/manager.js";
import { GLOBAL_CODEX_POOL, type PoolLease } from "../subprocess/pool.js";
import { GLOBAL_CODEX_SESSIONS, stickyPoolStats, type StickySessionRunOptions } from "../subprocess/session-pool.js";
import { isPoolTransportFault } from "../subprocess/fallback.js";
import { resolveRuntime, type RuntimeMode } from "../subprocess/runtime.js";
import { resolveSessionOptions, type ResolvedSessionOptions } from "./sticky-options.js";
import { startSseKeepalive, guardedWrite, createSseKeepaliveComment } from "./keepalive.js";
import { incCounter, observeHistogram, recordFallback, recordRequest, renderMetrics, recordStickySessionMode } from "./metrics.js";
import { CONFIG } from "./config.js";
import { CodexProxyError, invalidRequestError, mapErrorToHttp } from "./errors.js";
import { NAME, VERSION } from "./version.js";
import { annotateTurnUsage } from "./usage.js";
import { pricingSnapshot } from "./pricing.js";
import type { ChatCompletionRequest, ResponseRequest, ModelObject, ModelListResponse } from "../types/openai.js";
import { attachPhaseTracker } from "./phase-tracker.js";
import { createProgressChunk, hasRenderableAssistantContent } from "./progress-utils.js";
import { trace, traceError } from "./trace.js";

type EndpointName = "chat_completions" | "responses";

// ── Model list ───────────────────────────────────────────────────────

const MODEL_CREATED = Math.floor(Date.now() / 1000);

function buildModelList(ids: string[]): ModelListResponse {
  const data: ModelObject[] = ids.map((id) => ({
    id,
    object: "model" as const,
    created: MODEL_CREATED,
    owned_by: "codex-proxy",
  }));
  return { object: "list", data };
}

async function fetchCodexModelIds(): Promise<string[]> {
  const subprocess = new CodexSubprocess();
  try {
    await subprocess.start({ model: CONFIG.defaultModel });
    return await subprocess.listModels();
  } finally {
    subprocess.kill();
  }
}

export function buildHealthPayload() {
  return {
    status: "ok",
    uptime: Math.floor(process.uptime()),
    version: VERSION,
    pool: GLOBAL_CODEX_POOL.stats(),
    sticky_pool: stickyPoolStats(),
  };
}

export function buildVersionPayload() {
  return { name: NAME, version: VERSION };
}

// ── Router factory ───────────────────────────────────────────────────

export function createRouter(): Router {
  const router = Router();

  // Health
  router.get("/health", (_req: Request, res: Response) => {
    res.json(buildHealthPayload());
  });

  router.get("/version", (_req: Request, res: Response) => {
    res.json(buildVersionPayload());
  });

  // Deep health: verifies the codex binary and app-server path with a tiny turn.
  router.get("/healthz/deep", async (_req: Request, res: Response) => {
    const started = Date.now();
    const model = resolveModel(process.env.CODEX_PROXY_HEALTH_MODEL || CONFIG.defaultModel);
    const subprocess = new CodexSubprocess();
    try {
      await subprocess.start({ model, timeoutMs: CONFIG.healthTimeoutMs, initTimeoutMs: CONFIG.initTimeoutMs });
      const result = await subprocess.submitTurn("Reply with OK only.", {
        model,
        timeoutMs: CONFIG.healthTimeoutMs,
        initTimeoutMs: CONFIG.initTimeoutMs,
        turnStartTimeoutMs: CONFIG.turnStartTimeoutMs,
      });
      res.json({ ok: true, status: "ok", model, latency_ms: Date.now() - started, text: result.text.slice(0, 80) });
    } catch (err) {
      const mapped = mapErrorToHttp(err, CONFIG.debug); res.locals.failureCode=mapped.status;
      res.status(503).json({
        ok: false,
        status: "error",
        model,
        latency_ms: Date.now() - started,
        error: mapped.body.error,
      });
    } finally {
      subprocess.kill();
    }
  });

  // Metrics
  router.get("/metrics", (_req: Request, res: Response) => {
    res.set("Content-Type", "text/plain; charset=utf-8");
    res.send(renderMetrics());
  });

  // Models
  // Share overlapping lookups. The next refresh starts a fresh app-server.
  let modelLookup: Promise<string[]> | undefined;
  const handleModels = async (_req: Request, res: Response) => {
    if (CONFIG.advertisedModels.length) {
      res.json(buildModelList(AVAILABLE_MODELS));
      return;
    }
    res.set("Cache-Control", "no-store");
    try {
      modelLookup ??= fetchCodexModelIds().finally(() => { modelLookup = undefined; });
      res.json(buildModelList(await modelLookup));
    } catch (error) {
      const mapped = mapErrorToHttp(error, CONFIG.debug); res.locals.failureCode=mapped.status;
      res.status(mapped.status).json(mapped.body);
    }
  };
  router.get("/models", handleModels);
  router.get("/v1/models", handleModels);

  // Ollama-compatible model discovery and chat.
  router.get("/api/tags", async (_req: Request, res: Response) => {
    try {
      const ids = CONFIG.advertisedModels.length ? AVAILABLE_MODELS :
        await (modelLookup ??= fetchCodexModelIds().finally(() => { modelLookup = undefined; }));
      res.json({ models: ids.map((id) => ({
        name: id, model: id, modified_at: new Date(MODEL_CREATED * 1000).toISOString(),
        size: 0, digest: "", details: { format: "codex", family: "codex", families: ["codex"], parameter_size: "", quantization_level: "" },
      })) });
    } catch (error) {
      const mapped = mapErrorToHttp(error, CONFIG.debug); res.locals.failureCode=mapped.status;
      res.status(mapped.status).json({ error: mapped.body.error.message });
    }
  });

  router.post("/api/show", async (req: Request, res: Response) => {
    const name = req.body?.model || req.body?.name;
    if (typeof name !== "string" || !name) { res.status(400).json({ error: "model is required" }); return; }
    res.json({ modelfile: "", parameters: "", template: "", details: { format: "codex", family: "codex", families: ["codex"], parameter_size: "", quantization_level: "" }, model_info: {}, capabilities: ["completion"] });
  });

  const handleOllama = async (req: Request, res: Response) => {
    const body = req.body;
    const generate = req.path === "/api/generate";
    if (!body || typeof body.model !== "string" || !body.model ||
        (generate ? typeof body.prompt !== "string" : !Array.isArray(body.messages) || !body.messages.length)) {
      res.status(400).json({ error: generate ? "model and prompt are required" : "model and messages are required" }); return;
    }
    if (body.context !== undefined || body.raw === true || body.suffix !== undefined) {
      res.status(400).json({ error: "context, raw mode, and suffix are not supported" }); return;
    }
    if (body.format !== undefined && body.format !== "" && body.format !== "json" &&
        (typeof body.format !== "object" || body.format === null || Array.isArray(body.format))) {
      res.status(400).json({ error: "format must be json or a JSON schema" }); return;
    }
    const source = generate
      ? [...(body.system ? [{ role: "system", content: body.system }] : []),
         { role: "user", content: body.prompt, images: body.images }]
      : body.messages;
    try {
      const messages: ChatCompletionRequest["messages"] = source.map((msg: any) => {
        if (!msg || !["system", "user", "assistant", "tool"].includes(msg.role) ||
            (msg.content != null && typeof msg.content !== "string") ||
            (msg.images !== undefined && (!Array.isArray(msg.images) || msg.images.some((v: unknown) => typeof v !== "string")))) {
          throw new Error("invalid message");
        }
        const calls = Array.isArray(msg.tool_calls) ? msg.tool_calls.map((call: any, i: number) => {
          if (!call?.function?.name || typeof call.function.name !== "string") throw new Error("invalid tool call");
          return { id: call.id || "ollama_call_" + i, type: "function" as const,
            function: { name: call.function.name, arguments: typeof call.function.arguments === "string" ? call.function.arguments : JSON.stringify(call.function.arguments || {}) } };
        }) : undefined;
        const content = msg.images?.length ? [
          { type: "text" as const, text: msg.content || "" },
          ...msg.images.map((image: string) => ({ type: "image_url" as const, image_url: { url: image.startsWith("data:") ? image : "data:image/png;base64," + image } })),
        ] : (msg.content || (calls ? null : ""));
        return { role: msg.role, content, tool_calls: calls, name: msg.tool_name || msg.name, tool_call_id: msg.tool_call_id };
      });
      if (body.tools !== undefined && (!Array.isArray(body.tools) || body.tools.some((tool: any) => tool?.type !== "function" || typeof tool.function?.name !== "string"))) {
        throw new Error("invalid tools");
      }
      const model = resolveModel(body.model.replace(/:latest$/, ""));
      const chat: ChatCompletionRequest = { model, messages, tools: body.tools, stream: body.stream !== false };
      if (body.format === "json") chat.response_format = { type: "json_object" };
      else if (body.format && typeof body.format === "object") chat.response_format = { type: "json_schema", json_schema: { name: "ollama_output", schema: body.format } };
      const { prompt, imageUrls, options } = chatRequestToOptions(chat, {
        timeoutMs: CONFIG.defaultTimeoutMs, initTimeoutMs: CONFIG.initTimeoutMs, turnStartTimeoutMs: CONFIG.turnStartTimeoutMs,
      });
            const session = resolveSessionOptions(req, CONFIG, res.locals.proxyKeyNamespace);
      if (session.kind === "invalid") { res.status(400).json({ error: session.message }); return; }
      const abort = new AbortController();
      res.on("close", () => { if (!res.writableEnded) abort.abort(); });
      const streaming = body.stream !== false;
            options.defaultReasoningEffort = defaultReasoningForRequest(body);
            res.locals.proxyAuditExecution={model,runtime:resolveRuntime(req,CONFIG),effort:options.defaultReasoningEffort ?? adminConfig()?.effortByModel[model],streaming,images:Array.isArray(imageUrls)?imageUrls.length:null};
      const tools = shouldEmulateOperationalTools(chat);
      const started = Date.now();
      const packet = (content: string, done: boolean, toolCalls?: ReturnType<typeof extractAllProxyToolCalls>) => ({
        model: body.model, created_at: new Date().toISOString(),
        ...(generate ? { response: content } : { message: { role: "assistant", content,
          ...(toolCalls?.length ? { tool_calls: toolCalls.map((call) => ({ function: call })) } : {}) } }),
        done, ...(done ? { done_reason: "stop", total_duration: (Date.now() - started) * 1000000 } : {}),
      });
      if (streaming) res.setHeader("Content-Type", "application/x-ndjson");
      const result = await runTurn(prompt, options, resolveRuntime(req, CONFIG), "chat_completions",
        streaming && !tools ? (delta) => { if (!res.writableEnded) res.write(JSON.stringify(packet(delta, false)) + "\n"); } : undefined,
        !streaming, abort.signal, session.options, undefined, imageUrls);
            reportUsage(res, result);
      const toolCalls = extractAllProxyToolCalls(result.text, chat);
      const content = toolCalls.length ? "" : result.text;
      if (streaming) {
        if (tools && (content || toolCalls.length)) res.write(JSON.stringify(packet(content, false, toolCalls)) + "\n");
        res.end(JSON.stringify(packet("", true)) + "\n");
      } else res.json(packet(content, true, toolCalls));
    } catch (error) {
      if (error instanceof Error && ["invalid message", "invalid tool call", "invalid tools"].includes(error.message)) {
        res.status(400).json({ error: error.message }); return;
      }
      const mapped = mapErrorToHttp(error, CONFIG.debug); res.locals.failureCode=mapped.status;
      if (!res.headersSent) res.status(mapped.status).json({ error: mapped.body.error.message });
      else if (!res.writableEnded) res.end(JSON.stringify({ error: mapped.body.error.message }) + "\n");
    }
  };
  router.post("/api/chat", handleOllama);
  router.post("/api/generate", handleOllama);
  // Public price book used for local cost estimates.
  const handlePricing = (_req: Request, res: Response) => {
    res.json({ object: "pricing_book", ...pricingSnapshot() });
  };
  router.get("/pricing", handlePricing);
  router.get("/v1/pricing", handlePricing);

  // Chat completions
  const handleChatCompletions = async (req: Request, res: Response) => {
    const body = req.body as ChatCompletionRequest;
    const reqStart = Date.now();
    const requestId = String(res.locals.requestId || uuid());
    trace("route.chat_completions.enter", { requestId, body, headers: req.headers });
    let status: "ok" | "error" = "error";
    const runtime = resolveRuntime(req, CONFIG);
    trace("route.chat_completions.runtime", { requestId, runtime, configuredRuntime: CONFIG.runtime, allowRuntimeOverride: CONFIG.allowRuntimeOverride });
    const abortController = new AbortController();
    if (!body.messages || !Array.isArray(body.messages) || body.messages.length === 0) {
      res.status(400).json(invalidRequestError("messages array is required", "messages"));
      return;
    }

    const model = resolveModel(body.model);
    const label = canonicalModelLabel(model);
    trace("route.chat_completions.model", { requestId, requestedModel: body.model, resolvedModel: model, label });

    const { prompt, imageUrls, options } = chatRequestToOptions(body, {
      timeoutMs: CONFIG.defaultTimeoutMs,
      initTimeoutMs: CONFIG.initTimeoutMs,
      turnStartTimeoutMs: CONFIG.turnStartTimeoutMs,
    });
    trace("route.chat_completions.options", { requestId, prompt, imageUrls, options, stream: body.stream });
        options.defaultReasoningEffort = defaultReasoningForRequest(body);
        res.locals.proxyAuditExecution={model,runtime,effort:options.defaultReasoningEffort ?? adminConfig()?.effortByModel[model],streaming:body.stream===true,images:Array.isArray(imageUrls)?imageUrls.length:null};
        const session = resolveSessionOptions(req, CONFIG, res.locals.proxyKeyNamespace);
    trace("route.chat_completions.session", { requestId, session });
    if (session.kind === "invalid") {
      recordStickySessionMode(session.options.mode, "rejected");
      incCounter("codex_proxy_errors_total", { endpoint: "chat_completions", model: label });
      res.status(400).json(invalidRequestError(session.message, "X-Codex-Proxy-Session-Key"));
      return;
    }
    recordStickySessionMode(session.options.mode, "accepted");
    setSessionHeaders(res, session.options);
    res.on("close", () => {
      trace("route.chat_completions.close", { requestId, status, writableEnded: res.writableEnded, durationMs: Date.now() - reqStart });
      recordRequest({ endpoint: "chat_completions", model, runtime, status, durationMs: Date.now() - reqStart });
      if (!res.writableEnded) abortController.abort();
    });

    try {
      if (body.stream) {
        trace("route.chat_completions.stream.start", { requestId, model, runtime, session: session.options });
        res.setHeader("Content-Type", "text/event-stream");
        res.setHeader("Cache-Control", "no-cache");
        res.setHeader("Connection", "keep-alive");
        res.setHeader("X-Accel-Buffering", "no");
        res.setHeader("X-Request-Id", requestId);
        res.flushHeaders();
        let lastStreamWrite = Date.now();
        const safeWrite = guardedWrite(
          (chunk) => res.write(chunk),
          () => !res.writableEnded && res.writable,
        );
        safeWrite(":ok\n\n");
        const streamId = requestId;
        const phaseTracker = attachPhaseTracker();
        const keepalive = startSseKeepalive(CONFIG.keepaliveMs, safeWrite, () => lastStreamWrite, (next) => {
          lastStreamWrite = next;
        }, (count) => {
          const phase = phaseTracker.poll();
          if (phase && hasRenderableAssistantContent(phase.text)) {
            return chunkToSSE(createProgressChunk(streamId, model, `${phase.text}\n`));
          }
          return createSseKeepaliveComment(requestId, count);
        });

        const emulateTools = shouldEmulateOperationalTools(body);
        const observeNotification: NotificationCallback = (method, params) => phaseTracker.observe(method, params);
        let result: TurnResult;
        try {
          result = await runTurn(prompt, options, runtime, "chat_completions", emulateTools ? undefined : (delta) => {
            const chunk = makeChatCompletionChunk(streamId, model, delta);
            safeWrite(chunkToSSE(chunk));
            lastStreamWrite = Date.now();
          }, false, abortController.signal, session.options, observeNotification, imageUrls);
        } finally {
          if (keepalive) clearInterval(keepalive);
          phaseTracker.detach();
        }
        status = "ok";
        trace("route.chat_completions.stream.result", { requestId, result });
        annotateTurnUsage(result, prompt, model);
                reportUsage(res, result);
                const tail=reminder(res,body,result);
                if(tail&&!emulateTools)safeWrite(chunkToSSE(makeChatCompletionChunk(streamId, model, tail)));

        const proxyToolCalls = emulateTools ? extractAllProxyToolCalls(result.text, body) : [];
        if (proxyToolCalls.length > 0) {
          for (let i = 0; i < proxyToolCalls.length; i++) {
            const toolCall = makeToolCall(result.turnId, proxyToolCalls[i].name, proxyToolCalls[i].arguments, i);
            const finishReason = i === proxyToolCalls.length - 1 ? "tool_calls" : null;
            safeWrite(chunkToSSE(makeChatToolCallChunk(streamId, model, toolCall, i, finishReason)));
          }
        } else {
          if (emulateTools && result.text) {
            safeWrite(chunkToSSE(makeChatCompletionChunk(streamId, model, result.text)));
          }
          const finalChunk = makeChatCompletionChunk(streamId, model, null, "stop", turnResultUsageToOpenAI(result));
          safeWrite(chunkToSSE(finalChunk));
        }
        safeWrite(SSE_DONE);
        lastStreamWrite = Date.now();
        res.end();

        if (result.durationMs) {
          observeHistogram("codex_proxy_turn_duration_ms", result.durationMs, { model: label });
        }
      } else {
        const result = await runTurn(
          prompt,
          options,
          runtime,
          "chat_completions",
          undefined,
          true,
          abortController.signal,
          session.options,
          undefined,
          imageUrls,
        );
        trace("route.chat_completions.result", { requestId, result });
        annotateTurnUsage(result, prompt, model);
                reportUsage(res, result);
                reminder(res,body,result);
        const requestedTool = requestedFunctionTool(body);
        const proxyToolCalls = extractAllProxyToolCalls(result.text, body);
        const response = proxyToolCalls.length > 1
          ? turnResultToMultiToolCallChatCompletion(result, model, proxyToolCalls)
          : proxyToolCalls.length === 1
            ? turnResultToSpecificToolCallChatCompletion(result, model, proxyToolCalls[0].name, proxyToolCalls[0].arguments)
            : requestedTool
              ? turnResultToToolCallChatCompletion(result, model, requestedTool.function.name)
              : turnResultToChatCompletion(result, model);
        status = "ok";
        trace("route.chat_completions.response", { requestId, requestedTool, proxyToolCalls, response });
        setUsageHeaders(res, result);
        res.json(response);

        if (result.durationMs) {
          observeHistogram("codex_proxy_turn_duration_ms", result.durationMs, { model: label });
        }
      }
    } catch (err) {
            res.locals.proxyTurnFailed = true;
      traceError("route.chat_completions.error", err, { requestId, model, runtime, status });
      incCounter("codex_proxy_errors_total", { endpoint: "chat_completions", model: label });
      if (err instanceof CodexProxyError && err.kind === "client_closed") return;
      const mapped = mapErrorToHttp(err, CONFIG.debug); res.locals.failureCode=mapped.status;
      trace("route.chat_completions.error_mapped", { requestId, mapped, headersSent: res.headersSent, writableEnded: res.writableEnded });
      if (!res.headersSent) {
        res.status(mapped.status).json(mapped.body);
      } else if (!res.writableEnded && res.writable) {
        res.write(`event: error\ndata: ${JSON.stringify(mapped.body)}\n\n`);
        res.write(SSE_DONE);
        res.end();
      }
    }
  };

  router.post("/chat/completions", handleChatCompletions);
  router.post("/v1/chat/completions", handleChatCompletions);

  // Responses API
  const handleResponses = async (req: Request, res: Response) => {
    const body = req.body as ResponseRequest;
    const reqStart = Date.now();
    const requestId = String(res.locals.requestId || uuid());
    trace("route.responses.enter", { requestId, body, headers: req.headers });
    let status: "ok" | "error" = "error";
    const runtime = resolveRuntime(req, CONFIG);
    trace("route.responses.runtime", { requestId, runtime, configuredRuntime: CONFIG.runtime, allowRuntimeOverride: CONFIG.allowRuntimeOverride });
    const abortController = new AbortController();
    if (!body.input) {
      res.status(400).json(invalidRequestError("input is required", "input"));
      return;
    }

    const model = resolveModel(body.model);
    const label = canonicalModelLabel(model);
    trace("route.responses.model", { requestId, requestedModel: body.model, resolvedModel: model, label });

    const { prompt, imageUrls, options } = responsesRequestToOptions(body, {
      timeoutMs: CONFIG.defaultTimeoutMs,
      initTimeoutMs: CONFIG.initTimeoutMs,
      turnStartTimeoutMs: CONFIG.turnStartTimeoutMs,
    });
    trace("route.responses.options", { requestId, prompt, imageUrls, options, stream: body.stream });
        options.defaultReasoningEffort = defaultReasoningForRequest(body);
        res.locals.proxyAuditExecution={model,runtime,effort:options.defaultReasoningEffort ?? adminConfig()?.effortByModel[model],streaming:body.stream===true,images:Array.isArray(imageUrls)?imageUrls.length:null};
        const session = resolveSessionOptions(req, CONFIG, res.locals.proxyKeyNamespace);
    trace("route.responses.session", { requestId, session });
    if (session.kind === "invalid") {
      recordStickySessionMode(session.options.mode, "rejected");
      incCounter("codex_proxy_errors_total", { endpoint: "responses", model: label });
      res.status(400).json(invalidRequestError(session.message, "X-Codex-Proxy-Session-Key"));
      return;
    }
    recordStickySessionMode(session.options.mode, "accepted");
    setSessionHeaders(res, session.options);
    res.on("close", () => {
      trace("route.responses.close", { requestId, status, writableEnded: res.writableEnded, durationMs: Date.now() - reqStart });
      recordRequest({ endpoint: "responses", model, runtime, status, durationMs: Date.now() - reqStart });
      if (!res.writableEnded) abortController.abort();
    });

    try {
      if (body.stream) {
        trace("route.responses.stream.start", { requestId, model, runtime, session: session.options });
        res.setHeader("Content-Type", "text/event-stream");
        res.setHeader("Cache-Control", "no-cache");
        res.setHeader("Connection", "keep-alive");
        res.setHeader("X-Accel-Buffering", "no");
        res.setHeader("X-Request-Id", requestId);
        res.flushHeaders();
        let lastStreamWrite = Date.now();
        const safeWrite = guardedWrite(
          (chunk) => res.write(chunk),
          () => !res.writableEnded && res.writable,
        );
        safeWrite(":ok\n\n");
        const phaseTracker = attachPhaseTracker();

        const respId = `resp_${requestId}`;
        const outputId = `msg_${uuid()}`;

        // response.created
        const partialResponse = {
          id: respId, object: "response", created_at: Math.floor(Date.now() / 1000),
          status: "in_progress", model, output: [],
          instructions: body.instructions ?? null,
          metadata: body.metadata ?? null,
          previous_response_id: body.previous_response_id ?? null,
          temperature: body.temperature ?? null,
          top_p: body.top_p ?? null,
        };
        safeWrite(makeResponseStreamEvent("response.created", { response: partialResponse }));
        lastStreamWrite = Date.now();

        safeWrite(makeResponseStreamEvent("response.in_progress", { response: partialResponse }));
        lastStreamWrite = Date.now();

        // output_item.added
        safeWrite(makeResponseStreamEvent("response.output_item.added", {
          output_index: 0,
          item: { type: "message", id: outputId, role: "assistant", status: "in_progress", content: [] },
        }));
        lastStreamWrite = Date.now();

        safeWrite(makeResponseStreamEvent("response.content_part.added", {
          output_index: 0,
          content_index: 0,
          item_id: outputId,
          part: { type: "output_text", text: "" },
        }));
        lastStreamWrite = Date.now();

        const keepalive = startSseKeepalive(CONFIG.keepaliveMs, safeWrite, () => lastStreamWrite, (next) => {
          lastStreamWrite = next;
        }, (count) => {
          const phase = phaseTracker.poll();
          if (phase && hasRenderableAssistantContent(phase.text)) {
            return makeResponseTextDeltaEvent(0, 0, `${phase.text}\n`, { responseId: respId, itemId: outputId });
          }
          return createSseKeepaliveComment(requestId, count);
        });

        const observeNotification: NotificationCallback = (method, params) => phaseTracker.observe(method, params);
        let result: TurnResult;
        try {
          result = await runTurn(prompt, options, runtime, "responses", (delta) => {
            safeWrite(makeResponseTextDeltaEvent(0, 0, delta, { responseId: respId, itemId: outputId }));
            lastStreamWrite = Date.now();
          }, false, abortController.signal, session.options, observeNotification, imageUrls);
        } finally {
          if (keepalive) clearInterval(keepalive);
          phaseTracker.detach();
        }
        status = "ok";
        trace("route.responses.stream.result", { requestId, result });
        annotateTurnUsage(result, prompt, model);
                reportUsage(res, result);
                const tail=reminder(res,body,result);
                if(tail)safeWrite(makeResponseTextDeltaEvent(0,0,tail,{responseId:respId,itemId:outputId}));

        // output_text.done
        safeWrite(makeResponseTextDoneEvent(0, 0, result.text, { responseId: respId, itemId: outputId }));
        lastStreamWrite = Date.now();

        safeWrite(makeResponseStreamEvent("response.content_part.done", {
          output_index: 0,
          content_index: 0,
          item_id: outputId,
          part: { type: "output_text", text: result.text },
        }));
        lastStreamWrite = Date.now();

        // output_item.done
        safeWrite(makeResponseStreamEvent("response.output_item.done", {
          output_index: 0,
          item: {
            type: "message", id: outputId, role: "assistant", status: "completed",
            content: [{ type: "output_text", text: result.text }],
          },
        }));
        lastStreamWrite = Date.now();

        // response.completed plus response.done alias for newer clients.
        const finalResponse = turnResultToResponseObject(result, model, {
          responseId: respId,
          outputId,
          instructions: body.instructions ?? null,
          metadata: body.metadata,
          previousResponseId: body.previous_response_id,
          temperature: body.temperature ?? null,
          topP: body.top_p ?? null,
        });
        safeWrite(makeResponseStreamEvent("response.completed", {
          response: finalResponse,
        }));
        lastStreamWrite = Date.now();

        safeWrite(makeResponseDoneEvent(finalResponse));
        lastStreamWrite = Date.now();

        res.end();

        if (result.durationMs) {
          observeHistogram("codex_proxy_turn_duration_ms", result.durationMs, { model: label });
        }
      } else {
        const result = await runTurn(
          prompt,
          options,
          runtime,
          "responses",
          undefined,
          true,
          abortController.signal,
          session.options,
          undefined,
          imageUrls,
        );
        trace("route.responses.result", { requestId, result });
        annotateTurnUsage(result, prompt, model);
                reportUsage(res, result);
                reminder(res,body,result);
        const response = turnResultToResponseObject(result, model, {
          instructions: body.instructions ?? null,
          metadata: body.metadata,
          previousResponseId: body.previous_response_id,
          temperature: body.temperature ?? null,
          topP: body.top_p ?? null,
        });
        status = "ok";
        trace("route.responses.response", { requestId, response });
        setUsageHeaders(res, result);
        res.json(response);

        if (result.durationMs) {
          observeHistogram("codex_proxy_turn_duration_ms", result.durationMs, { model: label });
        }
      }
    } catch (err) {
            res.locals.proxyTurnFailed = true;
      traceError("route.responses.error", err, { requestId, model, runtime, status });
      incCounter("codex_proxy_errors_total", { endpoint: "responses", model: label });
      if (err instanceof CodexProxyError && err.kind === "client_closed") return;
      const mapped = mapErrorToHttp(err, CONFIG.debug); res.locals.failureCode=mapped.status;
      trace("route.responses.error_mapped", { requestId, mapped, headersSent: res.headersSent, writableEnded: res.writableEnded });
      if (!res.headersSent) {
        res.status(mapped.status).json(mapped.body);
      } else if (!res.writableEnded && res.writable) {
        res.write(makeResponseStreamEvent("error", mapped.body as unknown as Record<string, unknown>));
        res.end();
      }
    }
  };

  router.post("/responses", handleResponses);
  router.post("/v1/responses", handleResponses);

  return router;
}

function setSessionHeaders(res: Response, options: ResolvedSessionOptions): void {
  if (!options.explicit && options.mode === "pool") return;
  res.setHeader("X-Codex-Proxy-Session-Mode", options.mode);
  if (options.mode === "sticky" && options.sticky) {
    res.setHeader("X-Codex-Proxy-Session-Key-Hash", options.sticky.keyHashShort);
    res.setHeader("X-Codex-Proxy-Session-TTL-Seconds", String(options.sticky.ttlSeconds));
  }
}

function toStickyRunOptions(options: ResolvedSessionOptions): StickySessionRunOptions {
  if (!options.sticky) throw new CodexProxyError("codex", "missing sticky session options");
  return {
    rawKey: options.sticky.rawKey,
    keyHash: options.sticky.keyHash,
    keyHashShort: options.sticky.keyHashShort,
    ttlSeconds: options.sticky.ttlSeconds,
    reset: options.sticky.reset,
    policy: options.sticky.policy,
  };
}

function setUsageHeaders(res: Response, result: TurnResult): void {
  if (!result.usage) return;
  res.setHeader("X-Codex-Proxy-Prompt-Tokens", String(result.usage.inputTokens || 0));
  res.setHeader("X-Codex-Proxy-Completion-Tokens", String(result.usage.outputTokens || 0));
  res.setHeader("X-Codex-Proxy-Total-Tokens", String(result.usage.totalTokens || 0));
  res.setHeader("X-Codex-Proxy-Usage-Estimated", result.usageEstimated ? "true" : "false");
  if (result.cost) res.setHeader("X-Codex-Proxy-Estimated-Cost-Usd", result.cost.total_cost_usd.toFixed(6));
}

async function runTurn(
  prompt: string,
  options: CodexSubprocessOptions,
  runtime: RuntimeMode,
  endpoint: EndpointName,
  deltaCallback?: DeltaCallback,
  allowFallback = true,
  signal?: AbortSignal,
  sessionOptions?: ResolvedSessionOptions,
  notificationCallback?: NotificationCallback,
  imageUrls?: string[],
): Promise<TurnResult> {
  trace("run_turn.enter", { endpoint, runtime, allowFallback, sessionOptions, options, prompt, imageUrls, streaming: Boolean(deltaCallback), signalAborted: signal?.aborted });
  if (sessionOptions?.mode === "sticky" && sessionOptions.sticky) {
    trace("run_turn.decision", { endpoint, decision: "sticky", runtime, sticky: sessionOptions.sticky });
    return runTurnOnce(prompt, options, runtime, deltaCallback, signal, toStickyRunOptions(sessionOptions), notificationCallback, imageUrls);
  }

  const effectiveRuntime: RuntimeMode = sessionOptions?.mode === "stateless" ? "oneshot" : runtime;
  trace("run_turn.decision", { endpoint, decision: "effective_runtime", requestedRuntime: runtime, effectiveRuntime, sessionMode: sessionOptions?.mode });
  try {
    const result = await runTurnOnce(prompt, options, effectiveRuntime, deltaCallback, signal, undefined, notificationCallback, imageUrls);
    trace("run_turn.result", { endpoint, effectiveRuntime, result });
    return result;
  } catch (err) {
    if (
      effectiveRuntime === "pool"
      && allowFallback
      && CONFIG.fallbackOnPoolFailure
      && isPoolTransportFault(err)
    ) {
      traceError("run_turn.pool_failure_fallback", err, { endpoint, options, effectiveRuntime });
      recordFallback("pool_failure");
      incCounter("codex_proxy_errors_total", { endpoint, model: options.model, runtime: "pool" });
      const fallbackResult = await runTurnOnce(prompt, options, "oneshot", deltaCallback, signal, undefined, notificationCallback, imageUrls);
      trace("run_turn.fallback_result", { endpoint, fallbackRuntime: "oneshot", result: fallbackResult });
      return fallbackResult;
    }
    traceError("run_turn.error", err, { endpoint, effectiveRuntime, options });
    throw err;
  }
}

async function runTurnOnce(
  prompt: string,
  options: CodexSubprocessOptions,
  runtime: RuntimeMode,
  deltaCallback?: DeltaCallback,
  signal?: AbortSignal,
  stickySession?: StickySessionRunOptions,
  notificationCallback?: NotificationCallback,
  imageUrls?: string[],
): Promise<TurnResult> {
  trace("run_turn_once.enter", { runtime, stickySession, options, prompt, imageUrls, streaming: Boolean(deltaCallback), signalAborted: signal?.aborted });
  if (stickySession) {
    trace("run_turn_once.sticky.dispatch", { stickySession, options });
    const turn = GLOBAL_CODEX_SESSIONS.runTurn(stickySession, prompt, options, deltaCallback, notificationCallback, imageUrls);
    return await withAbort(turn, signal, () => {
      trace("run_turn_once.sticky.abort", { stickySession, options });
      GLOBAL_CODEX_SESSIONS.abortSession(stickySession, options);
    });
  }

  if (runtime === "oneshot") {
    const subprocess = new CodexSubprocess();
    try {
      trace("run_turn_once.oneshot.start", { options });
      await subprocess.start(options);
      trace("run_turn_once.oneshot.started", { options });
      const turn = deltaCallback
        ? subprocess.submitTurnStreaming(prompt, options, deltaCallback, notificationCallback, imageUrls)
        : subprocess.submitTurn(prompt, options, deltaCallback, notificationCallback, imageUrls);
      const result = await withAbort(turn, signal, () => {
        trace("run_turn_once.oneshot.abort", { options });
        subprocess.kill("SIGTERM", "killed");
      });
      trace("run_turn_once.oneshot.result", { result });
      return result;
    } finally {
      trace("run_turn_once.oneshot.finally_kill", { options });
      subprocess.kill();
    }
  }

  let lease: PoolLease<CodexSubprocess> | null = null;
  try {
    trace("run_turn_once.pool.acquire", { options });
    lease = await GLOBAL_CODEX_POOL.acquire(options);
    trace("run_turn_once.pool.acquired", { lease: { key: lease.key, warm: lease.warm }, options });
    const turn = deltaCallback
      ? lease.worker.submitTurnStreaming(prompt, options, deltaCallback, notificationCallback, imageUrls)
      : lease.worker.submitTurn(prompt, options, deltaCallback, notificationCallback, imageUrls);
    const result = await withAbort(turn, signal, () => {
      trace("run_turn_once.pool.abort", { lease: lease ? { key: lease.key, warm: lease.warm } : null });
      lease?.worker.kill("SIGTERM", "killed");
    });
    trace("run_turn_once.pool.result", { lease: { key: lease.key, warm: lease.warm }, result });
    GLOBAL_CODEX_POOL.release(lease, true);
    lease = null;
    return result;
  } catch (err) {
    traceError("run_turn_once.pool.error", err, { lease: lease ? { key: lease.key, warm: lease.warm } : null, options });
    if (lease) GLOBAL_CODEX_POOL.release(lease, false);
    throw err;
  }
}

function withAbort<T>(operation: Promise<T>, signal: AbortSignal | undefined, onAbort: () => void): Promise<T> {
  trace("with_abort.enter", { hasSignal: Boolean(signal), aborted: signal?.aborted });
  if (!signal) return operation;
  if (signal.aborted) {
    trace("with_abort.already_aborted");
    onAbort();
    return Promise.reject(new CodexProxyError("client_closed", "client_closed"));
  }
  return new Promise<T>((resolve, reject) => {
    const abort = () => {
      trace("with_abort.abort_event");
      onAbort();
      reject(new CodexProxyError("client_closed", "client_closed"));
    };
    signal.addEventListener("abort", abort, { once: true });
    operation.then(
      (value) => {
        signal.removeEventListener("abort", abort);
        resolve(value);
      },
      (err) => {
        signal.removeEventListener("abort", abort);
        reject(err);
      },
    );
  });
}
