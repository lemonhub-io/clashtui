import { useState } from 'react'
import type { Theme } from '@tauri-apps/api/window'
import {
  ArrowDownToLine, ArrowRight, ArrowUpRight, Cable, CircleCheck, FileCode2, FileDown,
  FolderOpen, Layers3, Link2, ListFilter, Moon, Plus, Radio, RefreshCw, ScrollText, Search, Sun,
  SlidersHorizontal, Terminal, Trash2, X,
} from 'lucide-react'
import { coreName, formatBytes, type Action, type Connections, type Group, type Library, type Overview, type Profile } from './api'
import { stateLabel } from './Dashboard'

export function Empty({ title, detail, icon: Icon = Radio }: { title: string; detail: string; icon?: typeof Radio }) {
  return <div className="empty"><Icon size={25} strokeWidth={1.6} /><h2>{title}</h2><p>{detail}</p></div>
}

export function Nodes({ groups, online, busy, act }: {
  groups: Group[] | null; online: boolean; busy: boolean;
  act: <T = void>(action: Action, notice?: string) => Promise<T | undefined>;
}) {
  const [selection, setSelection] = useState('')
  const [query, setQuery] = useState('')
  const [delays, setDelays] = useState<Record<string, number | null>>({})
  const [testing, setTesting] = useState<string | null>(null)
  const group = groups?.find(({ name }) => name === selection) ?? groups?.[0]
  const visible = group?.members.filter(({ name }) => name.toLowerCase().includes(query.trim().toLowerCase())) ?? []
  async function test(name?: string) {
    if (!group) return
    setTesting(name ?? group.name)
    try {
      if (name) {
        const result = await act<number | null>({ type: 'testNode', name })
        setDelays(previous => ({ ...previous, [name]: result ?? null }))
      } else {
        const result = await act<Record<string, number>>({ type: 'testGroup', name: group.name })
        if (result) setDelays(previous => ({ ...previous, ...result }))
      }
    } finally {
      setTesting(null)
    }
  }
  if (!online) return <Empty title="核心尚未连接" detail="启动代理核心后查看策略组与可用节点" />
  if (!groups) return <Empty title="正在读取节点" detail="正在连接核心控制接口" />
  if (!group) return <Empty title="没有策略组" detail="应用包含策略组的订阅或配置文件" />

  return <>
    <div className="page-tools">
      <label className="search"><Search size={16} /><input aria-label="搜索节点" placeholder="搜索节点" value={query} onChange={event => setQuery(event.target.value)} /></label>
      <button className="btn" disabled={busy || testing !== null} onClick={() => test()}><Radio size={16} />{testing === group.name ? '正在测速' : '策略组测速'}</button>
    </div>
    <div className="node-layout">
      <section className="panel groups">
        <h2><Layers3 size={16} />策略组</h2>
        {groups.map(item => <button className={item.name === group.name ? 'group selected' : 'group'} key={item.name}
          onClick={() => setSelection(item.name)} aria-pressed={item.name === group.name}>
          <div><strong>{item.name}</strong><small>{item.current || item.kind}</small></div><span>{item.members.length}</span>
        </button>)}
      </section>
      <section className="panel node-list">
        <div className="section-head"><h2>{group.name}</h2><span className="muted">{visible.length} 个节点</span></div>
        {!visible.length && <Empty title="没有匹配的节点" detail="更换搜索条件查看节点" icon={Search} />}
        {visible.map(node => {
          const selected = node.name === group.current
          const delay = node.name in delays ? delays[node.name] : node.delay
          return <div className={selected ? 'node current' : 'node'} key={node.name}>
            <button className="node-select text-button" disabled={busy || group.kind.toLowerCase() !== 'selector'} onClick={() => act({ type: 'selectNode', group: group.name, name: node.name }, '已切换节点')}>
              {selected ? <CircleCheck size={17} /> : <span className="node-dot" />}
              <span><strong>{node.name}</strong>{node.kind && <small>{node.kind}</small>}</span>
            </button>
            <button className={'delay ' + (delay == null ? '' : delay ? 'measured' : 'timeout')} disabled={busy || testing !== null}
              title="测试节点延迟" aria-label={'测试节点延迟 ' + node.name} onClick={() => test(node.name)}>
              {testing === node.name ? '测速中' : delay == null ? '测速' : delay ? delay + ' ms' : '超时'}
            </button>
          </div>
        })}
      </section>
    </div>
  </>
}

export function Profiles({ data, busy, showAdd, showOptions, showApply, pick, act, confirm }: {
  data: Library | null; busy: boolean;
  showAdd: () => void; showOptions: (profile: Profile) => void; showApply: (name: string) => void;
  pick: (type: 'importProfile' | 'importTemplate') => void;
  act: (action: Action, notice?: string) => void;
  confirm: (name: string, action: Action) => void;
}) {
  const [templates, setTemplates] = useState(false)
  return <>
    <div className="page-tools wrap">
      <div className="segmented" aria-label="配置类型">
        <button className={!templates ? 'selected' : ''} onClick={() => setTemplates(false)}>订阅与配置</button>
        <button className={templates ? 'selected' : ''} onClick={() => setTemplates(true)}>模板</button>
      </div>
      {templates ? <button className="btn primary" disabled={busy} onClick={() => pick('importTemplate')}><FileDown size={16} />导入模板</button>
        : <div className="button-row">
          <button disabled={busy || !data?.profiles.some(item => item.kind !== 'file')} className="btn" onClick={() => act({ type: 'refreshAll' }, '配置已更新')}><RefreshCw size={16} />更新全部</button>
          <button disabled={busy} className="btn" onClick={() => pick('importProfile')}><FileDown size={16} />导入文件</button>
          <button disabled={busy} className="btn primary" onClick={showAdd}><Plus size={17} />添加订阅</button>
        </div>}
    </div>
    {templates ? data?.templates.length ? <section className="panel rows">
      {data.templates.map(name => <div className="data-row" key={name}>
        <span className="row-icon"><Layers3 size={19} /></span><div className="row-title"><strong>{name}</strong></div>
        <button className="btn" disabled={busy} onClick={() => showApply(name)}><Plus size={15} />生成配置</button>
        <button className="icon-button danger" disabled={busy} aria-label={'删除模板 ' + name} onClick={() => confirm(name, { type: 'deleteTemplate', name })}><Trash2 size={17} /></button>
      </div>)}
    </section> : <Empty title="暂无模板" detail="导入模板以生成可重复使用的代理配置" icon={Layers3} />
    : <section className="panel rows">
      <div className="data-row">
        <span className="row-icon"><Cable size={19} /></span>
        <div className="row-title"><strong>默认配置</strong><small>使用本地核心配置</small></div>
        {data && (data.current ? <button className="btn" disabled={busy} onClick={() => act({ type: 'activateProfile' }, '已应用默认配置')}>应用</button>
          : <span className="tag active-tag"><CircleCheck size={14} />当前使用</span>)}
      </div>
      {data?.profiles.map(item => <div className="data-row" key={item.name}>
        <span className="row-icon">{item.kind === 'subscription' ? <Link2 size={19} /> : <FileCode2 size={19} />}</span>
        <div className="row-title"><strong>{item.name}</strong><small>{[item.source, item.updatedAt && new Date(item.updatedAt * 1000).toLocaleString('zh-CN')].filter(Boolean).join(' · ') || '本地配置'}</small></div>
        {data.current === item.name ? <span className="tag active-tag"><CircleCheck size={14} />当前使用</span>
          : <button className="btn" disabled={busy} onClick={() => act({ type: 'activateProfile', name: item.name }, '配置已应用')}>应用</button>}
        {item.kind !== 'file' && <button className="icon-button" title="更新配置" aria-label={'更新配置 ' + item.name} disabled={busy} onClick={() => act({ type: 'refreshProfile', name: item.name }, '配置已更新')}><RefreshCw size={16} /></button>}
        <button className="icon-button" title="配置选项" aria-label={'配置选项 ' + item.name} disabled={busy} onClick={() => showOptions(item)}><SlidersHorizontal size={16} /></button>
        <button className="icon-button danger" title="删除配置" aria-label={'删除配置 ' + item.name} disabled={busy || data.current === item.name} onClick={() => confirm(item.name, { type: 'deleteProfile', name: item.name })}><Trash2 size={16} /></button>
      </div>)}
    </section>}
  </>
}

export function ActivityPage({ data, online, busy, disconnect, log, refreshLog }: {
  data: Connections | null; online: boolean; busy: boolean; disconnect: (id?: string) => void;
  log: string | null; refreshLog: () => void;
}) {
  const [tab, setTab] = useState<'connections' | 'logs'>('connections')
  const [query, setQuery] = useState('')
  const [paused, setPaused] = useState<Connections | null>(null)
  const connections = (paused ?? data)?.connections ?? []
  const visible = connections.filter(link => [
    link.metadata?.host, link.metadata?.destinationIP, link.metadata?.process, ...link.chains,
  ].some(value => value?.toLowerCase().includes(query.toLowerCase())))
  return <>
    <div className="page-tools wrap">
      <div className="segmented" aria-label="监控页面">
        <button className={tab === 'connections' ? 'selected' : ''} onClick={() => setTab('connections')}>网络连接</button>
        <button className={tab === 'logs' ? 'selected' : ''} onClick={() => { setTab('logs'); refreshLog() }}>服务日志</button>
      </div>
      {tab === 'logs' ? <button className="btn" onClick={refreshLog}><RefreshCw size={16} />读取最新日志</button>
        : <div className="button-row"><button className="btn" disabled={!data && !paused} onClick={() => setPaused(paused ? null : data)}>{paused ? '继续更新' : '暂停列表'}</button>
          <button className="btn" disabled={busy || !online || !(data?.connections?.length)} onClick={() => disconnect()}>断开全部</button></div>}
    </div>
    {tab === 'logs' ? log ? <pre className="panel log" aria-label="服务日志">{log}</pre>
        : <Empty title={log === null ? '等待日志' : '暂无服务日志'} detail="可读取当前核心的用户服务记录" icon={ScrollText} />
      : <>
        <div className="page-tools"><label className="search"><ListFilter size={16} /><input placeholder="按主机或进程筛选" aria-label="筛选连接" value={query} onChange={event => setQuery(event.target.value)} /></label>
          <span className="muted">{visible.length} 个连接</span></div>
        {!visible.length ? <Empty title={online ? '没有匹配的连接' : '核心尚未连接'} detail={online ? '通过代理的活动连接将在此显示' : '启动核心后查看实时网络连接'} icon={Cable} />
          : <div className="panel table-wrap"><table>
            <thead><tr><th>目标</th><th>策略</th><th>下载</th><th>上传</th><th aria-label="操作" /></tr></thead>
            <tbody>{visible.map(link => <tr key={link.id}>
              <td><strong>{link.metadata?.host || link.metadata?.destinationIP || '未知主机'}</strong><small>{[link.metadata?.network?.toUpperCase(), link.metadata?.process, link.metadata?.destinationPort].filter(Boolean).join(' · ')}</small></td>
              <td>{link.chains.join(' / ')}</td><td>{formatBytes(link.download)}</td><td>{formatBytes(link.upload)}</td>
              <td><button className="icon-button danger" title="断开连接" aria-label="断开连接" disabled={!online || busy} onClick={() => disconnect(link.id)}><X size={16} /></button></td>
            </tr>)}</tbody>
          </table></div>}
      </>}
  </>
}

export function Settings({ overview, busy, act, pickCore, confirmSwitch, theme, changeTheme }: {
  overview: Overview | null; busy: boolean; act: (action: Action, notice?: string) => void;
  pickCore: () => void; confirmSwitch: (core: 'mihomo' | 'singbox') => void;
  theme: Theme; changeTheme: (theme: Theme) => void;
}) {
  const online = overview?.state === 'active'
  return <div className="settings">
    <section className="panel rows">
      <div className="data-row">
        <div className="row-title"><strong id="appearance-label">外观</strong></div>
        <div className="segmented" role="group" aria-labelledby="appearance-label">
          <button className={theme === 'light' ? 'selected' : ''} aria-pressed={theme === 'light'} onClick={() => changeTheme('light')}>
            <Sun size={15} />浅色
          </button>
          <button className={theme === 'dark' ? 'selected' : ''} aria-pressed={theme === 'dark'} onClick={() => changeTheme('dark')}>
            <Moon size={15} />深色
          </button>
        </div>
      </div>
    </section>
    <section className="panel rows">
      <div className="section-head"><h2>网络接管</h2></div>
      <div className="data-row">
        <div className="row-title"><strong>系统代理</strong>
          <small>{overview?.systemProxyActive ? '已应用到桌面代理设置' : overview?.systemProxy && !online ? '核心启动后自动应用' : '适用于遵循桌面代理设置的应用'}</small>
        </div>
        <button className="switch" role="switch" aria-label="系统代理" aria-checked={overview?.systemProxy ?? true}
          disabled={!overview || busy} onClick={() => act({ type: 'systemProxy', enable: !overview?.systemProxy })} />
      </div>
      <div className="data-row">
        <div className="row-title"><strong>TUN 模式</strong><small>{overview?.tun ? '已接管系统路由' : '接管系统路由并需要管理员认证'}</small></div>
        <button className="switch" role="switch" aria-label="TUN 模式" aria-checked={Boolean(overview?.tun)}
          disabled={!overview?.installed || busy} onClick={() => act({ type: 'tun', enable: !overview?.tun })} />
      </div>
    </section>
    <section className="panel rows"><div className="section-head"><h2>代理核心</h2></div>
      <div className="data-row"><div className="row-title"><strong>当前核心</strong><small>{overview?.version ?? stateLabel(overview?.state)}</small></div>
        <div className="segmented" aria-label="选择核心">
          {(['mihomo', 'singbox'] as const).map(core => <button key={core} className={overview?.core === core ? 'selected' : ''}
            disabled={!overview || busy} onClick={() => { if (overview?.core !== core) confirmSwitch(core) }}>{coreName(core)}</button>)}
        </div>
      </div>
      <div className="data-row wrap"><div className="row-title"><strong>核心安装</strong><small>支持从官方发布下载或导入本地二进制文件</small></div>
        <div className="button-row"><button className="btn" disabled={!overview || busy} onClick={pickCore}><FileDown size={16} />导入核心</button>
          <button className="btn primary" disabled={!overview || busy} onClick={() => act({ type: 'installCore' }, '核心安装完成')}><ArrowDownToLine size={16} />{overview?.installed ? '更新核心' : '下载核心'}</button></div>
      </div>
      <div className="data-row"><div className="row-title"><strong>登录后启动核心</strong><small>通过 systemd 用户服务启动</small></div>
        <button className="switch" role="switch" aria-label="登录后启动核心" aria-checked={Boolean(overview?.autoStart)}
          disabled={!overview?.installed || busy} onClick={() => act({ type: 'autoStart', enable: !overview?.autoStart }, '设置已保存')} />
      </div>
      <div className="data-row"><div className="row-title"><strong>核心服务</strong><small>{stateLabel(overview?.state)}</small></div>
        <div className="button-row">
          <button className="btn" disabled={!overview?.installed || busy} onClick={() => act({ type: 'power', enable: !online })}>{online ? '停止' : '启动'}</button>
          <button className="btn" disabled={!online || busy} onClick={() => act({ type: 'restart' }, '核心已重启')}><RefreshCw size={15} />重启</button>
        </div>
      </div>
    </section>
    <section className="panel rows"><div className="section-head"><h2>桌面集成</h2></div>
      <div className="data-row"><span className="row-icon"><Terminal size={18} /></span><div className="row-title"><strong>代理终端</strong><small>让终端内启动的程序继承本地代理</small></div>
        <button className="btn" disabled={!overview?.port || busy} onClick={() => act({ type: 'proxyTerminal' })}>打开 <ArrowRight size={14} /></button></div>
      <div className="data-row"><span className="row-icon"><FolderOpen size={18} /></span><div className="row-title"><strong>配置目录</strong><small>包含订阅缓存和核心覆盖配置</small></div>
        <button className="btn" onClick={() => act({ type: 'openFolder' })}>打开 <ArrowRight size={14} /></button></div>
      <div className="data-row"><img className="about-mark" src="/lemonroute.png" alt="" /><div className="row-title"><strong>LemonRoute 0.4.0</strong><small>Zorin OS 17 · XFCE</small></div>
        <button className="btn" onClick={() => act({ type: 'openReleases' })}>发布页面 <ArrowUpRight size={14} /></button></div>
    </section>
  </div>
}
