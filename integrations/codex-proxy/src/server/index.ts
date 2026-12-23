import {markAuthorized,captureAuthorized} from './request-content.js';
import {scope} from "./meter.js";
import { startAdmin, stopAdmin, managedUsage, trackUsage, adminConfig } from './admin.js';
import { AVAILABLE_MODELS } from '../adapter/openai-to-codex.js';
import express, { type Express, type Request, type Response, type NextFunction } from "express";
import { timingSafeEqual } from "node:crypto";
import { createServer, type Server } from "node:http";
import { BlockList } from "node:net";
import { v4 as uuid } from "uuid";
import { CONFIG, parseConfig } from "./config.js";
import { createRouter } from "./routes.js";
import { invalidRequestError } from "./errors.js";
import { drainGlobalPool, prewarmGlobalPool } from "../subprocess/pool.js";
import { drainGlobalSessions } from "../subprocess/session-pool.js";
import { trace, traceError } from "./trace.js";

export interface ServerOptions {
  host?: string;
  port?: number;
  maxBodySize?: string;
}

let serverInstance: Server | null = null;

export function createApp(options: Pick<ServerOptions, "maxBodySize"> = {}): Express {
  const app = express();
  app.disable("x-powered-by");
  const lanCidr = process.env.CODEX_PROXY_LAN_CIDR;
  if (lanCidr) {
    if (!CONFIG.apiKey) throw new Error("LAN access requires CODEX_PROXY_API_KEY");
    const allowedSources = new BlockList();
    allowedSources.addAddress("127.0.0.1");
    for (const cidr of lanCidr.split(",")) {
      const [address, prefix] = cidr.trim().split("/");
      allowedSources.addSubnet(address, Number(prefix));
    }
    app.use((req, res, next) => {
      if (req.socket.remoteAddress && allowedSources.check(req.socket.remoteAddress)) {
        next();
        return;
      }
      res.status(403).json({ error: { message: "Source address not allowed", code: "source_not_allowed" } });
    });
  }
  if (CONFIG.cors) {
    app.use((req: Request, res: Response, next: NextFunction) => {
      const origin = req.header("origin");
      if (origin && /^https?:\/\/(localhost|127\.0\.0\.1|\[::1\])(?::\d+)?$/.test(origin)) {
        res.setHeader("Access-Control-Allow-Origin", origin);
        res.setHeader("Vary", "Origin");
        res.setHeader("Access-Control-Allow-Headers", "content-type, authorization, x-request-id, x-codex-proxy-session");
        res.setHeader("Access-Control-Allow-Methods", "GET,POST,OPTIONS");
      }
      if (req.method === "OPTIONS") {
        res.status(204).end();
        return;
      }
      next();
    });
  }
  {

    app.use((req: Request, res: Response, next: NextFunction) => {
      const remoteAddress = req.socket.remoteAddress || "";
      const isLoopback = remoteAddress === "127.0.0.1" || remoteAddress === "::1" || remoteAddress === "::ffff:127.0.0.1";
            if (req.path === "/health" && (req.method === "GET" || req.method === "HEAD")) {
                next();
                return;
            }
            const auth = req.get("authorization");
            const bearer = auth?.match(/^Bearer (\S+)$/i)?.[1];
            const name = req.path.toLowerCase().replace(/\/$/, "");
            const canonical = name === "/responses" || name === "/chat/completions" ? "/v1" + name : name;
            const inference = req.method === "POST" && ["/v1/chat/completions","/v1/responses","/api/chat","/api/generate"].includes(canonical);
            const discovery = (req.method === "GET" && ["/models","/v1/models","/v1/key-info","/api/tags","/v1/pricing","/pricing"].includes(name))
                || (req.method === "POST" && name === "/api/show");
            const managed = (inference || discovery) && bearer ? managedUsage(bearer) : undefined;
            if (managed) {
                markAuthorized(req,res,managed,canonical,inference?adminConfig()?.defaultModel:undefined);
                if (req.method === "GET" && name === "/v1/key-info") {
                    captureAuthorized(req,res);
                    res.set("Cache-Control", "no-store").json({ name: managed.label });
                    return;
                }
                res.locals.proxyKeyNamespace = managed.id;
                if (inference)
                    trackUsage(req, res, managed.usage, canonical, managed.id);
                scope(req,res,next);
                return;
            }
      const body = invalidRequestError("Invalid or missing local API key");
      body.error.code = "invalid_api_key";
      res.set("WWW-Authenticate", "Bearer").status(401).json(body);
    });
  }
  app.use((req: Request, res: Response, next: NextFunction) => {
    const requestId = req.header("x-request-id") || uuid().replace(/-/g, "").slice(0, 24);
    res.locals.requestId = requestId;
    res.setHeader("X-Request-Id", requestId);
    const started = Date.now();
    trace("http.request.start", {
      requestId,
      method: req.method,
      path: req.path,
      originalUrl: req.originalUrl,
      query: req.query,
      headers: req.headers,
      ip: req.ip,
    });
    res.on("finish", () => {
      trace("http.request.finish", {
        requestId,
        method: req.method,
        path: req.path,
        originalUrl: req.originalUrl,
        statusCode: res.statusCode,
        durationMs: Date.now() - started,
        responseHeaders: res.getHeaders(),
      });
      if (CONFIG.debug) {
        console.error(`[codex-proxy] req_id=${requestId} method=${req.method} path=${req.path} status=${res.statusCode} duration_ms=${Date.now() - started}`);
      }
    });
    next();
  });
    app.use(express.json({ limit: options.maxBodySize || CONFIG.maxBodySize, verify(req,_res,buf){(req as import("node:http").IncomingMessage & {auditBodyBytes:number}).auditBodyBytes=buf.length;} }));
  app.use((error:unknown,req:Request,res:Response,next:NextFunction)=>{const e=error as {type?:string};const large=e?.type==="entity.too.large";captureAuthorized(req,res,large?"body-too-large":"invalid-json");if(large||e?.type==="entity.parse.failed"){next(Object.assign(new Error(large?"Request body too large":"Invalid JSON request body"),{status:large?413:400,type:e.type}));return}next(error)});
  app.use((req:Request,res:Response,next:NextFunction)=>{captureAuthorized(req,res);next()});
  app.use(createRouter());
  app.use((_req: Request, res: Response) => {
    const body = invalidRequestError("Not found");
    body.error.code = "not_found";
    res.status(404).json(body);
  });
  return app;
}

export async function startServer(options: ServerOptions = {}) {
  const cfg = parseConfig(process.env);
  const host = options.host || cfg.host;
  const port = options.port ?? cfg.port;
  const app = createApp(options);
    await startAdmin({ defaultModel: cfg.defaultModel, runtime: cfg.runtime, effortByModel: {} }, AVAILABLE_MODELS, CONFIG.apiKey);

  trace("server.start.request", { host, port, options, config: cfg });
  return new Promise<{ app: Express; server: Server; host: string; port: number }>((resolve, reject) => {
    const server = createServer(app);
    serverInstance = server;
    server.once("error", (err) => {
      traceError("server.start.error", err, { host, port });
            void stopAdmin().finally(() => reject(err));
    });
    server.listen(port, host, () => {
      trace("server.start.listen", { host, port });
      prewarmGlobalPool();
      resolve({ app, server, host, port });
    });
  });
}

export async function stopServer(graceMs = CONFIG.shutdownGraceMs): Promise<void> {
    if (!serverInstance) {
        await stopAdmin();
        return;
    }
  trace("server.stop.request", { graceMs });
  const server = serverInstance;
  serverInstance = null;
  drainGlobalPool();
  drainGlobalSessions();

  await new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => {
      server.closeAllConnections?.();
      resolve();
    }, graceMs);
    server.close((err) => {
      clearTimeout(timer);
      if (err) {
        traceError("server.stop.error", err, { graceMs });
                void stopAdmin().finally(() => reject(err));
      } else {
        trace("server.stop.closed", { graceMs });
        resolve();
      }
    });
  });
    await stopAdmin();
}
