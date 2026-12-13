import { useCallback, useEffect, useLayoutEffect, useRef, useState, type FormEvent } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow, type Theme } from '@tauri-apps/api/window'
import { open } from '@tauri-apps/plugin-dialog'
import { Activity, CircleAlert, CircleCheck, Gauge, GitFork, Layers3, LoaderCircle, Settings2, X } from 'lucide-react'
import { api, coreName, type Action, type Connections, type Core, type Group, type Library, type Overview, type Profile } from './api'
import { Dashboard, stateLabel, type Sample } from './Dashboard'
import { ActivityPage, Nodes, Profiles, Settings } from './Pages'

const nav = [
  { id: 'dashboard', label: '总览', title: '连接总览', icon: Gauge },
  { id: 'nodes', label: '代理节点', title: '代理节点', icon: GitFork },
  { id: 'profiles', label: '订阅配置', title: '订阅配置', icon: Layers3 },
  { id: 'activity', label: '连接监控', title: '连接监控', icon: Activity },
  { id: 'settings', label: '设置', title: '设置', icon: Settings2 },
] as const
type Page = typeof nav[number]['id']
const themeKey = 'lemonroute.theme'

function savedTheme(): Theme {
  try {
    return localStorage.getItem(themeKey) === 'light' ? 'light' : 'dark'
  } catch {
    return 'dark'
  }
}

type Modal =
  | { kind: 'subscription' }
  | { kind: 'apply'; name: string }
  | { kind: 'options'; profile: Profile }
  | { kind: 'confirm'; title: string; description: string; action: Action; notice: string; danger?: boolean }

function errorText(error: unknown) {
  const reason = String(error)
  const translations: Record<string, string> = {
    'Another LemonRoute operation is in progress': '另一个操作正在进行',
    'Install the core in Settings first': '请先在设置中安装核心',
    'This profile name already exists': '此配置名称已存在',
    'Enter a valid name': '请输入有效名称',
    'The subscription did not return a Mihomo profile': '订阅未返回 Mihomo 配置',
    'The subscription did not return a sing-box profile': '订阅未返回 sing-box 配置',
    'The core did not become ready. Check its service logs': '核心启动超时，请查看服务日志',
  }
  return translations[reason] ?? reason
}

export function App() {
  const [theme, setTheme] = useState(savedTheme)
  const [page, setPage] = useState<Page>('dashboard')
  const [overview, setOverview] = useState<Overview | null>(null)
  const [library, setLibrary] = useState<Library | null>(null)
  const [groups, setGroups] = useState<Group[] | null>(null)
  const [connections, setConnections] = useState<Connections | null>(null)
  const [logs, setLogs] = useState<string | null>(null)
  const [samples, setSamples] = useState<Sample[]>([])
  const [busy, setBusy] = useState(false)
  const [modal, setModal] = useState<Modal | null>(null)
  const [toast, setToast] = useState<{ text: string; error: boolean } | null>(null)
  const [pageError, setPageError] = useState('')
  const [detailError, setDetailError] = useState('')
  const requestVersion = useRef(0)
  const running = useRef(false)
  const previous = useRef<{ down: number; up: number; now: number } | null>(null)
  const content = useRef<HTMLElement>(null)
  const dialog = useRef<HTMLDialogElement>(null)
  const online = overview?.state === 'active'

  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme
  }, [theme])

  useEffect(() => {
    if (!isTauri()) return
    void getCurrentWindow().setTheme(theme).catch(() => {
      // The webview palette is already applied if GTK cannot set a native theme.
    })
  }, [theme])

  function changeTheme(next: Theme) {
    setTheme(next)
    try {
      localStorage.setItem(themeKey, next)
    } catch {
      // The user can still change the theme for this session.
    }
  }

  useEffect(() => {
    content.current?.scrollTo(0, 0)
    setDetailError('')
  }, [page])

  useEffect(() => {
    if (!toast || toast.error) return
    const timer = window.setTimeout(() => setToast(null), 3600)
    return () => clearTimeout(timer)
  }, [toast])

  useEffect(() => {
    const node = dialog.current
    if (!node) return
    if (modal && !node.open) node.showModal()
    if (!modal && node.open) node.close()
  }, [modal])

  const status = useCallback(async () => {
    const version = ++requestVersion.current
    try {
      const next = await api.overview()
      if (version === requestVersion.current) {
        setOverview(next)
        setPageError('')
      }
    } catch (error) {
      if (version === requestVersion.current) setPageError(errorText(error))
    }
  }, [])

  const loadLibrary = useCallback(async () => {
    try { setLibrary(await api.library()) }
    catch (error) { setDetailError(errorText(error)) }
  }, [])

  useEffect(() => {
    if (busy) return
    let alive = true
    let timer: number
    const update = async () => {
      await status()
      if (alive) timer = window.setTimeout(update, document.hidden ? 12000 : 5500)
    }
    void update()
    return () => { alive = false; clearTimeout(timer) }
  }, [busy, status])

  useEffect(() => {
    if (page === 'profiles' && !busy) void loadLibrary()
  }, [page, busy, overview?.core, loadLibrary])

  useEffect(() => {
    if (page !== 'nodes' || !online || busy) return
    let alive = true
    let timer: number
    const update = async () => {
      try {
        const next = await api.groups()
        if (alive) { setGroups(next); setDetailError('') }
      } catch (error) {
        if (alive) setDetailError(errorText(error))
      }
      if (alive) timer = window.setTimeout(update, document.hidden ? 15000 : 6500)
    }
    void update()
    return () => { alive = false; clearTimeout(timer) }
  }, [page, online, busy, overview?.core])

  useEffect(() => {
    previous.current = null
    setSamples([])
    setConnections(null)
    setGroups(null)
    setLogs(null)
  }, [online, overview?.core])

  useEffect(() => {
    if (!online || (page !== 'dashboard' && page !== 'activity')) return
    let alive = true
    let timer: number
    const sample = async () => {
      if (!document.hidden) {
        try {
          const next = await api.connections()
          if (!alive) return
          setConnections(next)
          setDetailError('')
          const value = { down: next.downloadTotal ?? 0, up: next.uploadTotal ?? 0, now: performance.now() }
          const last = previous.current
          previous.current = value
          if (last) {
            const seconds = (value.now - last.now) / 1000
            if (seconds > 0 && seconds < 12 && value.down >= last.down && value.up >= last.up) {
              setSamples(history => [...history.slice(-39), { down: (value.down - last.down) / seconds, up: (value.up - last.up) / seconds }])
            }
          }
        } catch (error) {
          if (alive) setDetailError(errorText(error))
        }
      }
      if (alive) timer = window.setTimeout(sample, document.hidden ? 6500 : 1600)
    }
    void sample()
    return () => { alive = false; clearTimeout(timer) }
  }, [online, page, overview?.core])

  const act = useCallback(async <T,>(action: Action, notice?: string): Promise<T | undefined> => {
    const probe = action.type === 'testNode' || action.type === 'testGroup'
    if (running.current && !probe) return
    if (!probe) {
      running.current = true
      requestVersion.current += 1
      setBusy(true)
    }
    try {
      const result = await api.perform<T>(action)
      if (notice) setToast({ text: notice, error: false })
      return result
    } catch (error) {
      setToast({ text: errorText(error), error: true })
    } finally {
      if (!probe) {
        running.current = false
        setBusy(false)
      }
    }
  }, [])

  const power = useCallback(() => {
    if (overview?.installed) void act({ type: 'power', enable: !online })
  }, [overview?.installed, online, act])

  useEffect(() => {
    const subscription = listen('tray-power', power)
    return () => { void subscription.then(unlisten => unlisten()) }
  }, [power])

  const refreshLog = () => {
    void api.logs().then(setLogs).catch(error => setToast({ text: errorText(error), error: true }))
  }

  async function pick(type: 'importProfile' | 'importTemplate' | 'installCore') {
    try {
      const filters = type === 'installCore' ? undefined : [{
        name: overview?.core === 'singbox' ? 'JSON' : 'YAML',
        extensions: overview?.core === 'singbox' ? ['json'] : ['yaml', 'yml'],
      }]
      const path = await open({ multiple: false, directory: false, filters })
      if (path) await act({ type, path }, type === 'installCore' ? '核心导入完成' : '导入完成')
    } catch (error) {
      setToast({ text: errorText(error), error: true })
    }
  }

  function confirmDelete(name: string, action: Action) {
    setModal({ kind: 'confirm', title: '删除配置', description: name, action, notice: '已删除', danger: true })
  }

  function confirmSwitch(core: Core) {
    const action: Action = { type: 'switchCore', core }
    if (!online) {
      void act(action, '核心已切换')
    } else {
      setModal({ kind: 'confirm', title: '切换到 ' + coreName(core), description: '当前运行的核心将停止', action, notice: '核心已切换' })
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!modal || busy) return
    const data = new FormData(event.currentTarget)
    const name = String(data.get('name') ?? '').trim()
    let result: unknown
    switch (modal.kind) {
      case 'confirm': result = await act(modal.action, modal.notice); break
      case 'subscription': result = await act({ type: 'addSubscription', name, url: String(data.get('url')).trim() }, '订阅已添加'); break
      case 'apply': result = await act({ type: 'applyTemplate', template: modal.name, name }, '配置已生成'); break
      case 'options': result = await act({ type: 'profileOptions', name: modal.profile.name, withProxy: data.has('proxy'), inline: data.has('inline') }, '设置已保存'); break
    }
    if (result !== undefined) setModal(null)
  }

  const modalTitle = !modal ? '' : modal.kind === 'subscription' ? '添加订阅' : modal.kind === 'apply' ? '生成配置' : modal.kind === 'options' ? '配置选项' : modal.title
  const error = pageError || detailError

  return <div className="layout">
    <aside className="sidebar">
      <div className="brand"><img src="/lemonroute.png" alt="" /><span><strong>LemonRoute</strong><small>柠径</small></span></div>
      <nav aria-label="主导航">
        {nav.map(({ id, label, icon: Icon }) => <button key={id} aria-current={page === id ? 'page' : undefined}
          className={'nav-item' + (page === id ? ' active' : '') + (id === 'settings' ? ' settings-link' : '')}
          onClick={() => setPage(id)}><Icon size={19} strokeWidth={1.8} /><span>{label}</span></button>)}
      </nav>
      <div className="sidebar-status"><i className={online ? 'dot active' : 'dot'} /><div><strong>{overview ? coreName(overview.core) : '代理核心'}</strong><small>{stateLabel(overview?.state)}</small></div></div>
    </aside>
    <main ref={content} className="main">
      <div className="main-inner">
        <header className="topbar"><h1>{nav.find(item => item.id === page)?.title}</h1>
          {busy && <span className="working" role="status"><LoaderCircle size={15} />正在处理</span>}
          {!busy && overview?.tun && <span className="tag">TUN 已启用</span>}
        </header>
        {error && <div className="notice error" role="alert"><CircleAlert size={17} />{error}</div>}
        {page === 'dashboard' && <Dashboard overview={overview} links={connections} samples={samples} busy={busy}
          power={power} setMode={mode => act({ type: 'setMode', mode }, '代理模式已切换')}
          openTerminal={() => act({ type: 'proxyTerminal' })} openSettings={() => setPage('settings')} openProfiles={() => setPage('profiles')} />}
        {page === 'nodes' && <Nodes key={overview?.core} groups={groups} online={online} busy={busy} act={act} />}
        {page === 'profiles' && <Profiles data={library} busy={busy} showAdd={() => setModal({ kind: 'subscription' })}
          showOptions={profile => setModal({ kind: 'options', profile })} showApply={name => setModal({ kind: 'apply', name })}
          pick={pick} act={act} confirm={confirmDelete} />}
        {page === 'activity' && <ActivityPage data={connections} online={online} busy={busy} log={logs} refreshLog={refreshLog}
          disconnect={id => id ? void act({ type: 'disconnect', id }, '连接已断开')
            : setModal({ kind: 'confirm', title: '断开全部连接', description: '通过代理的活动连接将关闭', action: { type: 'disconnect' }, notice: '连接已断开', danger: true })} />}
        {page === 'settings' && <Settings overview={overview} busy={busy} act={act} pickCore={() => pick('installCore')} confirmSwitch={confirmSwitch} theme={theme} changeTheme={changeTheme} />}
      </div>
    </main>
    <dialog ref={dialog} aria-labelledby="dialog-title" onCancel={event => { event.preventDefault(); if (!busy) setModal(null) }}>
      {modal && <form onSubmit={submit}>
        <div className="dialog-head"><h2 id="dialog-title">{modalTitle}</h2><button type="button" className="icon-button" aria-label="关闭" onClick={() => setModal(null)} disabled={busy}><X size={19} /></button></div>
        {modal.kind === 'confirm' && <p>{modal.description}</p>}
        {modal.kind === 'apply' && <p>{modal.name}</p>}
        {(modal.kind === 'subscription' || modal.kind === 'apply') &&
          <label className="field">名称<input name="name" required maxLength={100} placeholder="输入显示名称" /></label>}
        {modal.kind === 'subscription' && <label className="field">订阅链接<input name="url" type="url" required placeholder="https://…" autoComplete="off" spellCheck={false} /></label>}
        {modal.kind === 'options' && <><label className="check"><input name="proxy" type="checkbox" defaultChecked={modal.profile.withProxy} />通过当前代理更新</label>
          {overview?.core === 'mihomo' && <label className="check"><input name="inline" type="checkbox" defaultChecked={modal.profile.inline} />将远程规则和节点内嵌到配置</label>}</>}
        <div className="button-row modal-actions"><button type="button" className="btn" onClick={() => setModal(null)} disabled={busy}>取消</button>
          <button type="submit" className={modal.kind === 'confirm' && modal.danger ? 'btn destructive' : 'btn primary'} disabled={busy}>{busy ? '正在处理' : modal.kind === 'subscription' ? '添加' : modal.kind === 'options' ? '保存' : modal.kind === 'apply' ? '生成' : '确认'}</button></div>
        {toast?.error && <div className="notice error dialog-notice" role="alert"><CircleAlert size={16} />{toast.text}</div>}
      </form>}
    </dialog>
    {toast && !modal && <div className={'toast notice' + (toast.error ? ' error' : '')} role={toast.error ? 'alert' : 'status'}>
      {toast.error ? <CircleAlert size={18} /> : <CircleCheck size={18} />}<span>{toast.text}</span>
      <button className="icon-button" aria-label="关闭提示" onClick={() => setToast(null)}><X size={16} /></button>
    </div>}
  </div>
}
