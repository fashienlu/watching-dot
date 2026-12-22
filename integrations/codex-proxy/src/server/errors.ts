export type CodexErrorKind =
  | "spawn"
  | "timeout"
  | "protocol"
  | "codex"
  | "client_closed"
  | "unknown";

export class CodexProxyError extends Error {
  readonly kind: CodexErrorKind;
  readonly detail?: string;

  constructor(kind: CodexErrorKind, message: string, options: { cause?: unknown; detail?: string } = {}) {
    super(message);
    this.name = "CodexProxyError";
    this.kind = kind;
    this.detail = options.detail;
    this.cause = options.cause;
  }
}

export interface HttpErrorBody {
  error: {
    message: string;
    type: "invalid_request_error" | "server_error" | "insufficient_quota" | "rate_limit_error";
    code: string;
    param?: string | null;
    detail?: string;
  };
}

export function invalidRequestError(message: string, param?: string): HttpErrorBody {
  return {
    error: {
      message,
      type: "invalid_request_error",
      param: param ?? null,
      code: param ? "missing_required_parameter" : "invalid_request",
    },
  };
}

export function mapErrorToHttp(err: unknown, includeDebugDetail = false): { status: number; body: HttpErrorBody } {
  const proxyError = normalizeError(err);
  const quota = mapQuota(proxyError);
  if (quota) return quota;
  const base = mapKind(proxyError.kind);
  const body: HttpErrorBody = {
    error: {
      message: base.message,
      type: "server_error",
      code: base.code,
    },
  };

  if (includeDebugDetail && proxyError.detail) {
    body.error.detail = proxyError.detail;
  }

  return { status: base.status, body };
}

// Only recognize known upstream error markers. Never copy raw stderr, URLs, or credentials into a client response.
function mapQuota(error: CodexProxyError): { status: number; body: HttpErrorBody } | undefined {
  if (error.kind !== "codex" && error.kind !== "protocol") return undefined;
  const text = [error.message, typeof error.detail === "string" ? error.detail : ""].join("\n");
  const explicitQuota = text.match(/\b(credit_balance_exhausted|organization_spend_limit_exceeded|project_spend_limit_exceeded|api_key_spend_limit_exceeded|organization_usage_limit_exceeded|usage_limit_reached|usage_limit_exceeded|insufficient_quota)\b/i);
  const usage = /(?:you['’]ve hit your usage limit|you have reached your usage limit|you have exceeded your (?:current )?quota)/i.test(text);
  const explicitRate = text.match(/\b(rate_limit_exceeded|slow_down)\b/i);
  const rate = /(?:rate limit (?:reached|exceeded)|too many requests)/i.test(text);
  if (!explicitQuota && !usage && !explicitRate && !rate) return undefined;
  const quota = Boolean(explicitQuota || usage);
  const code = (explicitQuota?.[1] || (usage ? "usage_limit_reached" : explicitRate?.[1] || "rate_limit_exceeded")).toLowerCase();
  const hint = text.match(/\b(?:try again at|resets? at)\s+(\d{1,2}:\d{2}(?:\s?[AP]M)?(?:\s(?:UTC|GMT)(?:[+-]\d{1,2}(?::\d{2})?)?)?)\b/i)?.[1];
  const wait = !hint ? text.match(/\btry again in\s+(\d+(?:\.\d+)?\s+(?:seconds?|minutes?|hours?))\b/i)?.[1] : undefined;
  const suffix = hint ? ` Upstream retry time: ${hint}.` : wait ? ` Upstream retry delay: ${wait}.` : "";
  const message = (quota ? "Codex usage quota is exhausted or an upstream spend limit was reached." : "Codex request rate limit reached.") + suffix;
  return { status: 429, body: { error: { message, type: quota ? "insufficient_quota" : "rate_limit_error", code } } };
}
export function normalizeError(err: unknown): CodexProxyError {
  if (err instanceof CodexProxyError) return err;
  if (!(err instanceof Error)) return new CodexProxyError("unknown", "Unknown error", { detail: String(err) });

  const msg = err.message.toLowerCase();
  if (msg.includes("enoent") || msg.includes("not found")) {
    return new CodexProxyError("spawn", "Codex CLI not found", { cause: err, detail: err.message });
  }
  if (msg.includes("timed out") || msg.includes("timeout")) {
    return new CodexProxyError("timeout", "Codex request timed out", { cause: err, detail: err.message });
  }
  if (msg.includes("json-rpc") || msg.includes("protocol")) {
    return new CodexProxyError("protocol", "Codex app-server protocol error", { cause: err, detail: err.message });
  }
  if (msg.includes("app-server exited") || msg.includes("process is dead")) {
    return new CodexProxyError("codex", "Codex app-server exited before completing the request", { cause: err, detail: err.message });
  }
  return new CodexProxyError("unknown", "Codex subprocess error", { cause: err, detail: err.message });
}

function mapKind(kind: CodexErrorKind): { status: number; message: string; code: string } {
  switch (kind) {
    case "spawn":
      return { status: 502, message: "Codex CLI could not be started", code: "codex_spawn_failed" };
    case "timeout":
      return { status: 504, message: "Codex request timed out", code: "codex_timeout" };
    case "protocol":
      return { status: 502, message: "Codex app-server protocol error", code: "codex_protocol_error" };
    case "codex":
      return { status: 502, message: "Codex app-server failed", code: "codex_app_server_error" };
    case "client_closed":
      return { status: 499, message: "Client closed request", code: "client_closed" };
    case "unknown":
      return { status: 502, message: "Codex subprocess error", code: "codex_subprocess_error" };
  }
}
