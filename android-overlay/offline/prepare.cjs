const fs=require('node:fs')
const read=f=>fs.readFileSync(f,'utf8').replaceAll('\r','')
const write=(f,s)=>fs.writeFileSync(f,s)
const dir='android/app/src/main/'
for(const path of ['kotlin','java/dev','jniLibs','../upgrade'])if(fs.existsSync(dir+path))throw Error('Require isolated source copy without '+path)
if(!read('App.tsx').includes('<Navigation ')||fs.existsSync('QaApp.tsx'))throw Error('Require fresh glass candidate')
const edit=(file,pattern,value)=>{
 const s=read(file),next=s.replace(pattern,value)
 if(next===s)throw Error(file)
 write(file,next)
}
edit('android/app/build.gradle',/^        applicationId .*$/m,'        applicationId "dev.watchingdot.visualqa"')
edit('android/app/build.gradle',/    if \(wdUpgrade\) \{\n        sourceSets[\s\S]*?\n    \}/,'')
edit(dir+'java/com/watchingdotmobile/MainApplication.kt',/          add\(dev\.watchingdot.*\n/,'')
edit(dir+'res/values/strings.xml','WatchingDotMobile','WD Glass QA')
edit(dir+'AndroidManifest.xml','<manifest ','<manifest xmlns:tools="http://schemas.android.com/tools" ')
edit(dir+'AndroidManifest.xml','android.permission.INTERNET" />','android.permission.INTERNET" tools:node="remove" />')
edit(dir+'AndroidManifest.xml','${usesCleartextTraffic}','false')
edit('index.js',"'./App'","'./QaApp'")
const source=read('App.tsx')
const s=source.replace('NativeModules,','')
.replace('const native = () => NativeModules.WdNativeStatus;',`
let enabled=true
const samples=Array.from({length:48},(_,i)=>({
  id:String(i+1),source:i%2?'Android':'Big',kind:'text',
  body:['离线预览 · 消息只在本次运行中保留','向上滑动查看会话','这是一条用于检查换行、对比度和气泡间距的合成消息。','收到，稍后再看。'][i%4]+'  '+(i+1),
}))
const fixture={
  readPower:async()=>enabled,
  setPower:async(value:boolean)=>(enabled=value),
  readSyncPermissions:async()=>JSON.stringify({listen:false,post:false,paired:true,forwarding:'parallel-disabled'}),
  openSyncPermissionSettings:async(_kind:string)=>false,
  readHistory:async()=>JSON.stringify({status:'ready',rows:samples}),
  send:async(body:string)=>{
    samples.unshift({id:String(Number(samples[0]!.id)+100),source:'Android',kind:'text',body:body.slice(0,512)})
    if(samples.length>100)samples.pop()
    return 'sent'
  },
  pull:async()=>'refreshed',
  upload:async()=>'unavailable',save:async()=>'unavailable',enroll:async()=>'unavailable',
}
const native=()=>fixture
`)
.replace('localPage(false)','localPage(false,fixture)')
.replace(/  React.useEffect\(\(\) => \{\n    if \(power !== true[\s\S]*?\n  \}, \[power, sync\?\.paired, refresh\]\);/,'')
.replace('transfer(action, arg)','transfer(action, arg, fixture)')
.replace('setNotice(result.label);',"setNotice(action==='send'?'仅在本机预览，未发送':action==='pull'?'已刷新合成消息':'离线 QA 不提供此操作');")
.replace('最近操作已收到 Big 回应','仅本机内存，无网络连接')
.replace("title('与 Big 配对')","title('离线 QA')")
.replace(/      \{button\('配对 Big'.*/,'')
.replace(/    <Text style=\{\[styles.body,muted\]\}>\{sync\?\.paired.*$/m,'    <Text style={[styles.body,muted]}>使用合成消息，不配对、不联网、不监听通知。</Text>')
.replace('() => settings(key))','() => settings(key),false)')
.replace("act('upload'),usable","act('upload'),false")
.replaceAll('发送给 Big','仅本机预览').replace('与 Big 的对话','QA · 离线对话')
.replace("button('发送',","button('本机预览',")
if(s.includes('plan(0)')||s.includes('NativeModules')||s.includes('transfer(action, arg)'))throw Error('QA isolation check failed')
write('QaApp.tsx',s)
