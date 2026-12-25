import { localize, t, type NativeMessage } from './locale'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'

export const types = {
  spring: 'Spring Boot',
  npm: 'npm',
  node: 'Node.js',
  go: 'Go',
  python: 'Python',
  java: 'Java',
  jar: 'JAR',
  maven: 'Maven',
  gradle: 'Gradle',
  cargo: 'Cargo',
  get shell() {
    return t('自定义启动', 'Custom Command')
  },
}
export type Kind = keyof typeof types
export const kinds = Object.keys(types) as Kind[]
export type Worktree = { path: string; identity: string }
export interface Service {
  id: string
  worktree?: Worktree
  name: string
  kind: Kind
  cwd: string
  moduleDir: string
  tool: string
  mode: string
  target: string
  runtime: string
  profile: string
  args: string
  options: string
  env: string
  envFile: string
}
export interface Candidate {
  service: Service
  source: string
  hint: NativeMessage
  origin: string
  warnings: NativeMessage[]
}
export interface Scan {
  entries: Candidate[]
  merged: number
  limited: boolean
  skipped: NativeMessage[]
}
export const phases = {
  stopped: ['已停止', 'Stopped'],
  starting: ['启动中', 'Starting'],
  building: ['构建中', 'Building'],
  running: ['运行中', 'Running'],
  stopping: ['停止中', 'Stopping'],
  failed: ['异常退出', 'Failed'],
  finished: ['已结束', 'Finished'],
} as const
export interface Status {
  phase: keyof typeof phases
  pid: number | null
  exitCode: number | null
  signal: number | null
  started: number
  ended: number
  active: boolean
  ports: number[]
  udp: number[]
  cpu: number
  rss: number
  launchMs: number | null
  listenMs: number | null
  seq: number
}
export type States = Record<string, Status | undefined>
export type Action = 'start' | 'stop' | 'restart' | 'rebuild'
export interface Line extends NativeMessage {
  seq: number
  time: number
  stream: string
  partial?: boolean
}

export function create(kind: Kind = 'spring', cwd = ''): Service {
  const defaults: Partial<Record<Kind, string>> = {
    go: '.',
    maven: 'spring-boot:run',
    gradle: 'bootRun',
    python: 'main.py',
  }
  return {
    id: crypto.randomUUID(),
    name: '',
    kind,
    cwd,
    moduleDir: '',
    mode: kind === 'spring' ? 'direct' : '',
    tool: kind === 'npm' ? 'npm' : kind === 'spring' ? 'maven' : '',
    target: defaults[kind] ?? '',
    runtime: '',
    profile: '',
    args: '',
    options: '',
    env: '',
    envFile: '',
  }
}

export const base = (path: string) => path.split('/').filter(Boolean).at(-1) ?? path
export const homePath = (path: string) => path.replace(/^\/Users\/[^/]+\//, '~/')
export const label = (s: Service) => (s.kind === 'npm' ? s.tool : types[s.kind])
export const matches = (s: Service, q: string) =>
  [s.name, s.cwd, label(s), s.target].join(' ').toLowerCase().includes(q.trim().toLowerCase())
export function duration(start: number, end: number) {
  const sec = Math.max(0, Math.floor((end - start) / 1000))
  return [Math.floor(sec / 3600), Math.floor(sec / 60) % 60, sec % 60]
    .map((n) => String(n).padStart(2, '0'))
    .join(':')
}

const nativeTip = () =>
  t('请在 Code Launcher 桌面应用中操作', 'Open the Code Launcher desktop app to continue.')
export const request = <T>(cmd: string, data?: Record<string, unknown>): Promise<T> =>
  isTauri()
    ? invoke<T>(cmd, data).catch((error) => {
        if (typeof error?.text === 'string') throw localize(error)
        throw error
      })
    : cmd === 'list' || cmd === 'statuses'
      ? Promise.resolve((cmd === 'list' ? [] : {}) as T)
      : Promise.reject(nativeTip())
export const pick = (directory = true) =>
  isTauri() ? open({ directory, multiple: false }) : Promise.reject<string | null>(nativeTip())
export const pickFolders = () =>
  isTauri() ? open({ directory: true, multiple: true }) : Promise.reject<string[] | null>(nativeTip())
