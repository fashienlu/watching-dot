import {save as saveMetrics} from "./meter.js";
import { randomUUID } from "node:crypto";
export const recentLimit = 80;
const efforts = ["none","minimal","low","medium","high","xhigh"];
const numeric = (v,min,max) => typeof v === "number" && Number.isFinite(v) && v >= min && v <= max ? v : null;
const integer = (v,min,max) => Number.isInteger(v) ? numeric(v,min,max) : null;
const size = v => Array.isArray(v) ? Math.min(v.length, 100000) : v == null ? 0 : 1;
const mode = (v, set) => set.includes(v) ? v : null;
const bytes = (value, encoding) => typeof value === "string" ? Buffer.byteLength(value, typeof encoding === "string" ? encoding : undefined) : ArrayBuffer.isView(value) ? value.byteLength : 0;
// Only record a new unadvertised GPT label when the resolved route succeeded; never persist free-form client input.
export function effectiveModel(name,advertised,ok){
    return advertised(name) ?? (ok && typeof name==="string" && /^gpt-\d{1,2}\.\d{1,2}(?:-[a-z][a-z0-9-]{0,30})?$/i.test(name)?name:null);
}
export function startAudit(req,res,endpoint,keyId,state,mark) {
    const started = Date.now(), timer = process.hrtime.bigint();
    let outputBytes = 0, done = false;
    const write = res.write, end = res.end;
    let firstByteMs = null;
    const elapsed = () => Number((process.hrtime.bigint()-timer)/1000000n);
    const count = (chunk, enc) => {
        const n = bytes(chunk,enc);
        if(n && firstByteMs===null) firstByteMs=elapsed();
        outputBytes+=n;
    };
    res.write = function(chunk,enc) { count(chunk,enc); return write.apply(this,arguments) };
    res.end = function(chunk,enc) { count(chunk,enc); return end.apply(this,arguments); };
    const finish = aborted => {
        if(done)return;
        done=true;
        const p = req.body ?? {}, o = p.options ?? {}, meta = res.locals.proxyAuditExecution ?? {};
        const advertised = name => typeof name==="string" && name.length<=64 && /^[a-z0-9][a-z0-9._:-]*$/i.test(name) && state.auditModels.has(name) ? name : null;
        const agent = req.get("user-agent") ?? "";
        const family = [["OpenAI SDK",/^(openai|OpenAI\/)/i],["Ollama",/^ollama\b/i],["curl",/^curl\//i],["Python requests",/^python-requests\//i],["Browser",/^mozilla\//i],["Node.js",/^(node|undici)$/i]].find(x=>x[1].test(agent))?.[0] ?? (agent?"Other":null);
        const format = p.text?.format?.type ?? p.response_format?.type ?? p.format;
        const choice = typeof p.tool_choice === "object" && p.tool_choice !== null ? "named" : p.tool_choice;
        const inputSize=(req.auditBodyBytes===undefined ? null : req.auditBodyBytes);
        const row = {id:randomUUID(), keyId, at:new Date(started).toISOString(), endpoint,
            outcome:aborted?"aborted":(res.statusCode>=400 || res.locals.proxyTurnFailed)?"failed":"ok",
            http:res.headersSent?res.statusCode:null, ms:elapsed(), firstByteMs,
            inBytes:inputSize,outBytes:outputBytes, client:family,
            requestedModel:advertised(typeof p.model==="string"?p.model.replace(/:latest$/,""):null),model:effectiveModel(meta.model,advertised,!aborted&&res.statusCode<400&&!res.locals.proxyTurnFailed),
            runtime:mode(meta.runtime,["pool","oneshot"]),effort:mode(meta.effort,efforts),
            requestedEffort:mode(p.reasoning?.effort ?? p.reasoning_effort,efforts),
            stream:typeof p.stream==="boolean"?p.stream:meta.streaming??null,
            format:typeof format==="object" && format!==null?"json_schema":mode(format,["text","json","json_schema","json_object"]),
            toolChoice:mode(choice,["none","auto","required","named"]),
            tools:size(p.tools), items:size(p.messages ?? p.input ?? p.prompt), images:meta.images??null,
            temperature:numeric(p.temperature ?? o.temperature,0,2),topP:numeric(p.top_p ?? o.top_p,0,1),
            maxTokens:integer(p.max_output_tokens ?? p.max_completion_tokens ?? p.max_tokens ?? o.num_predict,0,1e7),
            seed:integer(p.seed ?? o.seed,-2147483648,2147483647),
            parallelTools:typeof p.parallel_tool_calls==="boolean"?p.parallel_tool_calls:null,
            ...res.locals.proxyAuditUsage};
        try{saveMetrics(row,res.locals)}catch{console.warn("WD statistics write unavailable")}
        state.recent ??= [];
        state.recent.unshift(row);
        state.recent.length = Math.min(state.recent.length,recentLimit);
        mark();
    };
    res.once("finish",()=>finish(false));
    res.once("close",()=>{if(!res.writableFinished)finish(true)});
}
