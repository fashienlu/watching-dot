const fs=require('node:fs'), path=require('node:path')
const out=process.argv[2]
if(!out)throw Error('Supply output HTML file')
const sections=[
 ['Android · Compose','android-compose/screens','Flip 2 尺寸与窄屏使用合成对话。离线渲染未覆盖真实键盘、铰链、通知时延和设备功耗。',[
  ['chat','与 Big 对话'],['drawer','侧栏'],['settings','设置'],['dark','窄屏深色'],['compact','横屏输入']]],
 ['Windows · WinUI 3','windows-desktop/screens','原生窗口使用隔离服务。标题栏关闭后留在托盘，退出时停止自建后台。',[
  ['services','服务概览'],['settings','Web 入口设置'],['dark','深色模式']]],
 ['浏览器 · Rust 联合验证','desktop-host','同一浏览器会话下，桌面端关闭 Web 后，页面撤下全部操作入口。',[
  ['integrated','登录后的控制台'],['revoked','撤销会话']]],
 ['Web · React','docs/web-candidate','合成数据覆盖窄屏与桌面、图表、关闭确认、工具和访问撤销。',[
  ['services-390','服务概览'],['tools-390','设备工具'],['confirm-390','高风险确认'],['chart-390','资源图表'],
  ['services-320','深色窄屏'],['tools-320','窄屏工具'],['confirm-320','窄屏确认'],['chart-320','窄屏图表'],
  ['services-1280','桌面总览'],['chart-1280','桌面图表'],['confirm-1280','桌面确认'],
  ['disabled-1280','桌面停用'],['disabled-390','窄屏停用'],['disabled-320','深色停用']]]
]
const nav=sections.map(([name],i)=>'<a href="#s'+i+'">'+name.split(' · ')[0]+'</a>').join('')
const body=sections.map(([name,dir,description,items],i)=>'<section id="s'+i+'"><h2>'+name+'</h2><p>'+description+'</p><div>'+items.map(([file,label])=>{
 const png=fs.readFileSync(path.join(__dirname,'..',dir,file+'.png'))
 const w=png.readUInt32BE(16),h=png.readUInt32BE(20)
 return '<figure class="'+(w>h?'wide':'phone')+'"><figcaption>'+label+' <small>'+w+' × '+h+'</small></figcaption><img alt="'+label+'" src="data:image/png;base64,'+png.toString('base64')+'"></figure>'
}).join('')+'</div></section>').join('')
fs.writeFileSync(out,`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Watching Dot · 三端预览</title>
<style>body{margin:auto;padding:24px;max-width:1300px;background:#f5f7fb;color:#15213a;font:16px/1.6 system-ui}nav{position:sticky;top:8px;display:flex;flex-wrap:wrap;gap:18px;padding:12px 20px;background:#ffffffef;box-shadow:0 6px 28px #10224412;border-radius:22px;width:fit-content;backdrop-filter:blur(12px)}a{color:#175fc8;text-decoration:none}h1{font-size:clamp(26px,4vw,58px);letter-spacing:-.035em;margin:20px 0 0}h2{margin:0}section{padding-top:68px}div{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:18px}figure{margin:0}figcaption{margin:8px 0;font-weight:600}small{color:#65718a;font-weight:400}img{display:block;width:100%;border-radius:14px;box-shadow:0 2px 14px #1232}.wide{grid-column:span 2}p{color:#526078}@media(max-width:860px){div{grid-template-columns:repeat(2,minmax(0,1fr))}}@media(max-width:520px){body{padding:14px}div{display:block}figure{margin-bottom:24px}nav{gap:12px;font-size:14px}}@media(prefers-color-scheme:dark){body{background:#101725;color:#f5f7fb}p,small{color:#bdcbe7}nav{background:#243452ee}a{color:#c7deff}}</style>
<h1>Watching Dot</h1><p>三端独立预览 · 合成数据 · 可离线查看</p><nav>${nav}</nav>${body}</html>`,{flag:'wx'})
