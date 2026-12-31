export type Language = 'zh-CN' | 'en-US'
export type Translate = (zh: string, en: string) => string
export const pages = ['packages', 'tasks', 'downloads', 'buckets', 'cache', 'settings', 'about'] as const
export type Page = (typeof pages)[number]
export type PackageView = 'installed' | 'catalog' | 'updates'
// Package shortcuts change the scope of a single workspace.
export const shortcuts: Record<Page, string> = {
  packages: 'Ctrl+1',
  tasks: 'Ctrl+4',
  downloads: 'Ctrl+J',
  buckets: 'Ctrl+5',
  cache: 'Ctrl+6',
  settings: 'Ctrl+7',
  about: 'Ctrl+8',
}
export type Mode = { demo: boolean; version: string; mica: boolean }

export type PackageSource = { name: string; url: string }

export type Settings = {
  language: Language
  theme: 'light' | 'dark' | 'system'
  pinned: boolean
  opaque: boolean
  reduceMotion: boolean
  inspector: boolean
  compact: boolean
  minimizeToTray: boolean
  refreshMinutes: number
  disabledManagers: string[]
  managerSources: Record<string, PackageSource>
  root: string | null
  backend: 'auto' | 'native' | 'mdm'
  mode: 'cli' | 'ipc'
  connections: number
  ghproxyEnabled: boolean
  ghproxyUrl: string | null
  cli: string | null
  proxy: string | null
  dns: string | null
  adapter: string | null
}

export type Environment = {
  root: string
  global: string
  cache: string
  config: string
  arch: string
  scoopVersion: string | null
  powershell: string | null
  mdm: string | null
  ipc: boolean
  tools: Record<string, string>
  admin: boolean
  windows: boolean
}

export type Installed = {
  version: string
  held: boolean
  global: boolean
  updated: number
  location: string
  previous: string[]
  broken: boolean
}

export type Package = {
  id: string
  name: string
  bucket: string
  description: string
  latest: string | null
  arch: string
  supported: boolean
  installed: Installed | null
  updatable: boolean
  homepage: string | null
  license: string | null
  depends: string[]
  notes: string[]
  manifest: string
  modified: number
}

export type Bucket = {
  name: string
  source: string | null
  path: string
  count: number
  updated: number
}
export type CacheFile = { file: string; app: string; version: string; size: number; modified: number }
export type Catalog = {
  environment: Environment
  packages: Package[]
  cache: CacheFile[]
  buckets: Bucket[]
  warnings: string[]
  scannedAt: number
  elapsedMs: number
}

export type GlobalInstance = {
  key: string
  rootKey: string
  binKey: string
  root: string
  bin: string
  registry: string | null
}
export type ManagerRecord = {
  id: string
  name: string
  version: string
  available: string | null
  multiple: boolean
  pin: string | null
  description?: string
  location?: string | null
  installations?: { version: string; arch: string | null; location?: string | null }[]
  local?: boolean
  versionChecked?: boolean
}
export type ManagerMatches = {
  packages: ManagerRecord[]
  ignored: number
  limited?: boolean
  instance?: GlobalInstance | null
}
export type ManagerInventory = ManagerMatches & {
  version: string
  warning: string | null
  checkedAt: number
  supportsPins: boolean
}
export type PackageAction =
  'install' | 'update' | 'download' | 'uninstall' | 'hold' | 'unhold' | 'reset' | 'cleanup'
export type Request = {
  manager: string
  source?: PackageSource
  instance?: string
  targetVersion?: string
} & (
  | { kind: Exclude<PackageAction, 'reset'>; id: string }
  | { kind: 'reset'; id: string; version: string | null }
  | { kind: 'sync' }
  | { kind: 'addBucket'; name: string; url: string | null }
  | { kind: 'removeBucket'; name: string }
  | { kind: 'clearCache'; files: CacheFile[] }
  | { kind: 'installMdm' }
)

export type Phase =
  'queued' | 'running' | 'downloading' | 'cancelling' | 'cancelled' | 'succeeded' | 'failed'
export type Progress = {
  downloaded: number
  total: number | null
  speed: number | null
  connections: number | null
}
export type SpeedPoint = {
  elapsed: number
  speed: number
  downloaded: number
  connections: number | null
}
export type Transfer = {
  id: number
  file: string
  transport: string
  viaProxy: boolean
  state: 'downloading' | 'verifying' | 'verified' | 'failed' | 'cancelled'
  started: number
  elapsed: number
  progress: Progress | null
  peak: number | null
}
export type Task = {
  id: number
  request: Request
  phase: Phase
  created: number
  started: number | null
  finished: number | null
  downloads?: Transfer[]
  progress: Progress | null
  error: string | null
  logs: string[]
}

export type Target =
  | {
      kind: 'root' | 'cache' | 'global' | 'repo' | 'powershell' | 'mdm' | 'argus'
    }
  | { kind: 'homepage'; manager: string; id: string; instance?: string }
  | { kind: 'app'; manager: string; id: string; instance?: string }
  | { kind: 'managerGuide'; manager: string }
  | { kind: 'bucket'; name: string }

export type Notice = 'catalog' | 'tasks' | 'busy'
export interface Client {
  mode: Mode
  settings: () => Promise<Settings>
  configure: (settings: Settings) => Promise<boolean>
  catalog: () => Promise<Catalog>
  testGhproxy: (prefix: string) => Promise<number | null>
  sources: (manager: string) => Promise<PackageSource[]>
  testSource: (manager: string, source: PackageSource) => Promise<number | null>
  inventory: (manager: string, checkUpdates?: boolean) => Promise<ManagerInventory>
  search: (manager: string, query: string, instance?: string) => Promise<ManagerMatches>
  details: (manager: string, id: string, instance?: string) => Promise<string>
  tasks: () => Promise<Task[]>
  downloadSamples: (taskId: number, downloadId: number) => Promise<SpeedPoint[]>
  refresh: () => Promise<void>
  enqueue: (requests: Request[]) => Promise<number[]>
  cancel: (id: number) => Promise<void>
  clearHistory: () => Promise<void>
  open: (target: Target) => Promise<void>
  choosePath: (cli: boolean) => Promise<string | null>
  exportList: () => Promise<boolean>
  subscribe: (notify: (change: Notice) => void) => Promise<() => void>
}
