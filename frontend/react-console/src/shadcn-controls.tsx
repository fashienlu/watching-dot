import {Popover} from 'radix-ui'
import {useEffect,useState, type ComponentProps,type CSSProperties,type ReactNode,type ReactElement} from 'react'
import {AlertCircle,Info,Inbox,X} from 'lucide-react'
import {cn} from '@/lib/utils'
import {Button as B} from '@/components/ui/button'
import {Card as C,CardHeader,CardContent,CardTitle,CardAction} from '@/components/ui/card'
import {Input} from '@/components/ui/input'
import {Alert as A,AlertTitle,AlertDescription} from '@/components/ui/alert'
import {Badge as BD} from '@/components/ui/badge'
import {Switch as S} from '@/components/ui/switch'
import {Spinner} from '@/components/ui/spinner'
import {Empty as E,EmptyHeader,EmptyMedia,EmptyDescription} from '@/components/ui/empty'
import {Accordion,AccordionItem,AccordionTrigger,AccordionContent} from '@/components/ui/accordion'
import {Dialog,DialogContent,DialogDescription,DialogFooter,DialogHeader,DialogTitle,DialogClose} from '@/components/ui/dialog'
import {AlertDialog,AlertDialogContent,AlertDialogTitle,AlertDialogDescription,AlertDialogHeader,AlertDialogFooter,AlertDialogCancel,AlertDialogTrigger} from '@/components/ui/alert-dialog'
import {Select as RSelect,SelectContent,SelectItem,SelectTrigger,SelectValue} from '@/components/ui/select'
import {Tabs as RTabs,TabsContent,TabsList,TabsTrigger} from '@/components/ui/tabs'
import {Table as T,TableHeader,TableBody,TableRow,TableHead,TableCell} from '@/components/ui/table'
import {Field, FieldDescription,FieldLabel} from '@/components/ui/field'

export {Input}
type D=ComponentProps<'div'>
type Common={children?:ReactNode;className?:string;style?:CSSProperties;role?:string}
type Key=string|number
export function Button({type,color,variant,size,icon,loading,href,htmlType,children,className,disabled,danger,target,rel,download,onClick,...p}:Omit<ComponentProps<'button'>,'type'|'color'|'onClick'>&{type?:'link'|'primary'|'default'|'text'|'dashed';color?:string;variant?:string;size?:string;icon?:ReactNode;loading?:boolean;href?:string;htmlType?:'button'|'submit'|'reset';danger?:boolean;target?:string;rel?:string;download?:boolean|string;onClick?:(e:any)=>void}){
 const v=danger?'destructive':type==='link'?'link':type==='text'?'ghost':type==='primary'||color==='primary'||variant==='solid'?'default':'outline'
 const z=size==='small'?'sm':size==='large'?'lg':'default'
 const label=<>{loading?<Spinner/>:icon}{children}</>
 if(href&&!disabled&&!loading)return <B asChild className={className} size={z} variant={v}><a href={href} target={target} rel={rel} download={download} aria-label={p['aria-label']} title={p.title} onClick={onClick}>{label}</a></B>
 return <B {...p} type={htmlType??'button'} onClick={onClick} aria-busy={loading||undefined} disabled={disabled||loading} data-wd-tone={color} className={cn(color==='green'&&'border-emerald-800 bg-emerald-700 text-white hover:bg-emerald-800',variant==='filled'&&'border-border bg-muted text-foreground hover:bg-accent',className)} size={z} variant={v}>{label}</B>
}
export function Card({title,extra,children,className,size,style,...rest}:Common&{title?:ReactNode;extra?:ReactNode;size?:string;bordered?:boolean}){
 const {bordered:_,...p}=rest
 return <C {...p} style={style} className={cn('min-w-0 gap-3 py-4',size==='small'&&'py-3',className)}>{(title||extra)&&<CardHeader className='min-h-7 gap-1 px-4'><CardTitle className='min-w-0 break-words'>{title}</CardTitle>{extra&&<CardAction>{extra}</CardAction>}</CardHeader>}<CardContent className='min-w-0 px-4'>{children}</CardContent></C>
}
export const ProCard=Card
const gaps:Record<string,number>={small:8,middle:16,large:24}
function gapValue(g:any){return Array.isArray(g)?g.map(v=>typeof v==='number'?v+'px':v).join(' '):typeof g==='string'?gaps[g]??g:g}
export function Flex({gap,wrap,align,justify,vertical,children,className,style,...p}:Omit<D,'children'>&{children?:ReactNode;gap?:number|string|number[];wrap?:string|boolean;align?:CSSProperties['alignItems'];justify?:CSSProperties['justifyContent'];vertical?:boolean}){
 return <div {...p} className={cn('flex min-w-0',vertical&&'flex-col',className)} style={{gap:gapValue(gap),flexWrap:wrap===true?'wrap':wrap===false?undefined:wrap as CSSProperties['flexWrap'],alignItems:align,justifyContent:justify,...style}}>{children}</div>
}
export function Space({size='small',direction,wrap,split,...p}:D&{size?:number|string|number[];direction?:string;wrap?:boolean;split?:ReactNode}){
 return <Flex {...p} vertical={direction==='vertical'} align={direction==='vertical'?'stretch':'center'} wrap={wrap} gap={size} className={cn('inline-flex',p.className)}/>
}
export function Row({gutter, ...p}:D&{gutter?:unknown}){return <div {...p} className={cn('grid min-w-0 grid-cols-1 gap-3 min-[768px]:grid-cols-2 min-[1280px]:grid-cols-6 min-[1280px]:gap-6',p.className)}/>}
export function Col({xs,md,lg,xl,...p}:D&{xs?:number;md?:number;lg?:number;xl?:number}){return <div {...p} className={cn('min-w-0',lg===24&&'min-[768px]:col-span-2',xl===12&&'min-[1280px]:col-span-3',xl===8&&'min-[1280px]:col-span-2',p.className)}/>}
const tone=(x?:string)=>x==='success'||x==='green'?'border-emerald-700/40 bg-emerald-600/10 text-emerald-800 dark:text-emerald-300':x==='error'||x==='red'?'border-red-700/30 bg-red-600/10 text-red-800 dark:text-red-300':x==='warning'?'bg-amber-500/10 text-amber-800 dark:text-amber-300':'border-border bg-muted text-muted-foreground'
export function Tag({color,className,...p}:ComponentProps<'span'>&{color?:string}){return <BD {...p} variant='outline' className={cn(tone(color),className)}/>}
export function Badge({status,text}: {status?:string;text?:ReactNode}){return <Tag color={status}>{text}</Tag>}
export function Alert({type,message,description,showIcon,action,className,role}:Common&{type?:string;message?:ReactNode;description?:ReactNode;showIcon?:boolean;action?:ReactNode}){
 return <A role={role??(type==='error'?'alert':'status')} className={cn(type==='warning'&&'border-amber-600/40',className)} variant={type==='error'?'destructive':'default'}>{showIcon&&(type==='info'?<Info/>:<AlertCircle/>)}<AlertTitle>{message}</AlertTitle>{(description||action)&&<AlertDescription>{description}{action}</AlertDescription>}</A>
}
export function Spin({size}: {size?:string}){return <Spinner className={size==='small'?'size-4':'size-5'}/>}
export function Switch({checked,onChange,loading,disabled,...p}:Omit<ComponentProps<typeof S>,'onCheckedChange'|'onChange'>&{onChange?:(v:boolean)=>void;loading?:boolean}){
 return <S {...p} checked={checked} onCheckedChange={onChange} disabled={disabled||loading} aria-busy={loading||undefined}/>
}
export const Empty=Object.assign(function Empty({description}: {description?:ReactNode;image?:unknown}){return <E className='p-4'><EmptyHeader><EmptyMedia variant='icon'><Inbox/></EmptyMedia><EmptyDescription>{description??'暂无内容'}</EmptyDescription></EmptyHeader></E>},{PRESENTED_IMAGE_SIMPLE:'simple'})
type ElementItem={key:Key;label?:ReactNode;children?:ReactNode}
export function Collapse({items=[],activeKey,onChange,className}:Common&{items?:ElementItem[];activeKey?:Key[];onChange?:(k:string[])=>void;size?:string;ghost?:boolean;expandIconPosition?:string;destroyOnHidden?:boolean}){
 return <Accordion type='multiple' value={activeKey?.map(String)} onValueChange={onChange} className={className}>{items.map(i=><AccordionItem value={String(i.key)} key={i.key}><AccordionTrigger className='py-2.5'>{i.label}</AccordionTrigger><AccordionContent className='min-w-0 pb-1'>{i.children}</AccordionContent></AccordionItem>)}</Accordion>
}
export function Descriptions({items=[],title,column,className}:Common&{items?:ElementItem[];title?:ReactNode;column?:number|Record<string,number>;size?:string;colon?:boolean}){
 return <div className={className}>{title&&<h4 className='mb-2 text-sm font-medium text-muted-foreground'>{title}</h4>}<dl className={cn('grid gap-2 text-xs',column===2?'grid-cols-2':typeof column==='object'?'grid-cols-1 sm:grid-cols-2 lg:grid-cols-3':'grid-cols-3')}>{items.map(i=><div key={i.key} className='rounded-md border border-border/70 px-2 py-1.5'><dt className='text-muted-foreground'>{i.label}</dt><dd className='break-words text-right font-mono tabular-nums'>{i.children}</dd></div>)}</dl></div>
}
export function Modal({open,title,children,footer,onCancel,onOk,confirmLoading,okText='确定',cancelText='取消',maskClosable=true,closable=true,keyboard=true,cancelButtonProps}:Common&{open?:boolean;title?:ReactNode;footer?:ReactNode;onCancel?:()=>void;onOk?:()=>void;confirmLoading?:boolean;okText?:string;cancelText?:string;destroyOnHidden?:boolean;maskClosable?:boolean;closable?:boolean;keyboard?:boolean;cancelButtonProps?:{disabled?:boolean}}){
 return <Dialog open={!!open} onOpenChange={v=>{if(!v&&!confirmLoading)onCancel?.()}}><DialogContent showCloseButton={closable&&!confirmLoading} className='max-h-[88dvh] w-[calc(100%-2rem)] max-w-3xl overflow-y-auto' onInteractOutside={e=>{if(!maskClosable||confirmLoading)e.preventDefault()}} onEscapeKeyDown={e=>{if(confirmLoading||!keyboard)e.preventDefault()}}><DialogHeader><DialogTitle>{title}</DialogTitle><DialogDescription className='sr-only'>控制台操作</DialogDescription></DialogHeader>{children}
  {footer!==null&&<DialogFooter>{footer??<><DialogClose asChild><B variant='outline' type='button' disabled={confirmLoading||cancelButtonProps?.disabled}>{cancelText}</B></DialogClose><Button type='primary' loading={confirmLoading} onClick={onOk}>{okText}</Button></>}</DialogFooter>}</DialogContent></Dialog>
}
export function ConfirmModal({children,title,description,danger,okText='确定',cancelText='取消',onConfirm}: {danger?:boolean;children:ReactElement;title:ReactNode;description?:ReactNode;okText?:string;cancelText?:string;onConfirm:()=>unknown}){
 const [open,setOpen]=useState(false);const [busy,setBusy]=useState(false)
 return <AlertDialog open={open} onOpenChange={v=>{if(!busy)setOpen(v)}}><AlertDialogTrigger asChild>{children}</AlertDialogTrigger><AlertDialogContent><AlertDialogHeader><AlertDialogTitle>{title}</AlertDialogTitle><AlertDialogDescription>{description??'请确认操作。'}</AlertDialogDescription></AlertDialogHeader><AlertDialogFooter><AlertDialogCancel disabled={busy}>{cancelText}</AlertDialogCancel><Button danger={danger} type='primary' loading={busy} onClick={async()=>{setBusy(true);try{await onConfirm();setOpen(false)}finally{setBusy(false)}}}>{okText}</Button></AlertDialogFooter></AlertDialogContent></AlertDialog>
}
type Opt<K extends Key>={value:K;label?:ReactNode;icon?:ReactNode;disabled?:boolean}
export function Select<K extends Key>({options=[],value,onChange,disabled,placeholder,allowClear,style,...p}:{options?:Opt<K>[];value?:K;onChange?:(value:K)=>void;disabled?:boolean;placeholder?:string;allowClear?:boolean;style?:CSSProperties;'aria-label'?:string}){
 return <div className='inline-flex min-w-0 max-w-full items-center gap-1' style={style}><RSelect value={value===undefined?'':String(value)} onValueChange={v=>{const i=options.find(i=>String(i.value)===v);if(i)onChange?.(i.value)}} disabled={disabled}><SelectTrigger className='min-w-0 flex-1' aria-label={p['aria-label']}><SelectValue placeholder={placeholder}/></SelectTrigger><SelectContent>{options.filter(i=>String(i.value)!=='').map(i=><SelectItem key={i.value} value={String(i.value)} disabled={i.disabled}>{i.label??i.value}</SelectItem>)}</SelectContent></RSelect>
 {allowClear&&value!==undefined&&<B size='icon-sm' variant='ghost' aria-label={'清除'+(p['aria-label']??'筛选')} disabled={disabled} onClick={()=>onChange?.(undefined as unknown as K)}><X/></B>}</div>
}
type Tab<K extends Key>={key:K;label?:ReactNode;children?:ReactNode;disabled?:boolean}
export function Tabs<K extends Key>({activeKey,onChange,items=[]}: {activeKey?:K;onChange?:(k:K)=>void;items?:Tab<K>[]}){
 return <RTabs value={activeKey===undefined?undefined:String(activeKey)} defaultValue={activeKey===undefined&&items.length?String(items[0].key):undefined} onValueChange={v=>{const it=items.find(i=>String(i.key)===v);if(it)onChange?.(it.key)}}><TabsList className='h-auto max-w-full flex-wrap justify-start'>{items.map(i=><TabsTrigger key={i.key} value={String(i.key)} disabled={i.disabled}>{i.label}</TabsTrigger>)}</TabsList>{items.map(i=><TabsContent value={String(i.key)} key={i.key} className='min-w-0'>{i.children}</TabsContent>)}</RTabs>
}
export function Segmented<K extends Key>({value,options,onChange,disabled,block}: {value:K;options:Opt<K>[];onChange?:(k:K)=>void;disabled?:boolean;block?:boolean;size?:string}){
 return <RTabs value={String(value)} onValueChange={v=>{const i=options.find(o=>String(o.value)===v);if(i)onChange?.(i.value)}}><TabsList className={cn('h-auto',block&&'w-full')}>{options.map(i=><TabsTrigger key={i.value} value={String(i.value)} disabled={disabled||i.disabled} className='min-h-10'>{i.icon}{i.label}</TabsTrigger>)}</TabsList></RTabs>
}
const txt=(p:ComponentProps<'span'>&{type?:string;strong?:boolean;code?:boolean;copyable?:boolean|{text?:string}})=>{
 const {type,strong,code,copyable,className,children,...rest}=p
 return <span {...rest} className={cn(type==='secondary'&&'text-muted-foreground',strong&&'font-semibold',code&&'break-all rounded bg-muted px-1 font-mono text-sm',className)}>{children}{copyable&&<B type='button' size='sm' variant='ghost' aria-label='复制内容' onClick={()=>void navigator.clipboard.writeText(typeof copyable==='object'&&copyable.text?copyable.text:String(children??''))}>复制</B>}</span>
}
export const Typography={Text:txt,Title:({level,children,className,style}:Common&{level?:number})=><div role='heading' aria-level={level??3} className={cn('text-base font-semibold',className)} style={style}>{children}</div>,Paragraph:({type,children,className,style,copyable}:Common&{type?:string;copyable?:boolean|{text?:string};code?:boolean})=><p className={cn('my-1.5 text-sm',className)} style={style}>{txt({type,children,copyable})}</p>}
export const Form=Object.assign(function Form({onFinish,children}: {onFinish?:()=>void;layout?:string;children?:ReactNode}){return <form onSubmit={e=>{e.preventDefault();onFinish?.()}} className='grid gap-2'>{children}</form>},{Item:({label,htmlFor,extra,children}: {label?:ReactNode;htmlFor?:string;extra?:ReactNode;children?:ReactNode})=><Field>{label&&<FieldLabel htmlFor={htmlFor}>{label}</FieldLabel>}{children}{extra&&<FieldDescription>{extra}</FieldDescription>}</Field>})
type PageOpt={pageSize?:number;showSizeChanger?:boolean;size?:string}
function paginate<T>(data:T[],p:false|PageOpt|undefined,page:number){const len=p&&p.pageSize?p.pageSize:data.length||1;const max=Math.max(1,Math.ceil(data.length/len));const i=Math.min(max,page);return {i,max,rows:data.slice((i-1)*len,i*len)}}
function Pager({i,max,set}:{i:number;max:number;set:(x:number)=>void}){return max<2?null:<div className='mt-2 flex items-center justify-end gap-2'><B variant='outline' size='sm' disabled={i<=1} onClick={()=>set(i-1)}>上一页</B><span className='text-xs tabular-nums'>{i} / {max}</span><B variant='outline' size='sm' disabled={i>=max} onClick={()=>set(i+1)}>下一页</B></div>}
function ListBase<T>({dataSource=[],renderItem,header,locale,loading,pagination,rowKey,className,style,...p}:{dataSource?:T[];renderItem:(x:T,i:number)=>ReactNode;rowKey?:(x:T)=>Key;header?:ReactNode;locale?:{emptyText?:ReactNode};loading?:boolean;pagination?:PageOpt|false;size?:string;className?:string;style?:CSSProperties;'aria-label'?:string}){
 const [page,set]=useState(1);const q=paginate(dataSource,pagination,page)
 return <div {...p} className={className} style={style}>{header&&<h4 className='mb-1 text-sm font-semibold'>{header}</h4>}{loading?<Spin/>:q.rows.length?<div role='list' className='divide-y divide-border/70'>{q.rows.map((r,i)=><div key={rowKey?.(r)??i}>{renderItem(r,i)}</div>)}</div>:locale?.emptyText??'暂无内容'}<Pager {...q} set={set}/></div>
}
const Item=Object.assign(({children,actions,extra}:Common&{actions?:ReactNode[];extra?:ReactNode})=><div role='listitem' className='flex min-w-0 flex-wrap items-center justify-between gap-2 py-2'>{children}{extra}{actions&&<Space wrap>{actions}</Space>}</div>,{Meta:({title,description}: {title?:ReactNode;description?:ReactNode})=><div className='min-w-0'><div className='break-words text-sm font-medium'>{title}</div>{description&&<div className='break-words text-xs text-muted-foreground'>{description}</div>}</div>})
export const List=Object.assign(ListBase,{Item})
export function Table<R>({dataSource=[],columns=[],rowKey,loading,pagination}: {dataSource?:R[];columns?:{title?:ReactNode;key?:string;dataIndex?:string;render?:(v:any,r:R,i:number)=>ReactNode}[];rowKey?:(r:R)=>Key;loading?:boolean;pagination?:PageOpt|false;scroll?:unknown;size?:string}){
 const [page,set]=useState(1);const q=paginate(dataSource,pagination,page)
 if(loading)return <Spin/>
 return <><T><TableHeader><TableRow>{columns.map((c,i)=><TableHead key={c.key??c.dataIndex??i}>{c.title}</TableHead>)}</TableRow></TableHeader><TableBody>{q.rows.map((r,i)=><TableRow key={rowKey?.(r)??i}>{columns.map((c,j)=>{const v=c.dataIndex?(r as Record<string,unknown>)[c.dataIndex]:undefined;return <TableCell key={c.key??c.dataIndex??j}>{c.render?c.render(v,r,i):v as ReactNode}</TableCell>})}</TableRow>)}</TableBody></T><Pager {...q} set={set}/></>
}
export const Grid={useBreakpoint:()=>{const [md,set]=useState(()=>matchMedia('(min-width:768px)').matches);useEffect(()=>{const q=matchMedia('(min-width:768px)');const f=()=>set(q.matches);q.addEventListener('change',f);return()=>q.removeEventListener('change',f)},[]);return {md}}}

export function Popconfirm({children,title,description,okText='确定',cancelText='取消',onConfirm}:Parameters<typeof ConfirmModal>[0]){
 const [open,setOpen]=useState(false)
 const [busy,setBusy]=useState(false)
 return <Popover.Root open={open} onOpenChange={v=>{if(!busy)setOpen(v)}}>
  <Popover.Trigger asChild>{children}</Popover.Trigger>
  <Popover.Portal><Popover.Content aria-label={typeof title==='string'?title:'确认操作'} sideOffset={6} collisionPadding={12}
    className="z-[60] max-w-[min(18rem,90vw)] rounded-2xl border bg-popover p-4 text-popover-foreground shadow-lg">
   <strong>{title}</strong><p className="my-2 text-sm">{description}</p>
   <div className="flex justify-end gap-2">
    <Button disabled={busy} onClick={()=>setOpen(false)}>{cancelText}</Button>
    <Button type="primary" loading={busy} onClick={async()=>{setBusy(true);try{await onConfirm();setOpen(false)}finally{setBusy(false)}}}>{okText}</Button>
   </div>
  </Popover.Content></Popover.Portal>
 </Popover.Root>
}
