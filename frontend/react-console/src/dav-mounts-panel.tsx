import {createPortal} from 'react-dom'
import React,{useCallback,useEffect,useRef,useState} from 'react'
import {Alert,Button,Empty,Form,Input,List,Modal,Popconfirm,Space,Spin,Tag,Typography} from './shadcn-controls'
import {changeMount,changeMountAuth,mountDownload,openMount,readMounts,type Directory,type Mount,type MountOp,type MountSnapshot} from './dav-mounts'

export default function DavMounts({blocked}:{blocked:boolean}){
 const [data,setData]=useState<MountSnapshot>(),[phase,setPhase]=useState<'loading'|'unsupported'|'ready'|'error'>('loading')
 const [error,setError]=useState(''),[notice,setNotice]=useState(''),[path,setPath]=useState(''),[pending,setPending]=useState(false)
 const [authMount,setAuthMount]=useState<Mount>()
 const locked=useRef(false)
 const readAbort=useRef<AbortController|null>(null)
 const [preview,setPreview]=useState<{mount:Mount;parts:string[];title:string;directory?:Directory;error?:string}>()
 useEffect(()=>()=>readAbort.current?.abort(),[])
 async function browse(mount:Mount,parts:string[]=[]){
  readAbort.current?.abort()
  const req=new AbortController();readAbort.current=req
  const current={mount,parts,title:[mount.path,...parts].join("/")};setPreview(current)
  try{const directory=await openMount(mount.id,req.signal,undefined,parts);if(!req.signal.aborted)setPreview({...current,directory})}
  catch(e){if(!req.signal.aborted)setPreview({...current,error:e instanceof Error?e.message:'无法读取目录。'})}
 }
 const refresh=useCallback(async(signal?:AbortSignal)=>{
  try{
   const next=await readMounts(signal)
   if(!signal?.aborted){setData(next);setPhase(next?'ready':'unsupported');setError('')}
  }catch(e){if(!signal?.aborted){setPhase('error');setError(e instanceof Error?e.message:'无法读取共享目录。')}}
 },[])
 useEffect(()=>{const abort=new AbortController();void refresh(abort.signal);return()=>abort.abort()},[refresh])
 async function apply(op:MountOp,input:string){
  if(blocked||locked.current)return
  locked.current=true;setPending(true);setError('');setNotice('')
  try{
   await changeMount(op,input,document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??'')
   if(op==='register')setPath('')
   setNotice(op==='register'?'已登记。登记本身不会开启文件共享。':op==='unregister'?'已移除登记，原文件没有删除。':op==='pause'?'已暂停目录。':'目录服务已运行。')
   await refresh()
  }catch(e){setError(e instanceof Error?e.message:'目录操作未确认。')}finally{locked.current=false;setPending(false)}
 }
 async function applyAuth(op:'override'|'inherit',mount:Mount,credentials?:{username:string;password:string}){
  if(blocked||locked.current)return
  locked.current=true;setPending(true);setError('');setNotice('')
  try{
   await changeMountAuth(op,mount.id,document.querySelector<HTMLMetaElement>('meta[name="console-form"]')?.content??'',credentials)
   setAuthMount(undefined);setNotice('认证方式已更新，目录已暂停，请重新启动后使用。')
   await refresh()
  }catch(e){setError(e instanceof Error?e.message:'认证方式修改未确认。')}finally{locked.current=false;setPending(false)}
 }
 if(phase==='unsupported')return <Alert type="info" message="此后端未提供共享目录管理接口。"/>
 if(phase==='loading')return <Spin size="small"/>
 if(data?.directoryPolicyReady===false)return <section aria-label="WebDAV 共享目录">

  <Alert type="info" showIcon message="未配置可添加的目录" description="先在 Big 上指定允许共享的目录。"/>
 </section>
 return <section aria-label="WebDAV 共享目录">

  {error&&<Alert type="warning" showIcon message={error} />}
  {notice&&<Typography.Paragraph role="status">{notice}</Typography.Paragraph>}
  {phase==='error'?<Button onClick={()=>void refresh()}>重新读取</Button>:<>
   {!data?.transportReady&&<Typography.Paragraph type="secondary">可登记获准目录；实际共享尚未接通。</Typography.Paragraph>}
   {document.getElementById('share-actions')&&createPortal(<button className="ios-primary" disabled={blocked||pending} onClick={()=>{const form=document.querySelector<HTMLDetailsElement>('#add-share');if(form){form.open=true;form.scrollIntoView({block:'center'});form.querySelector('input')?.focus()}}}>＋ 添加挂载</button>,document.getElementById('share-actions')!)}
   <details id="add-share"><summary>登记目录</summary><Form layout="vertical" onFinish={()=>void apply('register',path)}>
    <Form.Item label="Big 上的目录" htmlFor="wd-extra-folder" extra="只可登记 Big 已批准的目录。">
     <Input id="wd-extra-folder" value={path} placeholder={'例如 D:\\ConfigBackups'} maxLength={2048} onChange={e=>setPath(e.target.value)}/>
    </Form.Item>
    <Button htmlType="submit" type="primary" disabled={blocked||!path.trim()} loading={pending}>添加路径</Button>
   </Form></details>
   <List size="small" dataSource={data?.mounts??[]} locale={{emptyText:<Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="尚未登记共享目录"/>}} renderItem={mount=><List.Item key={mount.id}>
    <Space wrap><strong>{mount.path.split(/[\\/]/).pop()}</strong><Typography.Text style={{overflowWrap:'anywhere'}}>{mount.path}</Typography.Text><Tag>{mount.state==='fault'?'挂载故障':mount.state==='unverified'?'身份未确认':mount.sharing?'共享中':!data?.transportReady?'仅登记':mount.workerReady===undefined?'状态未确认':'未共享'}</Tag>
     {mount.authMode&&<Tag>{mount.authMode==='windows'?'Windows 账户':mount.authMode==='override'?'独立账户':'认证方式未确认'}</Tag>}
     {mount.url&&<div style={{maxWidth:'100%',overflowWrap:'anywhere'}}><Typography.Text>私网 HTTPS 地址：</Typography.Text><Input aria-label="WebDAV 私网地址" readOnly value={mount.url} onFocus={e=>e.currentTarget.select()}/><Typography.Paragraph type="secondary">复制到备份软件，使用此目录所选账户登录。</Typography.Paragraph></div>}
     {data?.transportReady&&data.controlsReady&&mount.workerReady!==undefined&&<Space wrap aria-label="目录操作">
      <Button size="small" disabled={blocked||pending||mount.workerReady||mount.state==='unverified'||mount.state==='fault'} onClick={()=>void apply('start',mount.id)}>启动</Button>
      <Button size="small" disabled={blocked||pending||!(mount.enabled??mount.workerReady)} onClick={()=>void apply('pause',mount.id)}>暂停</Button>
      <Button size="small" disabled={blocked||pending||!(mount.enabled??mount.workerReady)||mount.state==='unverified'||mount.state==='fault'} onClick={()=>void apply('restart',mount.id)}>重启</Button>
      <Button size="small" disabled={blocked||pending||!mount.workerReady} onClick={()=>void browse(mount)}>打开目录</Button>
      {mount.authMode&&<Button size="small" disabled={blocked||pending} onClick={()=>setAuthMount(mount)}>设置独立账户</Button>}
      {mount.authMode==='override'&&<Popconfirm title="恢复 Windows 登录账户？" description="此目录将暂停，需要重新启动。不会更改 Windows 密码。" okText="恢复" cancelText="取消" onConfirm={()=>applyAuth('inherit',mount)}><Button size="small" disabled={blocked||pending}>恢复继承</Button></Popconfirm>}
     </Space>}
     <Popconfirm title="移除这条登记？" description="不会删除目录或文件。" okText="移除" cancelText="取消" onConfirm={()=>apply('unregister',mount.id)}>
      <Button size="small" danger disabled={blocked||pending}>移除</Button>
     </Popconfirm>
    </Space>
   </List.Item>}/>
  </>}
  <Modal title="独立 WebDAV 账户" open={!!authMount} footer={null} confirmLoading={pending} onCancel={()=>setAuthMount(undefined)}>
   {authMount&&<form onSubmit={e=>{e.preventDefault();const form=e.currentTarget;const fields=new FormData(form);const username=String(fields.get('username')??''),password=String(fields.get('password')??'');form.reset();fields.delete('password');fields.delete('username');void applyAuth('override',authMount,{username,password})}}>
    <Typography.Paragraph>仅影响此目录；其他目录及 Windows 登录不变。保存后服务暂停，需重新启动。</Typography.Paragraph>
    <label>用户名<Input name="username" autoComplete="off" required maxLength={256}/></label>
    <label>新密码<Input name="password" type="password" autoComplete="new-password" required minLength={12} maxLength={256}/></label>
    <Typography.Paragraph type="secondary">密码不会保留在界面或日志中。</Typography.Paragraph>
    <Space><Button htmlType="submit" type="primary" loading={pending} disabled={blocked||pending}>保存独立账户</Button><Button disabled={pending} onClick={()=>setAuthMount(undefined)}>取消</Button></Space>
   </form>}
  </Modal>
  <Modal title="目录内容" open={!!preview} footer={null} onCancel={()=>{readAbort.current?.abort();setPreview(undefined)}}>
    {preview&&<><Typography.Paragraph style={{overflowWrap:'anywhere'}}>{preview.title}</Typography.Paragraph>
     {preview.parts.length>0&&<Space wrap>
      <Button onClick={()=>void browse(preview.mount,preview.parts.slice(0,-1))}>上一级</Button>
      <Button onClick={()=>void browse(preview.mount)}>返回根目录</Button>
     </Space>}
     {preview.error?<><Alert type="warning" message={preview.error}/>{preview.mount.authMode&&<Button href={'/api/webdav/mounts/'+preview.mount.id+'/contents'+(preview.parts.length?'?'+new URLSearchParams({relative:preview.parts.join('/')}).toString():'')} target="_blank" rel="noopener noreferrer">在新标签页认证并查看</Button>}</>:!preview.directory?<Spin size="small"/>:<>
      <Typography.Paragraph type="secondary">只读预览，仅显示此层的文件名与大小。</Typography.Paragraph>
      {preview.directory.truncated&&<Alert type="info" message="仅显示前 512 项。"/>}
      <List size="small" style={{maxHeight:420,overflowY:'auto'}} dataSource={preview.directory.entries} locale={{emptyText:'此目录为空'}} renderItem={e=><List.Item key={e.name}><Space wrap>{e.directory?<Button type="link" onClick={()=>void browse(preview.mount,[...preview.parts,e.name])}>{e.name}</Button>:<Typography.Text style={{overflowWrap:'anywhere'}}>{e.name}</Typography.Text>}<Tag>{e.directory?'文件夹':(e.bytes??0).toLocaleString('zh-CN')+' 字节'}</Tag>{!e.directory&&<Button type="link" size="small" href={mountDownload(preview.mount.id,preview.parts,e.name)} download aria-label={'下载 '+e.name}>下载</Button>}</Space></List.Item>}/>
     </>}
    </>}
  </Modal>
 </section>
}
