import { Activity, CircleHelp, CircleAlert, CirclePause, HardDrive, Monitor, Network, Server, Smartphone, Video } from 'lucide-react'

const states = [
  { key: 'ok', label: '正常', Icon: Activity },
  { key: 'error', label: '异常', Icon: CircleAlert },
  { key: 'muted', label: '未运行', Icon: CirclePause },
  { key: 'unknown', label: '未确认', Icon: CircleHelp },
] as const

export function Overview({ counts, at }: {
  counts: Record<typeof states[number]['key'], number>
  at: number
}) {
  return <section className="wd-overview" aria-label="运行状态">
    <div className="wd-section-heading">
      <h2>运行状态</h2>
      <time className="wd-update" dateTime={new Date(at).toISOString()}>
        更新于 {new Date(at).toLocaleTimeString('zh-CN')}
      </time>
    </div>
    <dl className="wd-counts">
      {states.map(({ key, label, Icon }) => <div key={key} data-tone={key}>
        <dt><Icon aria-hidden size={17}/>{label}</dt>
        <dd className="wd-status-count">{counts[key]}</dd>
      </div>)}
    </dl>
  </section>
}

const icons: Record<string, typeof Server> = {
  webdav: HardDrive, receiver: Smartphone, 'codex-proxy': Network,
  'obs-camera': Video, 'obs-desktop': Monitor,
}

export function ServiceTitle({ id, name }: { id: string, name: string }) {
  const Icon = icons[id] ?? Server
  return <h3 id={'wd-service-'+id} className="wd-service-title">{id==="receiver"?<img src="/react/assets/watchdog-icon.svg" alt="" width={22} height={22}/>:<Icon aria-hidden size={22}/>}{name}</h3>
}
