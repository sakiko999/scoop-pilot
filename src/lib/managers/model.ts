import type {
  Catalog,
  Client,
  Environment,
  PackageAction,
  Request,
  Target,
  Translate,
} from '../types.ts'

export type Status =
  'update' | 'current' | 'held' | 'available' | 'missing' | 'broken' | 'unsupported' | 'multiple'
export type Action = PackageAction
export type Capabilities = Partial<Record<Action, Request>>
export type ManagedPackage = {
  // key is for UI identity only. Always send the original id to the native API.
  key: string
  id: string
  name: string
  icon: string
  manager: PackageManager
  source: string
  status: Status
  latest: string | null
  installed: {
    version: string
    held: boolean
    global?: boolean
    updated?: number
    location?: string
    previous?: string[]
    pin?: string
  } | null
  updatable: boolean
  actions: Capabilities
  // Some providers share an install location across sources (e.g. Scoop buckets).
  destination?: string
  warning?: (t: Translate) => string
  modified?: number
  size?: number
  arch?: string
  description?: string
  homepage?: string | null
  license?: string | null
  depends?: string[]
  notes?: string[]
}
export type Source = {
  manager: PackageManager
  name: string
  source: string | null
  count: number | null
  updated?: number
  path?: string
  remove?: Request
}
export type Inventory = {
  packages: ManagedPackage[]
  checkedAt: number
  version?: string | null
  ignored?: number
  warning?: string | null
}
export type Matches = { packages: ManagedPackage[]; ignored?: number; limited?: boolean }

// The native Request discriminant is the only bridge to executable operations.
// Command strings are for display/copy and are never sent to a shell.
export type Operation = {
  action: Action | 'sync' | ((t: Translate) => string)
  command: string
  notice?: (t: Translate) => string
  destructive?: boolean
  targetId?: string
}
export type Handlers = {
  [K in Request['kind']]?: (request: Request & { kind: K }) => Operation
}
export type PackageManager = {
  id: string
  name: string
  icon?: (id: string) => string
  normalizeId?: (id: string) => string
  guide: Target
  describe: (t: Translate) => string
  detect: (environment: Environment) => string | null
  ready?: (environment: Environment) => boolean
  sources: (catalog: Catalog) => Source[]
  sync?: Request
  operations: Handlers
  // Local inventories can render synchronously. CLI scans run independently.
  local?: (catalog: Catalog) => Inventory
  load?: (client: Client) => Promise<Inventory>
  search?: (client: Client, term: string) => Promise<Matches>
  details?: {
    label: (t: Translate) => string
    read: (client: Client, id: string) => Promise<string>
  }
}

export function packageKey(manager: PackageManager, id: string) {
  return `${manager.id}:${manager.normalizeId?.(id) ?? id.toLowerCase()}`
}

export function sourceLabel(item: Pick<ManagedPackage, 'manager' | 'source'>) {
  return item.source.toLowerCase() === item.manager.id || !item.source
    ? item.manager.name
    : `${item.manager.name} · ${item.source}`
}

export function primaryAction(item: ManagedPackage) {
  return item.actions.install ?? item.actions.update ?? item.actions.unhold ?? item.actions.hold
}

// An online match adds release metadata. It is never evidence that an
// installed package is eligible for an upgrade, a pin, or an uninstall.
export function mergeMatches(local: ManagedPackage[], results: Matches[]) {
  if (!results.length) return local
  const byKey = new Map(local.map((item) => [item.key, item]))
  for (const match of results.flatMap((result) => result.packages)) {
    const item = byKey.get(match.key)
    if (!item) {
      byKey.set(match.key, match)
      continue
    }
    const merged = { ...item, latest: item.latest ?? match.latest }
    if (match.status === 'multiple') {
      merged.status = match.status
      merged.actions = {}
      merged.warning = match.warning
      merged.updatable = false
    }
    byKey.set(item.key, merged)
  }
  return [...byKey.values()]
}

export function conflictingDestination(items: ManagedPackage[]) {
  const seen = new Set<string>()
  for (const item of items) {
    if (!item.destination) continue
    const key = packageKey(item.manager, item.destination)
    if (seen.has(key)) return item.name
    seen.add(key)
  }
  return null
}
