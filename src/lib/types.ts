export type Language = 'zh-CN' | 'en-US'
export type Translate = (zh: string, en: string) => string
export type Page =
  'packages' | 'discover' | 'updates' | 'tasks' | 'buckets' | 'cache' | 'settings' | 'about' | 'winget'
// Keep the original Ctrl+1 … Ctrl+8 shortcuts stable.
export const shortcuts: Page[] = [
  'packages',
  'discover',
  'updates',
  'tasks',
  'buckets',
  'cache',
  'settings',
  'about',
  'winget',
]
export const pages: Page[] = [...shortcuts.slice(0, 3), 'winget', ...shortcuts.slice(3, 8)]
export type Mode = { demo: boolean; version: string; mica: boolean }

export type Settings = {
  language: Language
  theme: 'light' | 'dark' | 'system'
  pinned: boolean
  opaque: boolean
  reduceMotion: boolean
  inspector: boolean
  compact: boolean
  metrics: boolean
  minimizeToTray: boolean
  refreshMinutes: number
  root: string | null
  backend: 'auto' | 'scoop' | 'mdm'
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
  scoop: string | null
  scoopVersion: string | null
  powershell: string | null
  mdm: string | null
  ipc: boolean
  winget: string | null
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

export type WinGetItem = {
  id: string
  name: string
  version: string
  available: string | null
  multiple: boolean
  pin: string | null
}
export type WinGetCatalog = {
  version: string
  packages: WinGetItem[]
  ignored: number
  warning: string | null
  checkedAt: number
  supportsPins: boolean
}
export type WinGetSearch = { packages: WinGetItem[]; ignored: number; limited: boolean }
export type WinGetAction =
  'wingetInstall' | 'wingetUpgrade' | 'wingetUninstall' | 'wingetPin' | 'wingetUnpin'
export type PackageAction =
  'install' | 'update' | 'download' | 'uninstall' | 'hold' | 'unhold' | 'reset' | 'cleanup'
export type Request =
  | { kind: Exclude<PackageAction, 'reset'>; id: string }
  | { kind: 'reset'; id: string; version: string | null }
  | { kind: 'sync' }
  | { kind: 'addBucket'; name: string; url: string | null }
  | { kind: 'removeBucket'; name: string }
  | { kind: 'clearCache'; files: CacheFile[] }
  | { kind: 'installMdm' }
  | { kind: WinGetAction; id: string }
  | { kind: 'wingetSync' }

export type Phase =
  'queued' | 'running' | 'downloading' | 'cancelling' | 'cancelled' | 'succeeded' | 'failed'
export type Progress = {
  downloaded: number
  total: number | null
  speed: number
  connections: number | null
}
export type Task = {
  id: number
  request: Request
  phase: Phase
  created: number
  started: number | null
  finished: number | null
  progress: Progress | null
  error: string | null
  logs: string[]
}

export type Target =
  | {
      kind:
        | 'root'
        | 'cache'
        | 'global'
        | 'repo'
        | 'scoop'
        | 'powershell'
        | 'guide'
        | 'mdm'
        | 'argus'
        | 'winget'
    }
  | { kind: 'app' | 'homepage'; id: string }
  | { kind: 'bucket'; name: string }

export type Notice = 'catalog' | 'tasks' | 'busy'
export interface Client {
  mode: Mode
  settings: () => Promise<Settings>
  configure: (settings: Settings) => Promise<boolean>
  catalog: () => Promise<Catalog>
  testGhproxy: (prefix: string) => Promise<number | null>
  wingetList: () => Promise<WinGetCatalog>
  wingetSearch: (query: string) => Promise<WinGetSearch>
  wingetShow: (id: string) => Promise<string>
  tasks: () => Promise<Task[]>
  refresh: () => Promise<void>
  enqueue: (requests: Request[]) => Promise<number[]>
  cancel: (id: number) => Promise<void>
  clearHistory: () => Promise<void>
  open: (target: Target) => Promise<void>
  manifest: (id: string) => Promise<string>
  choosePath: (cli: boolean) => Promise<string | null>
  exportList: () => Promise<boolean>
  subscribe: (notify: (change: Notice) => void) => Promise<() => void>
}
