import * as requestContent from './request-content.js';
import {importVerified} from './import-once.js';
import * as meter from "./meter.js";
import { recentLimit, startAudit } from "./request-audit.js";
import express from "express";
import { createCipheriv, createDecipheriv, createHash, hkdfSync, randomBytes, randomUUID, timingSafeEqual } from "node:crypto";
import { existsSync, lstatSync, readFileSync, writeFileSync, renameSync, unlinkSync } from "node:fs";
import { isAbsolute } from "node:path";
const efforts = ["low", "medium", "high", "xhigh"];
const zero = () => ({ requests: 0, failed: 0, aborted: 0, inputTokens: 0, outputTokens: 0, reportedTurns: 0, lastAt: null });
const hash = (v) => createHash("sha256").update(v).digest("hex");
const equal = (a, b) => timingSafeEqual(Buffer.from(hash(a), "hex"), Buffer.from(hash(b), "hex"));
const obj = (x) => !!x && typeof x === "object" && !Array.isArray(x);
const idPattern = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const validId = id => id === "legacy-default" || idPattern.test(id);
const totalsOk = (u) => obj(u) && ["requests", "failed", "aborted", "inputTokens", "outputTokens", "reportedTurns"].every(k => Number.isSafeInteger(u[k]) && Number(u[k]) >= 0) && (u.lastAt === null || typeof u.lastAt === "string");
const usageOk = (u) => totalsOk(u) && (u.endpoints === undefined || (obj(u.endpoints) && Object.entries(u.endpoints).every(([name, stats]) => requestRoutes.has(name) && totalsOk(stats) && stats.endpoints === undefined)));
const publicKey = (key, revealable) => ({
    id: key.id, label: key.label, createdAt: key.createdAt, revokedAt: key.revokedAt, usage: key.usage,
    enabled: !key.revokedAt, history: key.history ?? [], revealable: !key.revokedAt && revealable,
});
const managedShape = /^wdp_[A-Za-z0-9_-]{43}$/;
const legacyShape = /^[\x21-\x7e]{1,512}$/;
const sealedShape = (objValue) => obj(objValue) && Object.keys(objValue).length === 4 && objValue.v === 1
    && typeof objValue.iv === "string" && /^[A-Za-z0-9_-]{16}$/.test(objValue.iv)
    && typeof objValue.ct === "string" && /^[A-Za-z0-9_-]{63}$/.test(objValue.ct)
    && typeof objValue.tag === "string" && /^[A-Za-z0-9_-]{22}$/.test(objValue.tag);
const keyAad = (id) => Buffer.from("WatchDog/CodexProxy/managed-key/v1:" + id, "ascii");
function encodeKey(key, id, token) {
    const iv = randomBytes(12);
    const cipher = createCipheriv("aes-256-gcm", key, iv, { authTagLength: 16 });
    cipher.setAAD(keyAad(id));
    const ct = Buffer.concat([cipher.update(token, "ascii"), cipher.final()]);
    return { v: 1, iv: iv.toString("base64url"), ct: ct.toString("base64url"), tag: cipher.getAuthTag().toString("base64url") };
}
function decodeKey(vaultKey, row) {
    if (!sealedShape(row.sealed) || row.revokedAt) return;
    const { iv, ct, tag } = row.sealed;
    let first, last, plain;
    try {
        const decode = (x) => {
            const bytes = Buffer.from(x, "base64url");
            if (bytes.toString("base64url") !== x) throw Error();
            return bytes;
        };
        const d = createDecipheriv("aes-256-gcm", vaultKey, decode(iv), { authTagLength: 16 });
        d.setAAD(keyAad(row.id));
        d.setAuthTag(decode(tag));
        first = d.update(decode(ct));
        last = d.final();
        plain = Buffer.concat([first, last]);
        if (plain.length !== 47 || !managedShape.test(plain.toString("ascii")) || !equal(row.digest, hash(plain))) { plain.fill(0); return; }
        return plain;
    }
    catch { return; }
    finally { first?.fill(0); last?.fill(0); }
}
let current;
let adminServer;
let timer;
export const adminConfig = () => current?.state.config;
export function managedUsage(token) {
    if (!current || !legacyShape.test(token))
        return;
    const digest = hash(token);
    const key = current.state.keys.find(k => !k.revokedAt && equal(k.digest, digest));
    return key && { id: key.id, label: key.label, usage: key.usage };
}
export const legacyUsage = () => current?.state.legacyUsage;
function mark(u) { u.lastAt = new Date().toISOString(); if (current)
    current.dirty = true; }
const requestRoutes = new Set(["/v1/responses","/v1/chat/completions","/api/chat","/api/generate"]);
export function trackUsage(req, res, u, endpoint, keyId) {
    if (!u || !requestRoutes.has(endpoint))
        return;
    const route = (u.endpoints ??= Object.create(null))[endpoint] ??= zero();
    const scopes = [u, route];
    if(current) startAudit(req,res,endpoint,keyId,current.state,()=>{ if(current)current.dirty=true; });
    res.locals.proxyUsages = scopes;
    const note = (field) => { for (const value of scopes) { if (value[field] < Number.MAX_SAFE_INTEGER) ++value[field]; mark(value); } };
    note("requests");
    res.once("finish", () => { if (res.statusCode >= 400 || res.locals.proxyTurnFailed) note("failed"); });
    res.once("close", () => { if (!res.writableFinished) note("aborted"); });
}
export function reportUsage(res, result) {
    if(result.usage)res.locals.tokenStats={usage:result.usage,estimated:result.usageEstimated!==false,usd:result.cost?.total_cost_usd};
    const scopes = res.locals.proxyUsages;
    if (!scopes || !result.usage || result.usageEstimated !== false || res.locals.proxyUsageRecorded)
        return;
    const { inputTokens, outputTokens } = result.usage;
    if (!Number.isSafeInteger(inputTokens) || inputTokens < 0 || !Number.isSafeInteger(outputTokens) || outputTokens < 0)
        return;
    if (!scopes.every(u => Number.isSafeInteger(u.inputTokens + inputTokens) && Number.isSafeInteger(u.outputTokens + outputTokens) && Number.isSafeInteger(u.reportedTurns + 1)))
        return;
    res.locals.proxyUsageRecorded = true;
    res.locals.proxyAuditUsage = {inputTokens,outputTokens,cachedTokens:Number.isSafeInteger(result.usage.cachedInputTokens)?result.usage.cachedInputTokens:null,reasoningTokens:Number.isSafeInteger(result.usage.reasoningOutputTokens)?result.usage.reasoningOutputTokens:null};
    for (const u of scopes) {
        u.inputTokens += inputTokens;
        u.outputTokens += outputTokens;
        ++u.reportedTurns;
        mark(u);
    }
}
export async function startAdmin(defaults, supportedModels, legacyKey) {
    const { CODEX_PROXY_ADMIN_PORT: portText, CODEX_PROXY_ADMIN_STATE: file, CODEX_PROXY_ADMIN_SECRET: secret } = process.env;
    if (!portText && !file && !secret)
        return;
    const port = Number(portText);
    if (!Number.isInteger(port) || port < 1024 || port > 65535 || !file || !isAbsolute(file) || !secret || !/^[A-Za-z0-9_-]{43,128}$/.test(secret) || (legacyKey && equal(secret, legacyKey)))
        throw Error("Invalid or incomplete management environment");
    if (current || adminServer)
        throw Error("Management already started");
    // Derive a separate, versioned sealing key from the protected management secret.
    const vaultKey = Buffer.from(hkdfSync("sha256", Buffer.from(secret, "ascii"),
        Buffer.from("WatchDog/CodexProxy/vault/v1", "ascii"), Buffer.from("managed-key-sealing/aes-256-gcm", "ascii"), 32));
    const models = [...new Set(supportedModels)].slice(0, 100);
    const valid = (x) => obj(x) && typeof x.defaultModel === "string" && models.includes(x.defaultModel)
        && (x.runtime === "pool" || x.runtime === "oneshot") && obj(x.effortByModel)
        && Object.entries(x.effortByModel).every(([m, e]) => models.includes(m) && typeof e === "string" && efforts.includes(e));
    let state = { config: defaults, keys: [], legacyUsage: zero() };
    if (existsSync(file)) {
        const st = lstatSync(file);
        if (!st.isFile() || st.isSymbolicLink() || st.size > 2_000_000)
            throw Error("Invalid management state");
        const parsed = JSON.parse(readFileSync(file, "utf8"));
        if (!obj(parsed) || !valid(parsed.config) || !usageOk(parsed.legacyUsage) || !Array.isArray(parsed.keys) || parsed.keys.length > 256
            || !parsed.keys.every(k => obj(k) && typeof k.id === "string" && validId(k.id) && typeof k.label === "string" && k.label.length <= 80
                && typeof k.digest === "string" && /^[a-f0-9]{64}$/.test(k.digest) && (k.createdAt === null || typeof k.createdAt === "string")
                && (k.revokedAt === null || typeof k.revokedAt === "string") && usageOk(k.usage)))
            throw Error("Invalid management state");
        if (new Set(parsed.keys.map(k => k.id)).size !== parsed.keys.length || new Set(parsed.keys.map(k => k.digest)).size !== parsed.keys.length)
            throw Error("Invalid management state");
        state = parsed;
        state.recent=Array.isArray(state.recent)?state.recent.slice(0,recentLimit):[];
    }
    if (state.legacyMigrated !== true) {
        // Never provision a credential implicitly. The old default must already
        // identify exactly one row. Keep its UUID, revocation and usage untouched.
        if (typeof legacyKey !== "string" || !legacyShape.test(legacyKey))
            throw Error("Legacy identity missing; migration refused");
        const digest = hash(legacyKey);
        const matches = state.keys.filter(row => equal(row.digest, digest));
        if (matches.length === 0 && existsSync(file+".import-once")) importVerified(file,legacyKey,state);
        else if (matches.length !== 1)
            throw Error("Legacy identity unresolved; migration refused");
        // Retain legacyUsage and recent audit rows independently: adding their
        // counters to the managed row could double-count historical requests.
        state.legacyMigrated = true;
    }
    for(const row of state.keys) {
        if(row.history === undefined) row.history=[];
        if(!Array.isArray(row.history) || !row.history.every(e => obj(e) && typeof e.at==="string" &&
          ["enabled","disabled","renamed"].includes(e.action) &&
          (e.action!=="renamed" || (typeof e.from==="string" && typeof e.to==="string"))))
          throw Error("Invalid key history");
    }
    const canReveal = new Set();
    for (const row of state.keys) {
        const verified = decodeKey(vaultKey,row);
        if (verified) { canReveal.add(row.id); verified.fill(0); }
    }
    const legacyRevealable = typeof legacyKey === "string" && legacyShape.test(legacyKey);
    const defaultCanReveal = row => row?.id==="legacy-default" && legacyRevealable && equal(row.digest,hash(legacyKey));
    const displayKey = (row) => publicKey(row, canReveal.has(row.id) || defaultCanReveal(row));
    Object.defineProperty(state,"auditModels",{value:new Set(models),enumerable:false});
    const save = () => {
        const tmp = file + "." + randomUUID() + ".tmp";
        try {
            if (existsSync(file)) {
                const st = lstatSync(file);
                if (!st.isFile() || st.isSymbolicLink())
                    throw Error("Invalid management state");
            }
            const serialized=JSON.stringify(state);
            if(Buffer.byteLength(serialized)>2_000_000) throw Error("Management state size limit");
            writeFileSync(tmp, serialized, { flag: "wx", mode: 0o600, flush: true });
            renameSync(tmp, file);
            if (current) {
                current.dirty = false;
                current.persisted = true;
            }
        }
        catch (e) {
            try {
                unlinkSync(tmp);
            }
            catch { }
            if (current)
                current.persisted = false;
            throw e;
        }
    };
    const app = express();
    app.disable("x-powered-by");
    app.disable("etag");
    app.use((req, res, next) => {
        res.set({ "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" });
        if (req.socket.remoteAddress !== "127.0.0.1" || req.get("host") !== "127.0.0.1:" + port || req.get("origin")) {
            res.status(403).json({ error: "forbidden" });
            return;
        }
        const bearer = req.get("authorization")?.match(/^Bearer ([A-Za-z0-9_-]{43,128})$/)?.[1];
        if (!bearer || !equal(secret, bearer)) {
            res.status(401).json({ error: "unauthorized" });
            return;
        }
        next();
    });
    app.use(express.json({ limit: "16kb" }));
    try{meter.init(file+".metrics.sqlite")}catch{console.warn("WD statistics unavailable")}
    try{await requestContent.init(file+".request-content.sqlite",{known:[secret,legacyKey]})}catch{console.warn("WD request content audit unavailable")}
    // All these routes are behind the localhost admin bearer middleware above.
    const auditKeys=()=>state.keys.map(k=>k.id)
    function auditRoute(path,handler){app.post("/admin/v1/request-content/"+path,async(req,res)=>{
      try{const result=await handler(req.body??{});if(result===null){res.sendStatus(404);return}res.json(result)}
      catch(e){res.sendStatus(e instanceof RangeError?400:503)}
    })}
    auditRoute("settings",b=>{if(!obj(b)||Object.keys(b).length)throw RangeError();return requestContent.settings(auditKeys())})
    auditRoute("configure",b=>requestContent.configure(b,auditKeys()))
    auditRoute("list",b=>requestContent.list(b))
    auditRoute("detail",b=>{if(!obj(b)||Object.keys(b).length!==1)throw RangeError();return requestContent.detail(b.id)})
    app.post("/admin/v1/statistics",(req,res)=>{
        const {from,to,keys=[],models=[],interval="auto"}=req.body??{};
        if(![keys,models].every(a=>Array.isArray(a)&&a.length<=256&&a.every(s=>typeof s==="string"&&s.length<=128)))return res.sendStatus(400);
        try{res.json(meter.query(from,to,keys,models,interval))}catch(e){res.sendStatus(e instanceof RangeError?400:503)}
    });
    app.put("/admin/v1/statistics/tips",(req,res)=>{
        if(typeof req.body?.enabled!=="boolean")return res.sendStatus(400);
        try{res.json({enabled:meter.prefs(req.body.enabled)})}catch{res.sendStatus(503)}
    });
    app.get("/admin/v1/status", (_req, res) => {
        res.json({ config: state.config, supportedModels: models, efforts, keys: state.keys.map(displayKey), legacyUsage: state.legacyUsage, recent: state.recent ?? [], recentLimit, persisted: current?.persisted === true,
            modelCapabilities: "advertised; check the selected model supports the chosen effort" });
    });
    app.put("/admin/v1/config", (req, res) => {
        if (!valid(req.body)) {
            res.status(400).json({ error: "invalid_settings" });
            return;
        }
        const before = state.config;
        state.config = { defaultModel: req.body.defaultModel, runtime: req.body.runtime, effortByModel: { ...req.body.effortByModel } };
        try {
            save();
            res.json({ config: state.config });
        }
        catch {
            state.config = before;
            res.status(503).json({ error: "persistence_failed" });
        }
    });
    app.post("/admin/v1/keys", (req, res) => {
        const label = typeof req.body?.label === "string" ? req.body.label.trim() : "";
        if (!label || label.length > 80 || /[\p{Cc}]/u.test(label)) {
            res.status(400).json({ error: "invalid_label" });
            return;
        }
        if (state.keys.length >= 256) {
            res.status(409).json({ error: "key_capacity" });
            return;
        }
        const token = "wdp_" + randomBytes(32).toString("base64url");
        const key = { id: randomUUID(), label, digest: hash(token), createdAt: new Date().toISOString(), revokedAt: null, usage: zero(), history: [] };
        try {
            key.sealed = encodeKey(vaultKey, key.id, token);
            state.keys.push(key);
            save();
            canReveal.add(key.id);
            res.status(201).json({ key: displayKey(key), token });
        }
        catch {
            if (state.keys.at(-1) === key) state.keys.pop();
            res.status(503).json({ error: "persistence_failed" });
        }
    });
    app.post("/admin/v1/keys/reveal", (req, res) => {
        const id = obj(req.body) && Object.keys(req.body).length === 1 ? req.body.id : undefined;
        if (typeof id !== "string" || (id !== "legacy-default" && !idPattern.test(id))) {
            res.status(400).json({ error: "invalid_key_id" });
            return;
        }
        const legacyRow=state.keys.find(k=>k.id==="legacy-default" && !k.revokedAt);
        if (id === "legacy-default" && defaultCanReveal(legacyRow)) {
            res.json({ token: legacyKey });
            return;
        }
        const row = state.keys.find(k => k.id === id && !k.revokedAt);
        const token = row && decodeKey(vaultKey, row);
        if (!token) { res.status(404).json({ error: "not_found" }); return; }
        try { res.json({ token: token.toString("ascii") }); }
        finally { token.fill(0); }
    });
    app.patch("/admin/v1/keys/:id", (req,res)=>{
        const key=state.keys.find(k=>k.id===req.params.id);
        if(!key) return res.status(404).json({error:"not_found"});
        if(!obj(req.body) || Object.keys(req.body).length===0 || Object.keys(req.body).some(k=>!["enabled","label"].includes(k)))
            return res.status(400).json({error:"invalid_key_update"});
        const hasLabel=Object.hasOwn(req.body,"label"), hasEnabled=Object.hasOwn(req.body,"enabled");
        const label=typeof req.body.label==="string"?req.body.label.trim():"";
        if((hasLabel && (!label || label.length>80 || /[\x00-\x1f\x7f]/.test(label))) ||
          (hasEnabled && typeof req.body.enabled!=="boolean"))return res.status(400).json({error:"invalid_key_update"});
        const before={label:key.label,revokedAt:key.revokedAt,length:key.history.length},at=new Date().toISOString();
        if(hasLabel && key.label!==label){key.history.push({action:"renamed",at,from:key.label,to:label});key.label=label;}
        if(hasEnabled && req.body.enabled===Boolean(key.revokedAt)){
            key.revokedAt=req.body.enabled?null:at;
            key.history.push({action:req.body.enabled?"enabled":"disabled",at});
        }
        try{
            save();
            if(!key.revokedAt && key.sealed){const token=decodeKey(vaultKey,key);if(token){canReveal.add(key.id);token.fill(0);}}
            res.json({key:displayKey(key)});
        }catch{
            key.label=before.label;key.revokedAt=before.revokedAt;key.history.length=before.length;
            res.status(503).json({error:"persistence_failed"});
        }
    });
    app.delete("/admin/v1/keys/:id", (req,res)=>{
        const index=state.keys.findIndex(k=>k.id===req.params.id);
        if(index===-1)return res.status(404).json({error:"not_found"});
        const [key]=state.keys.splice(index,1);
        try {save();canReveal.delete(key.id);res.json({id:key.id,deleted:true});}
        catch {state.keys.splice(index,0,key);res.status(503).json({error:"persistence_failed"});}
    });
    app.use((_req, res) => res.status(404).json({ error: "not_found" }));
    app.use(((err, _req, res, _next) => res.status(err?.status === 413 ? 413 : 400).json({ error: "invalid_request" })));
    save();
    await new Promise((resolve, reject) => {
        const s = app.listen(port, "127.0.0.1", () => { adminServer = s; current = { state, save, destroy: () => vaultKey.fill(0), dirty: false, persisted: true }; resolve(); });
        s.once("error", reject);
    });
    timer = setInterval(() => { if (current?.dirty)
        try {
            current.save();
        }
        catch { } }, 5000);
    timer.unref();
}
export async function stopAdmin() {
    if (timer)
        clearInterval(timer);
    if (current?.dirty)
        try {
            current.save();
        }
        catch { }
    const s = adminServer;
    const release = current?.destroy;
    adminServer = undefined;
    current = undefined;
    if (s)
        await new Promise(r => { s.close(() => r()); s.closeAllConnections?.(); });
    meter.close(); await requestContent.close();
    release?.();
}
//# sourceMappingURL=admin.js.map
