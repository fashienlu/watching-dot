const eligible=new Set(['obs-camera','obs-desktop','relay','receiver','webdav-c','webdav-d'])
export const live=j=>j.state==='排队中'||j.state==='处理中'
const parent=r=>r.id==='relay'?'obs-camera':r.parentId
const dav=id=>id.startsWith('webdav-')
function reason(row,op,s,bulk){
 if(!row||!s.controls.includes(row.id))return '无控制权限'
 if(bulk&&!eligible.has(row.id))return '不属于常驻服务'
 if((bulk||s.scopeKnown)&&dav(row.id)&&!s.scope?.includes(row.id))return '不在已生效的共享范围'
 if(row.status==='waiting_login')return '等待 Windows 登录'
 if(op==='start'&&row.status==='healthy')return '已在运行'
 if(op==='stop'&&row.status==='stopped')return '已停止'
 if(bulk&&['unknown','unsupported'].includes(row.status))return '状态未确认'
 return ''
}
export function plan(snapshot,op,active=[],single=null){
 const index=new Map(snapshot.services.map(r=>[r.id,r]))
 const seen=new Set(),visiting=new Set(),result=[]
 function add(row){
  if(!row||seen.has(row.id))return
  if(visiting.has(row.id))throw Error('服务依赖存在循环')
  const id=row.id,p=parent(row)
  visiting.add(id)
  if(!single&&p&&eligible.has(row.id))add(index.get(p))
  visiting.delete(id);seen.add(id)
  if(!single&&(!eligible.has(id)||!snapshot.controls.includes(id)||dav(id)&&!snapshot.scope?.includes(id)))return
  const why=active.some(j=>j.id===id&&live(j))?'已在队列':reason(row,op,snapshot,!single)
  result.push({id,op,parent:p,name:dav(id)?'WebDAV 网盘 · '+id.slice(-1).toUpperCase()+' 盘':row.name,bulk:!single,state:why?'跳过':'排队中',why})
 }
 if(single)add(index.get(single));else snapshot.services.forEach(add)
 return result
}
export async function execute(jobs,{status,post,wait,closed=()=>false,now=Date.now}){
 let stop=false
 const failed=new Set()
 async function ready(){
  const deadline=now()+150000
  while(!closed()&&now()<deadline){
   const s=await status()
   if(s.error||!s.at||now()-s.at>20000)throw Error('状态过期，队列已停止')
   if(s.operation?.state!=='working')return s
   await wait()
  }
  throw Error('等待超时，未重复提交')
 }
 for(const j of jobs){
  if(!live(j))continue
  if(stop||closed()){j.state='跳过';j.why='队列已停止';continue}
  try{
   const s=await ready()
   const row=s.services.find(x=>x.id===j.id)
   const p=s.services.find(x=>x.id===j.parent)
   const why=reason(row,j.op,s,j.bulk)
   if(why||parent(row)!==j.parent||j.op!=='stop'&&j.parent&&(failed.has(j.parent)||p?.status!=='healthy')){
    j.state='跳过';j.why=why||'上级服务未就绪或依赖已变更';continue
   }
   if(closed())throw Error('页面已关闭')
   j.state='处理中'
   const ticket=await post(j)
   if(ticket.id!==j.id||ticket.action!==j.op||!ticket.at)throw Error('回执不匹配，请核实')
   const after=await ready(),r=after.operation
   if(!r||r.id!==j.id||r.action!==j.op||r.at<ticket.at||!['done','error'].includes(r.state))throw Error('回执已变化，请核实')
   if(r.state==='error'){j.state='失败';j.why=r.message||'后端操作失败';failed.add(j.id)}
   else{j.state='成功';j.why='后端已确认'}
  }catch(e){j.state='未确认';j.why=e.message;failed.add(j.id);stop=true}
 }
}
