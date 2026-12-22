import {readConversations,sendText} from './conversation.ts'
export type Command={kind:string;sid:string;rev:number;op:string;issued:number;title:string;body:string;silent:boolean;progress:number;picture:string}
export function verifyAck(entry:{id?:string;peer:string;out:boolean;body:string;kind:string;at:number},target:string,c:Command,now:number){
 const token=c.sid+'.'+c.rev
 if(!Number.isSafeInteger(c.issued)||!Number.isSafeInteger(entry.at)||now-c.issued>25||c.issued>now+3||entry.at-c.issued>25)return
 if(entry.id!=='wdack.'+token||entry.peer!==target||entry.out||entry.kind!=='text'||!entry.body.startsWith('WDA1 '))return
 try{
  const a=JSON.parse(entry.body.slice(5))
  if(a.token!==token||a.op!==c.op||!Number.isSafeInteger(a.at)||a.at<c.issued-3||a.at>now+3||now-a.at>20||entry.at<c.issued-3||entry.at>now+3||typeof a.allowed!=='boolean')return
  if(!['posted','removed','ongoing','ongoing-denied','ongoing-ineligible','promoted','blocked','rejected','expired','unconfirmed'].includes(a.status))return
  const live=['live','qa'].includes(c.kind)
  const ok=['end','fail','cancel'].includes(c.op)?a.status==='removed':live?['promoted','ongoing','ongoing-denied','ongoing-ineligible'].includes(a.status):a.status==='posted'
  return {ok,status:String(a.status),allowed:a.allowed,at:Number(a.at)}
 }catch{return}
}
export async function sendNotice(target:string,csrf:string,c:Command,signal:AbortSignal,request?:typeof fetch){
 let after=await sendText(target,'wdnotice.'+c.sid+'.'+c.rev,'WDN1 '+JSON.stringify(c),csrf,signal,request)
 let polls=0
 while(!signal.aborted){
  const p=await readConversations(after,signal,request)
  if(!p.peers.some(d=>d.id===target&&d.paired))throw Error('pair')
  for(const e of p.entries){
   const ack=verifyAck(e,target,c,Math.floor(Date.now()/1000))
   if(ack)return ack
  }
  after=p.next
  if(!p.full)await new Promise(resolve=>setTimeout(resolve,polls++<4?350:1600))
 }
 throw Error('timeout')
}


// The caller owns the authenticated WD administrator session and separate control consent.
// No remote command is executed by this module.
export function mainScreenNotices(peer:string,csrf:string,request:typeof fetch,sessionCode:string,task:string,qa=false){
 if(!/^[a-f0-9]{32}$/.test(peer)||!/^[a-f0-9]{32}$/.test(sessionCode)||!task.trim()||task.length>320)throw Error('invalid session')
 let rev=0,closed=false,pending=false,until=0
 const valid=()=>!qa&&!closed&&rev>0&&performance.now()<until
 async function dispatch(op:'begin'|'update'|'end'|'cancel'|'fail'){
  if(pending||closed||(op==='begin')!==(rev===0))throw Error('invalid lifecycle')
  if(op==='update'&&performance.now()>=until)throw Error('lease expired')
  pending=true
  until=0
  const start=performance.now()
  const command:Command={sid:sessionCode,kind:qa?'qa':'live',op,rev:rev+1,issued:Math.floor(Date.now()/1000),
   title:qa?'WD 通知测试':'正在使用主屏',body:qa?'未操作主屏':task,silent:false,picture:'',progress:-1}
  try{
   const check=await readConversations(0,AbortSignal.timeout(4000),request)
   if(!check.peers.some(d=>d.id===peer&&d.paired))throw Error('unpaired')
   const a=await sendNotice(peer,csrf,command,AbortSignal.timeout(18000),request)
   if(!a.ok)throw Error('unconfirmed')
   rev++
   closed=!['begin','update'].includes(op)
   if(!closed)until=start+30000
   return {...a,rev,notificationLease:valid()}
  }catch(e){closed=true;throw e}
  finally{pending=false}
 }
 return {begin:()=>dispatch('begin'),update:()=>dispatch('update'),end:(reason:'end'|'fail'|'cancel'='end')=>dispatch(reason),valid}
}
