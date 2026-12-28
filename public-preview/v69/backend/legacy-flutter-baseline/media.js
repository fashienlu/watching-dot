'use strict';
(() => {
  let loader;
  const active=new WeakMap();
  const supported=new Set(['/api/services/obs-camera/native/live/index.m3u8','/api/services/obs-desktop/live/index.m3u8']);
  function load(){
    if(window.Hls)return Promise.resolve(window.Hls);
    if(!loader)loader=new Promise((resolve,reject)=>{
      const s=document.createElement('script');
      s.src=new URL('hls.min.js',document.baseURI).href;
      s.onload=()=>window.Hls?resolve(window.Hls):reject(Error('HLS unavailable'));
      s.onerror=()=>reject(Error('HLS load failed'));
      document.head.append(s);
    }).catch(e=>{loader=null;throw e;});
    return loader;
  }
  window.wdPreviewMediaStart=async (video,url)=>{
    if(!supported.has(url))throw new Error('Unrecognized media source');
    const state={player:null};
    active.set(video,state);
    if(video.canPlayType('application/vnd.apple.mpegurl')){video.src=url;return;}
    const Hls=await load();
    if(active.get(video)!==state)return;
    if(!Hls.isSupported())throw new Error('HLS unsupported');
    const h=new Hls({enableWorker:false,lowLatencyMode:false,backBufferLength:10,maxBufferLength:12});
    state.player=h;
    return new Promise((resolve,reject)=>{
      h.on(Hls.Events.MANIFEST_PARSED,()=>resolve());
      h.on(Hls.Events.ERROR,(_,detail)=>{if(detail.fatal){h.destroy();reject(new Error('HLS unavailable'));}});
      h.loadSource(url);h.attachMedia(video);
    });
  };
  window.wdPreviewMediaStop=video=>{
    const state=active.get(video);active.delete(video);state?.player?.destroy();
    video.pause();video.removeAttribute('src');video.load();
  };
})();
