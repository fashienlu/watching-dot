const fs=require('node:fs'),p=require('node:path')
const [previous,candidate,output]=process.argv.slice(2)
if(!previous||!candidate||!output||fs.existsSync(output))throw Error('Use previous web-react, new dist, and a fresh output directory')
for(const root of [previous,candidate]){
 const html=fs.readFileSync(p.join(root,'index.html'),'utf8')
 for(const key of ['{{FORM_TOKEN}}','{{WD_STYLE_NONCE}}'])if(html.split(key).length!==2)throw Error('Unexpected template')
 for(const f of fs.readdirSync(p.join(root,'assets'))){
  if(!/^[a-zA-Z0-9_.-]+\.(js|css)$/.test(f)&&f!=='watchdog-icon.svg')throw Error('Unexpected asset')
  const file=p.join(root,'assets',f)
  if(!fs.lstatSync(file).isFile())throw Error('Unexpected link')
  const old=p.join(previous,'assets',f)
  if(root===candidate&&f!=='watchdog-icon.svg'&&fs.existsSync(old)&&!fs.readFileSync(old).equals(fs.readFileSync(file)))throw Error('Asset collision')
 }
}
fs.cpSync(previous,output,{recursive:true})
fs.cpSync(candidate,output,{recursive:true})
for(const root of [previous,candidate])for(const f of fs.readdirSync(p.join(root,'assets'))){
 if(root===previous&&f==='watchdog-icon.svg')continue
 if(!fs.readFileSync(p.join(output,'assets',f)).equals(fs.readFileSync(p.join(root,'assets',f))))throw Error('Mismatch')
}
console.log(fs.readdirSync(p.join(output,'assets')).length+1,'files')
