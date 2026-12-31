import {useEffect} from 'react'

function eligible(node:Element|null){
 if(!node?.closest('.wd-page,.wd-sidebar,.wd-scrim')||node.closest('button:not(.wd-scrim),a,input,textarea,select,video,canvas,.ws-trend,.ws-tabs,[draggable=true],[contenteditable],[role=slider],[role=tablist],[aria-roledescription=carousel],[data-embla],[role=img],table'))return false
 for(let el:Element|null=node;el&&el!==document.body;el=el.parentElement){
  if(el.scrollWidth>el.clientWidth+2&&/auto|scroll/.test(getComputedStyle(el).overflowX))return false
 }
 return true
}

export function useDrawerSwipe(enabled:boolean,open:boolean,setOpen:(value:boolean)=>void){
 useEffect(()=>{
  if(!enabled)return
  let start:Touch|undefined
  const reset=()=>{start=undefined}
  const begin=(event:TouchEvent)=>{
   reset()
   if(event.touches.length===1&&event.target instanceof Element&&eligible(event.target)&&!window.getSelection()?.toString())start=event.touches[0]
  }
  const move=(event:TouchEvent)=>{
   if(!start||event.touches.length!==1)return reset()
   const current=event.touches[0],dx=(current.clientX-start.clientX)*(open?-1:1),dy=Math.abs(current.clientY-start.clientY)
   if(dy>8&&dy*1.6>dx||dx< -8)return reset()
   if(dx>15&&dx>dy*1.6&&event.cancelable)event.preventDefault()
   if(dx>(start.clientX<32?42:68)&&dx>dy*1.6){
    reset()
    setOpen(!open)
    if(open)document.querySelector<HTMLButtonElement>('.wd-toggle')?.focus()
   }
  }
  document.addEventListener('touchstart',begin,{passive:true})
  document.addEventListener('touchmove',move,{passive:false})
  document.addEventListener('touchend',reset)
  document.addEventListener('touchcancel',reset)
  return ()=>{
   document.removeEventListener('touchstart',begin)
   document.removeEventListener('touchmove',move)
   document.removeEventListener('touchend',reset)
   document.removeEventListener('touchcancel',reset)
  }
 },[enabled,open,setOpen])
}
