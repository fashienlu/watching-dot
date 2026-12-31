import React,{useState} from 'react'
import {Info} from 'lucide-react'
import {Tooltip,TooltipContent,TooltipProvider,TooltipTrigger} from './components/ui/tooltip'
export default function InfoHint({label,children}:{label:string;children:React.ReactNode}){
 const [open,setOpen]=useState(false)
 return <TooltipProvider delayDuration={150}><Tooltip open={open} onOpenChange={setOpen}><TooltipTrigger asChild><button type="button" aria-label={label+'说明'} className="inline-flex shrink-0 items-center justify-center rounded-full p-1 text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={()=>setOpen(v=>!v)}><Info size={15}/></button></TooltipTrigger><TooltipContent sideOffset={6} className="max-w-[min(19rem,85vw)] whitespace-normal text-left leading-relaxed">{children}</TooltipContent></Tooltip></TooltipProvider>
}
