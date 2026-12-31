import type {
  Catalog,
  Client,
  Environment,
  GlobalInstance,
  ManagerRecord,
  PackageAction,
  PackageSource,
  Request,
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
  instance?: GlobalInstance
  installations?: ManagerRecord['installations']
  local?: boolean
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
  instance?: GlobalInstance | null
  updatesChecked?: boolean
  version?: string | null
  ignored?: number
  warning?: string | null
}
export type Matches = { packages: ManagedPackage[]; ignored?: number; limited?: boolean }

// The native boundary dispatches each request by manager and operation.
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
export type Feature = 'scoopfile' | 'cache' | 'buckets' | 'installMdm' | 'checkUpdates' | 'prefetch'

export type PackageManager = {
  ecosystem: string
  features?: readonly Feature[]
  globalTools?: boolean
  id: string
  name: string
  icon?: (id: string) => string
  normalizeId?: (id: string) => string
  describe: (t: Translate) => string
  detect?: (environment: Environment) => string | null
  ready?: (environment: Environment) => boolean
  defaultSource?: PackageSource
  sources: (catalog: Catalog, inventory?: Inventory, selection?: PackageSource) => Source[]
  sync?: Request
  operations: Handlers
  // Local inventories can render synchronously. CLI scans run independently.
  local?: (catalog: Catalog) => Inventory
  load?: (client: Client, checkUpdates?: boolean, selection?: PackageSource) => Promise<Inventory>
  search?: (
    client: Client,
    term: string,
    instance?: GlobalInstance,
    selection?: PackageSource,
  ) => Promise<Matches>
  details?: {
    label: (t: Translate) => string
    read: (client: Client, id: string, instance?: GlobalInstance) => Promise<string>
  }
}

// The registry name connects related offers. An installed package, selection,
// task or favorite belongs to a specific manager and its global installation.
export function packageKey(manager: PackageManager, id: string, instance?: string) {
  return [manager.id, instance, manager.normalizeId?.(id) ?? id.toLowerCase()].filter(Boolean).join(':')
}

export function identity(item: ManagedPackage) {
  return [item.manager.ecosystem, item.manager.normalizeId?.(item.id) ?? item.id.toLowerCase()].join(':')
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
    const merged = {
      ...item,
      latest: item.latest ?? match.latest,
      description: item.description || match.description,
    }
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

// A CLI owns the operation. Its package tree or command directory may
// nevertheless be shared through custom settings or filesystem aliases.
export function sharedDirectories(
  requests: Request[],
  connections: { manager: PackageManager; inventory?: Inventory }[],
) {
  const selected = new Set(requests.map((r) => r.instance).filter(Boolean))
  if (!selected.size) return []
  const directories = new Map<
    string,
    { kind: 'root' | 'bin'; path: string; owners: string[]; selected: boolean }
  >()
  for (const { manager, inventory } of connections) {
    const instance = inventory?.instance
    if (!instance) continue
    for (const kind of ['root', 'bin'] as const) {
      const key = `${kind}:${kind === 'root' ? instance.rootKey : instance.binKey}`
      const group = directories.get(key) ?? { kind, path: instance[kind], owners: [], selected: false }
      group.owners.push(manager.name)
      group.selected ||= selected.has(instance.key)
      directories.set(key, group)
    }
  }
  return [...directories.values()].filter((g) => g.selected && g.owners.length > 1)
}

export function conflictingDestination(items: ManagedPackage[]) {
  const seen = new Set<string>()
  for (const item of items) {
    if (!item.destination) continue
    const key = item.instance
      ? JSON.stringify([item.manager.ecosystem, item.instance.rootKey, item.destination.toLowerCase()])
      : packageKey(item.manager, item.destination)
    if (seen.has(key)) return item.name
    seen.add(key)
  }
  return null
}
