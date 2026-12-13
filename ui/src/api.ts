import { invoke } from '@tauri-apps/api/core'

export type Core = 'mihomo' | 'singbox'
export type Mode = 'rule' | 'global' | 'direct'
export type Overview = {
  core: Core
  installed: boolean
  state: string
  version: string | null
  mode: string | null
  port: string | null
  profile: string | null
  autoStart: boolean
  tun: boolean
  systemProxy: boolean
  systemProxyActive: boolean
}
export type Profile = {
  name: string
  kind: 'subscription' | 'file' | 'template'
  source: string | null
  updatedAt: number | null
  withProxy: boolean
  inline: boolean
}
export type Library = { profiles: Profile[]; templates: string[]; current: string | null }
export type Node = { name: string; kind: string; delay: number | null }
export type Group = { name: string; kind: string; current: string | null; members: Node[] }
export type Link = {
  id: string
  metadata: { host?: string; destinationIP?: string; destinationPort?: string; network?: string; process?: string }
  upload: number
  download: number
  chains: string[]
}
export type TrafficTotals = { downloadTotal: number; uploadTotal: number }
export type Connections = TrafficTotals & { connections: Link[] | null }

export type Action =
  | { type: 'power' | 'autoStart' | 'systemProxy' | 'tun'; enable: boolean }
  | { type: 'restart' | 'proxyTerminal' | 'openFolder' | 'openReleases' | 'refreshAll' }
  | { type: 'switchCore'; core: Core }
  | { type: 'installCore'; path?: string }
  | { type: 'setMode'; mode: Mode }
  | { type: 'addSubscription'; name: string; url: string }
  | { type: 'importProfile' | 'importTemplate'; path: string }
  | { type: 'refreshProfile' | 'deleteProfile' | 'deleteTemplate' | 'testNode' | 'testGroup'; name: string }
  | { type: 'activateProfile'; name?: string }
  | { type: 'profileOptions'; name: string; withProxy: boolean; inline: boolean }
  | { type: 'applyTemplate'; template: string; name: string }
  | { type: 'selectNode'; group: string; name: string }
  | { type: 'disconnect'; id?: string }

export const api = {
  overview: () => invoke<Overview>('overview'),
  library: () => invoke<Library>('library'),
  groups: () => invoke<Group[]>('groups'),
  connections: () => invoke<Connections>('connections'),
  trafficTotals: () => invoke<TrafficTotals>('traffic_totals'),
  testConnection: () => invoke<number>('test_connection'),
  logs: () => invoke<string>('logs'),
  perform: <T = void>(action: Action) => invoke<T>('perform', { action }),
}

export const coreName = (core: Core) => core === 'mihomo' ? 'Mihomo' : 'sing-box'

export function bytes(value: number): [string, string] {
  if (!Number.isFinite(value) || value < 0) return ['0', 'B']
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let scale = 0
  while (value >= 1024 && scale < units.length - 1) {
    scale += 1
    value /= 1024
  }
  return [value.toFixed(scale && value < 100 ? 1 : 0), units[scale]]
}

export const formatBytes = (value: number) => bytes(value).join(' ')
