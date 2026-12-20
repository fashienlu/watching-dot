import {readFileSync,writeFileSync,mkdirSync} from 'node:fs'
const svg=readFileSync('brand/watching-dot.svg','utf8')
writeFileSync('frontend/react-console/public/assets/watchdog-icon.svg',svg)
const paths=[...svg.matchAll(/fill="([^"]+)" d="([^"]+)"/g)].map(([,color,d])=>
  '  <path android:fillColor="'+color+'" android:pathData="'+d+'"/>')
const ns='xmlns:android="http://schemas.android.com/apk/res/android"'
function resource(name,xml){
  const dir='android-overlay/android/app/src/main/res/'+name.split('/')[0]
  mkdirSync(dir,{recursive:true})
  writeFileSync(dir+'/'+name.split('/')[1]+'.xml',xml+'\n')
}
function vector(foreground){
  const size=foreground?108:48
  const content=foreground?['  <group android:scaleX="0.7" android:scaleY="0.7" android:translateX="15" android:translateY="15">',...paths.slice(1),'  </group>']:paths
  return '<vector '+ns+' android:width="'+size+'dp" android:height="'+size+'dp" android:viewportWidth="100" android:viewportHeight="100">\n'+content.join('\n')+'\n</vector>'
}
resource('drawable/wd_launcher',vector(false))
resource('drawable/wd_launcher_foreground',vector(true))
resource('drawable-v26/wd_launcher','<adaptive-icon '+ns+'>\n  <background android:drawable="@android:color/white"/>\n  <foreground android:drawable="@drawable/wd_launcher_foreground"/>\n</adaptive-icon>')
