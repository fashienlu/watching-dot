import {normalizeQuota,QuotaNotice} from "./quota-notice.mjs";
import {DatabaseSync} from 'node:sqlite';
import {AsyncLocalStorage} from 'node:async_hooks';
const ctx=new AsyncLocalStorage();
const fields=['inputTokens','cachedInputTokens','outputTokens','reasoningOutputTokens','totalTokens'];
const valid=x=>fields.every(k=>Number.isSafeInteger(x?.[k])&&x[k]>=0)&&x.cachedInputTokens<=x.inputTokens&&x.reasoningOutputTokens<=x.outputTokens;
const zero=()=>Object.fromEntries(fields.map(k=>[k,0]));
export class Turns {
    #threads=new Map();
    fresh(id){if(this.#threads.size>=512)this.#threads.delete(this.#threads.keys().next().value);this.#threads.set(id,{base:zero()})}
    begin(id){
        let t=this.#threads.get(id);
        if(!t){t={base:null};this.#threads.set(id,t)}
        if(t.busy)throw Error("thread already in use");
        t.busy=true;
        let latest=null,ambiguous=false,turn=null;
        return {
            event(e){
                if(e.threadId!==id||!e.turnId||e.turnId===t.previous)return;
                if(turn && turn!==e.turnId){ambiguous=true;return}
                turn=e.turnId;
                const x=e.tokenUsage?.total;
                if(!valid(x)){ambiguous=true;return}
                if(latest && fields.some(k=>x[k]<latest[k])){ambiguous=true;return}
                latest=x;
            },
            finish(turnId){
                const base=t.base;
                t.previous=turnId;
                t.base=!ambiguous&&turn===turnId?latest:null;
                if(!t.base||!base)return null;
                const delta=Object.fromEntries(fields.map(k=>[k,latest[k]-base[k]]));
                return valid(delta)?delta:null
            },
            close(ok){if(!ok)t.base=null;t.busy=false}
        }
    }
}
export function limits(raw){
    const selected=raw?.rateLimitsByLimitId?.codex??raw?.rateLimits;
    if(!selected || selected.limitId&&selected.limitId!=='codex')return null;
    const normalized=normalizeQuota(raw);
    const convert=w=>w&&w.resetsAt<8640000000000?{remaining:w.remainingPercent,reset:w.resetsAt}:null;
    return {five:convert(normalized.fiveHour),week:convert(normalized.weekly)};
}
let db;
const active=new Map();
export function close(){db?.close();db=undefined}
export function init(file){
    close();
    db=new DatabaseSync(file);
    db.exec("PRAGMA busy_timeout=100;CREATE TABLE IF NOT EXISTS facts(id TEXT PRIMARY KEY, at INTEGER NOT NULL, data TEXT NOT NULL);CREATE INDEX IF NOT EXISTS by_time ON facts(at);CREATE TABLE IF NOT EXISTS latest(account TEXT PRIMARY KEY, reset INTEGER NOT NULL);CREATE TABLE IF NOT EXISTS tips(account TEXT, reset INTEGER, threshold INTEGER, PRIMARY KEY(account,reset,threshold));CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY, enabled INTEGER NOT NULL)");
}
export function prefs(enabled){
    if(typeof enabled==='boolean')db.prepare('INSERT OR REPLACE INTO settings VALUES(1,?)').run(+enabled);
    return db.prepare('SELECT enabled FROM settings WHERE id=1').get()?.enabled!==0
}
export function scope(req,res,next){
    if(!db||!res.locals.proxyUsages)return next();
    const account=process.env.WD_QUOTA_ACCOUNT_ID;
    const x={account:/^[a-zA-Z0-9_-]{1,48}$/.test(account??'')?account:null};
    res.locals.meter=x;
    return ctx.run(x,next)
}
/** @param {null|(()=>Promise<string|null>)} [identify] */
export async function boundary(read,work,identify=null){
    const x=ctx.getStore();
    if(!x||x.started)return work();
    x.started=true;
    const auto=!x.account && typeof identify==="function";
    const identity=async()=>{try{return await identify()}catch{return null}};
    if(auto)x.account=await identity();
    const key=x.account??'unknown';
    const group=active.get(key)??new Set();
    if(group.size){x.overlap=true;for(const other of group)other.overlap=true}
    group.add(x);active.set(key,group);
    const snap=async()=>{try{return limits(await read())}catch{return null}};
    x.before=await snap();x.beforeObserved=Date.now();
    try{return await work()}finally{
        x.after=await snap();
        if(auto && (!x.account || x.account!==await identity())){x.account=null;x.before=null;x.after=null;x.beforeObserved=null}
        x.observed=Date.now();group.delete(x);
        if(!group.size)active.delete(key)
    }
}
export function note(x,now=Math.floor(Date.now()/1000)){
    const a=x?.before?.five,b=x?.after?.five;
    if(!x?.account||!b?.reset||b.reset<=now)return '';
    const convert=w=>w?{remainingPercent:w.remaining,resetsAt:w.reset}:null;
    const state=new QuotaNotice();
    db.exec("BEGIN IMMEDIATE");
    try{
        state.last=db.prepare("SELECT reset FROM latest WHERE account=?").get(x.account)?.reset??null;
        for(const r of db.prepare("SELECT threshold FROM tips WHERE account=? AND reset=?").all(x.account,b.reset))state.seen.add(r.threshold);
        const reminder=state.check({fiveHour:convert(a)},{fiveHour:convert(b),weekly:convert(x.after.week)},{enabled:prefs()});
        db.prepare("INSERT OR REPLACE INTO latest VALUES(?,?)").run(x.account,state.last);
        for(const k of reminder?.crossed??[])db.prepare("INSERT OR IGNORE INTO tips VALUES(?,?,?)").run(x.account,b.reset,k);
        db.exec("COMMIT");
        if(!reminder)return '';
    }catch(e){db.exec("ROLLBACK");throw e}
    const fmt=w=>!w?'不可用':w.remaining+'% · 刷新 '+new Date(w.reset*1000).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai',hour12:false})+' 北京时间';
    return '\n\n温馨提示 · 账户共享额度剩余\n五小时 '+fmt(b)+'\n本周 '+fmt(x.after.week)
}
export function save(row,local){
    if(!db)return;
    const x=local.meter;
    const u=local.tokenStats;
    const data={key:row.keyId,model:row.model??row.requestedModel??null,outcome:row.outcome,
        status:local.failureCode??row.http,ms:row.ms,
        kind:valid(u?.usage)?(u.estimated?'estimated':'official'):'unknown',
        tokens:valid(u?.usage)?Object.fromEntries(fields.map(k=>[k,u.usage[k]])):null,
        usd:Number.isFinite(u?.usd)?u.usd:null,account:x?.account??null,concurrent:!!x?.overlap,
        observed:x?.observed??null,beforeObserved:x?.beforeObserved??null,before:x?.before??null,after:x?.after??null};
    db.prepare("INSERT OR IGNORE INTO facts VALUES(?,?,?)").run(row.id,Date.parse(row.at),JSON.stringify(data))
}
export const intervals={auto:0,'5m':300000,'15m':900000,'1h':3600000,'1d':86400000};
export function query(from,to,keys=[],models=[],interval='auto'){
    if(!Number.isSafeInteger(from)||!Number.isSafeInteger(to)||from<0||to<=from||to-from>366*86400000||!Object.hasOwn(intervals,interval))throw RangeError();
    const span=to-from;
    const bucketMs=intervals[interval]||(span<=86400000?300000:span<=3*86400000?900000:span<=30*86400000?3600000:86400000);
    if(Math.ceil(span/bucketMs)>2500)throw RangeError();
    const groups=new Map(),timeline=new Map(),windows=new Map(),history=new Map(),observedModels=new Set(),keySet=new Set(keys),modelSet=new Set(models);
    const validW=w=>w&&Number.isFinite(w.remaining)&&w.remaining>=0&&w.remaining<=100&&Number.isSafeInteger(w.reset)&&w.reset>0;
    const quota=(account,at,snapshot,phase)=>{
        if(!account||!Number.isSafeInteger(at)||at<from||at>=to)return;
        const point={at,phase,snapshot:{five:validW(snapshot?.five)?snapshot.five:null,week:validW(snapshot?.week)?snapshot.week:null}};
        if(!point.snapshot.five&&!point.snapshot.week)return;
        let h=history.get(account);if(!h)history.set(account,h=[]);
        h.push(point);
        if((windows.get(account)?.at??0)<=at)windows.set(account,{account,...point});
    };
    const add=(table,id,base,r)=>{
        const g=table.get(id)??{...base,requests:0,success:0,failed:0,limited:0,ms:0,concurrent:0,unknownPrice:0,usd:0,...zero()};
        g.requests++;g[r.outcome==='ok'?'success':'failed']++;g.limited+=+(r.status===429||r.status==='429');
        g.ms+=r.ms;g.concurrent+=+r.concurrent;
        if(r.usd===null)g.unknownPrice++;else g.usd+=r.usd;
        if(r.tokens)for(const k of fields)g[k]+=r.tokens[k];
        table.set(id,g);
    };
    // Select request-start buckets; separately include actual quota observations of requests spanning the range boundary.
    for(const {at,data} of db.prepare("SELECT at,data FROM facts WHERE at<? AND (at>=? OR CAST(json_extract(data,'$.observed') AS INTEGER)>=?) ORDER BY at").iterate(to,from,from)){
        const r=JSON.parse(data);
        quota(r.account,r.beforeObserved,r.before,'before');
        quota(r.account,r.observed,r.after,'after');
        if(at<from)continue;
        if(typeof r.model==='string'&&r.model)observedModels.add(r.model);else observedModels.add('__unknown__');
        if((keySet.size&&!keySet.has(r.key))||(modelSet.size&&!modelSet.has(r.model??'__unknown__')))continue;
        const day=Math.floor(at/86400000)*86400000, bucket=Math.floor((at+28800000)/bucketMs)*bucketMs-28800000;
        add(groups,JSON.stringify([day,r.key,r.model,r.kind]),{day,key:r.key,model:r.model,kind:r.kind},r);
        add(timeline,JSON.stringify([bucket,r.key,r.model,r.kind]),{at:bucket,key:r.key,model:r.model,kind:r.kind},r);
    }
    const quotaHistory=[...history].map(([account,points])=>{
        points.forEach((p,i)=>p.index=i);points.sort((a,b)=>a.at-b.at||a.index-b.index);
        const total=points.length;
        // Bound response size with timestamped observations only, keeping endpoints. Never estimate or interpolate percentages.
        const sampled=total>2000;
        if(sampled){const step=(total-1)/1999;points=Array.from({length:2000},(_,i)=>points[Math.round(i*step)])}
        return {account,observations:total,sampled,points:points.map(({index,...p})=>p)};
    });
    return {tips:prefs(),groups:[...groups.values()],accounts:[...windows.values()],bucketMs,timeline:[...timeline.values()],quotaHistory,observedModels:[...observedModels].sort()};
}