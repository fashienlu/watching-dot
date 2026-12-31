import type {ReactNode} from 'react'
export function Metrics({items}:{items:[string,ReactNode][]}){
 return <div className="ios-metrics">{items.map(([k,v])=><div key={k}><small>{k}</small><strong>{v??'未采集'}</strong></div>)}</div>
}
