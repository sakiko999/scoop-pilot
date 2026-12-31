import { managers, operation, owner } from './managers/index.ts'
import type { ManagedPackage, Status } from './managers/model.ts'
import { identity, sourceLabel } from './managers/model.ts'
import type { CacheFile, Catalog, Page, Phase, Request, Task, Translate } from './types.ts'

export type { Status } from './managers/model.ts'
export type Sort = 'name' | 'installed' | 'latest' | 'bucket' | 'status' | 'size' | 'updated'
export type Group = 'manager' | 'status' | 'bucket' | 'none'
export type Filters = {
  manager: string
  bucket: string
  arch: string
  pinned: boolean
  state: Status | ''
  scope: '' | 'user' | 'global'
}
export const noFilters: Filters = {
  manager: '',
  bucket: '',
  arch: '',
  pinned: false,
  state: '',
  scope: '',
}
export type Row = { item: ManagedPackage; status: Status; size: number; updated: number; search: string }
export const order: Status[] = [
  'update',
  'current',
  'held',
  'broken',
  'missing',
  'available',
  'unsupported',
  'multiple',
]
export const collator = new Intl.Collator('en', { numeric: true, sensitivity: 'base' })

export function statusName(status: Status, t: Translate) {
  return {
    update: t('可更新', 'Update available'),
    current: t('已安装', 'Installed'),
    held: t('已锁定', 'Held'),
    available: t('未安装', 'Available'),
    missing: t('来源缺失', 'Missing source'),
    broken: t('安装异常', 'Incomplete'),
    unsupported: t('不兼容', 'Unsupported'),
    multiple: t('多条记录', 'Multiple'),
  }[status]
}
export function phaseName(status: Phase, t: Translate) {
  return {
    queued: t('排队中', 'Queued'),
    running: t('执行中', 'Running'),
    downloading: t('下载中', 'Downloading'),
    cancelling: t('取消中', 'Cancelling'),
    cancelled: t('已取消', 'Cancelled'),
    succeeded: t('已完成', 'Completed'),
    failed: t('失败', 'Failed'),
  }[status]
}
export function requestName(req: Request, t: Translate) {
  const { action } = operation(req)
  if (typeof action === 'function') return action(t)
  return {
    install: t('安装', 'Install'),
    update: t('更新', 'Update'),
    download: t('仅下载', 'Download only'),
    uninstall: t('卸载', 'Uninstall'),
    hold: t('锁定版本', 'Hold'),
    unhold: t('解除锁定', 'Unhold'),
    reset: t('重建链接', 'Reset links'),
    cleanup: t('清理旧版本', 'Clean old versions'),
    sync: t('同步软件源', 'Sync sources'),
  }[action]
}
export function targetName(req: Request, t: Translate) {
  if ('id' in req)
    return (
      req.id.replace(/@global$/, t(' (全局)', ' (global)')) +
      (req.targetVersion
        ? ` @ ${req.targetVersion}`
        : req.kind === 'reset' && req.version
          ? ` @ ${req.version}`
          : '')
    )
  if ('name' in req) return req.name
  if (req.kind === 'clearCache')
    return (
      req.files.length +
      t(' 个文件', ' files') +
      ' · ' +
      bytes(req.files.reduce((sum, f) => sum + f.size, 0))
    )
  if (req.kind === 'installMdm') return 'Mister Download Manager'
  return owner(req).name
}
export function command(req: Request) {
  return operation(req).command
}
export function active(task: Task) {
  return ['queued', 'running', 'downloading', 'cancelling'].includes(task.phase)
}
export function isPackages(page: Page) {
  return page === 'packages' || page === 'updates' || page === 'discover'
}
export function packageRows(items: ManagedPackage[]): Row[] {
  return items.map((item) => ({
    item,
    status: item.status,
    updated: item.installed?.updated ?? item.modified ?? 0,
    size: item.size ?? 0,
    search: [
      item.id,
      item.name,
      item.manager.name,
      item.manager.ecosystem,
      item.source,
      item.description,
      item.installed?.version,
      item.latest,
      item.arch,
      item.license,
    ]
      .join(' ')
      .toLowerCase(),
  }))
}

// Discovery groups related offers only. Every action still points to one
// concrete row, and explicit manager/source grouping keeps all copies visible.
export function offers(rows: Row[], selected: string | null, combine: boolean) {
  const related = new Map<string, ManagedPackage[]>()
  const indices = new Map<string, number>()
  const visible: Row[] = []
  for (const row of rows) {
    const item = row.item
    if (!item.instance) {
      visible.push(row)
      continue
    }
    const family = identity(item)
    const entries = related.get(family) ?? []
    entries.push(item)
    related.set(family, entries)
    const index = indices.get(family)
    if (!combine || index === undefined) {
      indices.set(family, visible.length)
      visible.push(row)
    } else if (item.key === selected) visible[index] = row
  }
  // Registry hits can resolve out of order and installed entries arrive
  // before online offers. Keep every target button in its registered slot.
  for (const items of related.values()) {
    if (items.length > 1) items.sort((a, b) => managers.indexOf(a.manager) - managers.indexOf(b.manager))
  }
  return { visible, related }
}

const isFilter = (word: string) => /^(manager|ecosystem|source|bucket|arch|is):/i.test(word)
export function searchText(query: string) {
  return query
    .trim()
    .split(/\s+/)
    .filter((word) => !isFilter(word))
    .join(' ')
}

export function matchesSource(manager: string, source: string, query: string, filters: Filters) {
  if (filters.manager && manager !== filters.manager) return false
  if (filters.bucket && filters.bucket !== `${manager}:${source}`) return false
  return query
    .toLowerCase()
    .split(/\s+/)
    .every((word) => {
      if (word.startsWith('ecosystem:'))
        return managers.find((m) => m.id === manager)?.ecosystem === word.slice(10)
      if (word.startsWith('manager:')) return manager === word.slice(8)
      if (word.startsWith('source:') || word.startsWith('bucket:'))
        return source.toLowerCase() === word.slice(7)
      return true
    })
}
export function queryRows(
  rows: Row[],
  page: Page,
  query: string,
  filters: Filters,
  stars: Set<string>,
  onlineMatches?: Set<string>,
) {
  const tokens = query.toLowerCase().trim().split(/\s+/).filter(Boolean)
  return rows.filter((row) => {
    const { item, status } = row
    if (page === 'packages' && !item.installed) return false
    if (page === 'updates' && !item.updatable) return false
    if (page === 'discover' && !item.latest && item.status === 'missing') return false
    if (
      (filters.arch && item.arch !== filters.arch) ||
      (filters.manager && item.manager.id !== filters.manager) ||
      (filters.bucket && `${item.manager.id}:${item.source}` !== filters.bucket)
    )
      return false
    if ((filters.state && status !== filters.state) || (filters.pinned && !stars.has(item.key)))
      return false
    if (filters.scope && (!item.installed || item.installed.global !== (filters.scope === 'global')))
      return false
    return tokens.every((token) => {
      if (token.startsWith('ecosystem:')) return item.manager.ecosystem === token.slice(10)
      if (token.startsWith('manager:')) return item.manager.id === token.slice(8)
      if (token.startsWith('source:') || token.startsWith('bucket:'))
        return item.source.toLowerCase() === token.slice(7)
      if (token.startsWith('arch:'))
        return (
          item.arch?.toLowerCase() === token.slice(5) ||
          archLabel(item.arch ?? '').toLowerCase() === token.slice(5)
        )
      if (token.startsWith('is:')) {
        const type = token.slice(3)
        if (type === 'installed') return !!item.installed
        if (type === 'starred') return stars.has(item.key)
        if (type === 'global') return !!item.installed?.global
        return status === type
      }
      // A manager can match tags and aliases absent from its visible columns.
      // Explicit source, scope and status constraints above still apply.
      return (page === 'discover' && onlineMatches?.has(item.key)) || row.search.includes(token)
    })
  })
}
export function sortRows(rows: Row[], sort: Sort, desc: boolean, query = '') {
  const words = query
    .toLowerCase()
    .trim()
    .split(/\s+/)
    .filter((word) => word && !isFilter(word))
  // On a default search, prefer an exact package name to a description match.
  // Explicit sorting by versions, cache size, etc. still has priority.
  const rank = (r: Row) => {
    const name = r.item.name.toLowerCase()
    if (words.includes(name) || words.includes(r.item.id.toLowerCase())) return 0
    if (words.some((word) => name.startsWith(word))) return 1
    return words.some((word) => name.includes(word)) ? 2 : 3
  }
  const relevant = sort === 'name' && !desc && words.length > 0
  return [...rows].sort((a, b) => {
    if (relevant) {
      const score = rank(a) - rank(b)
      if (score) return score
    }
    const cmp =
      sort === 'size' || sort === 'updated'
        ? a[sort] - b[sort]
        : sort === 'status'
          ? order.indexOf(a.status) - order.indexOf(b.status)
          : sort === 'installed'
            ? collator.compare(a.item.installed?.version ?? '', b.item.installed?.version ?? '')
            : sort === 'bucket'
              ? collator.compare(sourceLabel(a.item), sourceLabel(b.item))
              : collator.compare(a.item[sort] ?? '', b.item[sort] ?? '')
    return (
      (desc ? -cmp : cmp) ||
      collator.compare(a.item.name, b.item.name) ||
      collator.compare(a.item.key, b.item.key)
    )
  })
}
export type RowGroup = { key: string; entries: Row[] }
export function groupRows(rows: Row[], group: Group): RowGroup[] {
  const map = new Map<string, Row[]>()
  for (const row of rows) {
    const key =
      group === 'manager'
        ? row.item.manager.name
        : group === 'bucket'
          ? sourceLabel(row.item)
          : group === 'status'
            ? row.status
            : ''
    const entries = map.get(key)
    if (entries) entries.push(row)
    else map.set(key, [row])
  }
  return [...map]
    .sort(([a], [b]) =>
      group === 'status'
        ? order.indexOf(a as Status) - order.indexOf(b as Status)
        : collator.compare(a, b),
    )
    .map(([key, entries]) => ({ key, entries }))
}

export function bytes(size: number, precision = 1) {
  if (!size) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB']
  const unit = Math.min(units.length - 1, Math.max(0, Math.floor(Math.log(size) / Math.log(1024))))
  return `${Number((size / 1024 ** unit).toFixed(unit === 0 ? 0 : precision))} ${units[unit]}`
}
export function shortDate(time: number) {
  if (!time) return '—'
  const d = new Date(time)
  return [
    d.getFullYear(),
    String(d.getMonth() + 1).padStart(2, '0'),
    String(d.getDate()).padStart(2, '0'),
  ].join('-')
}
export function clock(time: number) {
  return new Date(time).toTimeString().slice(0, 8)
}
export function archLabel(arch: string) {
  return ({ '64bit': 'x64', '32bit': 'x86', arm64: 'ARM64' } as Record<string, string>)[arch] ?? arch
}
export function outdatedCache(cache: CacheFile[], catalog: Catalog) {
  const versions = new Map<string, Set<string>>()
  for (const item of catalog.packages) {
    const key = item.name.toLowerCase()
    const set = versions.get(key) ?? new Set<string>()
    if (item.latest) set.add(item.latest)
    if (item.installed) set.add(item.installed.version)
    versions.set(key, set)
  }
  return cache.filter((file) => {
    const known = versions.get(file.app.toLowerCase())
    return known && !known.has(file.version)
  })
}

export function daySeries(values: { stamp: number; value: number }[], now: number, days = 30) {
  const samples = Array<number>(days).fill(0)
  const day = (stamp: number) => {
    const date = new Date(stamp)
    return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86400000
  }
  const today = day(now)
  for (const { stamp, value } of values) {
    const index = days - 1 - (today - day(stamp))
    if (index >= 0 && index < days) samples[index] += value
  }
  return samples
}
