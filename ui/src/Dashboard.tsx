import { useEffect, useRef, useState } from 'react'
import { Activity, ArrowDown, ArrowRight, ArrowUp, Cable, CircuitBoard, Globe2, Network, Power, Radio, Terminal } from 'lucide-react'
import { api, bytes, formatBytes, type Mode, type Overview, type TrafficTotals } from './api'

type Sample = { down: number; up: number }
type Traffic = { totals: TrafficTotals | null; rate: Sample | null; samples: Sample[]; failed: boolean }
const emptyTraffic: Traffic = { totals: null, rate: null, samples: [], failed: false }
type Probe = { state: 'running' } | { state: 'ok'; elapsed: number } | { state: 'failed'; reason: string }

const modes = [
  { value: 'rule', label: '规则', detail: '按配置规则路由', icon: Network },
  { value: 'global', label: '全局', detail: '通过全局代理组', icon: Globe2 },
  { value: 'direct', label: '直连', detail: '直接访问网络', icon: Cable },
] as const

export const stateLabel = (state?: string) => ({
  active: '运行中', inactive: '已停止', missing: '核心未安装', failed: '启动失败',
  unavailable: '核心接口不可用', activating: '正在启动', deactivating: '正在停止',
}[state ?? ''] ?? '等待核心状态')

function TrafficChart({ samples }: { samples: Sample[] }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  useEffect(() => {
    const element = canvas.current
    const context = element?.getContext('2d')
    if (!element || !context) return
    const draw = () => {
      const { width, height } = element.getBoundingClientRect()
      const palette = getComputedStyle(element)
      const resolve = (name: string) => palette.getPropertyValue(name).trim()
      const pixelRatio = Math.min(devicePixelRatio, 2)
      element.width = Math.round(width * pixelRatio)
      element.height = Math.round(height * pixelRatio)
      context.scale(pixelRatio, pixelRatio)
      const chartWidth = Math.max(1, width - 58)
      const chartHeight = Math.max(1, height - 27)
      const max = Math.max(1024, ...samples.flatMap(({ down, up }) => [down, up]))
      context.font = '10px system-ui'
      context.textBaseline = 'middle'
      for (let i = 0; i <= 3; i++) {
        const y = 9 + (chartHeight - 9) * i / 3
        context.strokeStyle = resolve('--chart-grid')
        context.beginPath()
        context.moveTo(0, y)
        context.lineTo(chartWidth, y)
        context.stroke()
        context.fillStyle = resolve('--chart-label')
        context.fillText(formatBytes(max * (3 - i) / 3) + '/s', chartWidth + 7, y)
      }
      if (!samples.length) return
      const drawSeries = (key: keyof Sample, color: string, fill: string) => {
        const span = chartWidth / 39
        const startX = chartWidth - (samples.length - 1) * span
        context.beginPath()
        samples.forEach((sample, i) => {
          const x = startX + i * span
          const y = chartHeight - sample[key] / max * (chartHeight - 9)
          if (i === 0) context.moveTo(x, y)
          else context.lineTo(x, y)
        })
        context.strokeStyle = color
        context.lineWidth = 1.8
        context.lineJoin = 'round'
        context.stroke()
        if (samples.length === 1) {
          context.beginPath()
          context.arc(chartWidth, chartHeight - samples[0][key] / max * (chartHeight - 9), 2, 0, Math.PI * 2)
          context.fillStyle = color
          context.fill()
          return
        }
        const gradient = context.createLinearGradient(0, 0, 0, chartHeight)
        gradient.addColorStop(0, fill)
        gradient.addColorStop(1, 'transparent')
        context.lineTo(chartWidth, chartHeight)
        context.lineTo(startX, chartHeight)
        context.closePath()
        context.fillStyle = gradient
        context.fill()
      }
      drawSeries('down', resolve('--chart-down'), resolve('--chart-down-fill'))
      drawSeries('up', resolve('--chart-up'), resolve('--chart-up-fill'))
    }
    const observer = new ResizeObserver(draw)
    observer.observe(element)
    draw()
    return () => observer.disconnect()
  }, [samples])

  return <div className="chart-wrap">
    <canvas ref={canvas} className="chart" role="img" aria-label="最近流量速率折线图" />
    <div className="chart-labels"><span>约 1 分钟前</span><span>现在</span></div>
  </div>
}

type Props = {
  overview: Overview | null
  busy: boolean
  power: () => void
  setMode: (mode: Mode) => void
  openTerminal: () => void
  openSettings: () => void
  openProfiles: () => void
}

export function Dashboard({ overview, busy, power, setMode, openTerminal, openSettings, openProfiles }: Props) {
  const online = overview?.state === 'active'
  const liveMode = overview?.mode?.toLowerCase()
  const [traffic, setTraffic] = useState(emptyTraffic)
  const [probe, setProbe] = useState<Probe | null>(null)
  const probeId = useRef(0)

  useEffect(() => {
    probeId.current += 1
    setProbe(null)
  }, [online, overview?.mode, overview?.profile, overview?.port])

  useEffect(() => {
    setTraffic(emptyTraffic)
    if (!online) return
    let cancelled = false
    let timer: number
    let previous: { totals: TrafficTotals; timestamp: number } | null = null

    async function poll() {
      if (!document.hidden) {
        try {
          const totals = await api.trafficTotals()
          if (cancelled) return
          const timestamp = performance.now()
          let rate: Sample | null = null
          let reset = false
          if (previous) {
            const down = totals.downloadTotal - previous.totals.downloadTotal
            const up = totals.uploadTotal - previous.totals.uploadTotal
            const seconds = (timestamp - previous.timestamp) / 1000
            reset = down < 0 || up < 0
            if (!reset && seconds > 0 && seconds < 10) rate = { down: down / seconds, up: up / seconds }
          }
          previous = { totals, timestamp }
          setTraffic(current => ({
            totals, rate, failed: false,
            samples: rate ? [...current.samples.slice(-39), rate] : reset ? [] : current.samples,
          }))
        } catch {
          if (cancelled) return
          previous = null
          setTraffic({ ...emptyTraffic, failed: true })
        }
      } else {
        previous = null
      }
      if (!cancelled) timer = window.setTimeout(poll, document.hidden ? 5500 : 1600)
    }

    void poll()
    return () => { cancelled = true; clearTimeout(timer) }
  }, [online])

  async function testProxy() {
    const id = ++probeId.current
    setProbe({ state: 'running' })
    try {
      const elapsed = await api.testConnection()
      if (probeId.current === id) setProbe({ state: 'ok', elapsed })
    } catch (error) {
      if (probeId.current === id) setProbe({ state: 'failed', reason: String(error) })
    }
  }

  const totals = online ? traffic.totals : null
  const rate = online ? traffic.rate : null
  const trafficStatus = !online ? '核心尚未启动' : traffic.failed ? '暂时无法读取流量' : !totals ? '正在读取流量'
    : totals.downloadTotal === 0 && totals.uploadTotal === 0 ? '尚无流量经过核心' : rate?.down === 0 && rate?.up === 0 ? '当前空闲' : null

  return <>
    <section className={online ? 'hero connected' : 'hero'}>
      <div className="hero-copy">
        <div className="badge"><i className={online ? 'dot active' : 'dot'} />{stateLabel(overview?.state)}</div>
        <h2>{online ? '代理核心运行中' : overview?.installed ? '准备连接' : '设置代理核心'}</h2>
        <p>{online
          ? (overview.profile ?? '默认配置')
          : overview?.installed ? '启动核心后即可使用本地代理' : '安装 Mihomo 或 sing-box 以开始连接'}</p>
        {overview?.installed
          ? <button className="text-button hero-link" onClick={openProfiles}>管理订阅 <ArrowRight size={15} /></button>
          : <button className="text-button hero-link" onClick={openSettings}>前往设置 <ArrowRight size={15} /></button>}
      </div>
      <div className="hero-visual">
        <div className="orbit orbit-outer" />
        <div className="orbit orbit-middle" />
        <div className="orbit orbit-inner" />
        <span className="orbit-dot first" /><span className="orbit-dot second" />
        <button className="power-button" onClick={overview?.installed ? power : openSettings} disabled={!overview || busy}
          aria-label={online ? '停止核心' : overview?.installed ? '启动核心' : '安装核心'} aria-pressed={online}>
          <Power size={36} strokeWidth={1.55} />
        </button>
      </div>
    </section>

    <div className="stats">
      {[
        { title: '下载速率', icon: ArrowDown, rate: rate?.down, total: totals?.downloadTotal, className: 'download' },
        { title: '上传速率', icon: ArrowUp, rate: rate?.up, total: totals?.uploadTotal, className: 'upload' },
      ].map(({ title, icon: Icon, rate, total, className }) => {
        const [value, unit] = rate === undefined ? ['—', ''] : bytes(rate)
        return <div className="stat" key={title}><span className={'metric-icon ' + className}><Icon size={17} /></span>
          <div><div className="label">{title}</div><strong>{value} <small>{unit && unit + '/s'}</small></strong>
            <div className="muted stat-detail">累计 {total === undefined ? '—' : formatBytes(total)}</div>
          </div></div>
      })}
      <div className="stat last-stat"><span className="metric-icon"><CircuitBoard size={17} /></span>
        <div><div className="label">本地代理</div><strong className="endpoint">{overview?.port ?? '—'}</strong>
          <div className="muted stat-detail">{overview?.systemProxyActive ? '系统代理已开启' : overview?.port ? '应用可手动使用此代理地址' : stateLabel(overview?.state)}</div>
        </div>
      </div>
    </div>

    <div className="dashboard-grid">
      <section className="panel chart-panel">
        <div className="section-head"><h2><Activity size={17} />实时流量</h2>
          <div className="legend"><span>下载</span><span>上传</span></div></div>
        {trafficStatus && <p className="muted traffic-status">{trafficStatus}</p>}
        <TrafficChart samples={online ? traffic.samples : emptyTraffic.samples} />
      </section>
      <section className="panel mode-panel">
        <div className="section-head"><h2>代理模式</h2></div>
        <div className="mode-list">
          {modes.map(({ value, label, detail, icon: Icon }) => {
            const selected = liveMode === value || (value === 'global' && liveMode === 'proxy')
            return <button key={value} className={selected ? 'mode selected' : 'mode'} aria-pressed={selected}
              disabled={!online || busy} onClick={() => setMode(value)}>
              <Icon size={17} /><span><strong>{label}</strong><small>{detail}</small></span><i />
            </button>
          })}
        </div>
        <div className="proxy-actions">
          <button className="btn" onClick={openTerminal} disabled={!overview?.port || busy}><Terminal size={16} />打开代理终端</button>
          <button className="btn" onClick={testProxy} disabled={!overview?.port || busy || probe?.state === 'running'}>
            <Radio size={16} />{probe?.state === 'running' ? '正在测试' : '测试代理'}
          </button>
        </div>
        {online && probe?.state === 'ok' && <p className="probe-result" role="status">代理访问成功 · {probe.elapsed} ms</p>}
        {online && probe?.state === 'failed' && <p className="probe-result failed" role="alert">{probe.reason}</p>}
      </section>
    </div>
  </>
}
