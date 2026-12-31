export type Layout='auto'|'mobile'|'desktop'
export function effectiveLayout(mode:Layout,ua:string,mobile?:boolean){
 if(mode!=='auto')return mode
 if(mobile===true)return 'mobile'
 // Android tablets may advertise ?0. Desktop-site requests normally replace the Android UA.
 if(/Android|iPhone|iPad|iPod|Mobile|Windows Phone/i.test(ua))return 'mobile'
 return 'desktop'
}
export function readLayout():Layout{
 try{const v=localStorage.getItem('wd.layout');if(v==='mobile'||v==='desktop')return v}catch{}
 return 'auto'
}
export function readPage(hash:string){
 if(/^#tools\/(clipboard|direct|flip|tv|zte|screen)$/.test(hash))return 'devices'
 switch(hash){case '#tools':case '#devices':return 'devices';case '#messages':case '#chat':return 'messages';case '#history':return 'history';case '#settings':return 'settings';default:return 'services'}
}
