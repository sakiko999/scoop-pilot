import type { CacheFile, Catalog, Package, Page, Phase, Request, Task, Translate } from './types.ts'

export type Status = 'update' | 'current' | 'held' | 'available' | 'missing' | 'broken' | 'unsupported'
export type Sort = 'name' | 'installed' | 'latest' | 'bucket' | 'status' | 'size' | 'updated'
export type Group = 'status' | 'bucket' | 'none'
export type Filters = {
  bucket: string
  arch: string
  pinned: boolean
  state: Status | ''
  scope: '' | 'user' | 'global'
}
export const noFilters: Filters = { bucket: '', arch: '', pinned: false, state: '', scope: '' }
export type Row = { item: Package; status: Status; size: number; updated: number; search: string }
export const order: Status[] = [
  'update',
  'current',
  'held',
  'broken',
  'missing',
  'available',
  'unsupported',
]
export const collator = new Intl.Collator('en', { numeric: true, sensitivity: 'base' })

export function statusOf(item: Package): Status {
  if (!item.installed) return item.supported ? 'available' : 'unsupported'
  if (item.installed.broken) return 'broken'
  if (!item.latest) return 'missing'
  if (item.installed.held) return 'held'
  if (item.updatable) return 'update'
  return 'current'
}
export function statusName(status: Status, t: Translate) {
  return {
    update: t('可更新', 'Update available'),
    current: t('已安装', 'Installed'),
    held: t('已锁定', 'Held'),
    available: t('未安装', 'Available'),
    missing: t('来源缺失', 'Missing source'),
    broken: t('安装异常', 'Incomplete'),
    unsupported: t('不兼容', 'Unsupported'),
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
export function requestName(kind: Request['kind'], t: Translate) {
  return {
    install: t('安装', 'Install'),
    update: t('更新', 'Update'),
    download: t('仅下载', 'Download only'),
    uninstall: t('卸载', 'Uninstall'),
    hold: t('锁定版本', 'Hold'),
    unhold: t('解除锁定', 'Unhold'),
    reset: t('重建链接', 'Reset links'),
    cleanup: t('清理旧版本', 'Clean old versions'),
    sync: t('同步软件源', 'Sync buckets'),
    addBucket: t('添加软件源', 'Add bucket'),
    removeBucket: t('移除软件源', 'Remove bucket'),
    clearCache: t('删除缓存', 'Delete cache'),
    wingetInstall: t('WinGet 安装', 'WinGet install'),
    wingetUpgrade: t('WinGet 升级', 'WinGet upgrade'),
    wingetUninstall: t('WinGet 卸载', 'WinGet uninstall'),
    wingetPin: t('WinGet 锁定版本', 'WinGet pin'),
    wingetUnpin: t('WinGet 解除锁定', 'WinGet unpin'),
    wingetSync: t('更新 WinGet 源', 'Update WinGet source'),
    installMdm: t('安装 MDM', 'Install MDM'),
  }[kind]
}
export function targetName(req: Request, t: Translate) {
  if (req.kind === 'wingetSync') return 'WinGet'
  if ('id' in req)
    return (
      req.id.replace(/@global$/, t(' (全局)', ' (global)')) +
      (req.kind === 'reset' && req.version ? ` @ ${req.version}` : '')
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
  return 'Scoop'
}
export function command(req: Request): string {
  if (req.kind === 'addBucket') return ['scoop bucket add', req.name, req.url].filter(Boolean).join(' ')
  if (req.kind === 'removeBucket') return `scoop bucket rm ${req.name}`
  if (req.kind === 'sync') return 'scoop update'
  if (req.kind === 'wingetSync') return 'winget source update --name winget --disable-interactivity'
  if (req.kind === 'wingetPin' || req.kind === 'wingetUnpin') {
    const pin = req.kind === 'wingetPin'
    return `winget pin ${pin ? 'add' : 'remove'} --id ${req.id} --exact --source winget --disable-interactivity${pin ? ' --blocking' : ''}`
  }
  if (req.kind === 'installMdm')
    return command({ kind: 'wingetInstall', id: 'AhmedNefzaoui.MisterDownloadManager' })
  if (req.kind === 'wingetInstall' || req.kind === 'wingetUpgrade' || req.kind === 'wingetUninstall') {
    const action = req.kind.slice(6).toLowerCase()
    return [
      'winget',
      action,
      '--id',
      req.id,
      '--exact --source winget --disable-interactivity',
      action === 'install' ? '--no-upgrade' : '',
      action === 'uninstall' ? '' : '--silent --accept-package-agreements --accept-source-agreements',
    ]
      .filter(Boolean)
      .join(' ')
  }
  if (req.kind === 'clearCache') return ''
  const global = req.id.endsWith('@global')
  const id = req.id.replace(/@global$/, '')
  const name = req.kind === 'install' || req.kind === 'download' ? id : id.split('/').pop()
  return [
    'scoop',
    req.kind,
    name + (req.kind === 'reset' && req.version ? `@${req.version}` : ''),
    global && req.kind !== 'reset' && req.kind !== 'download' ? '--global' : '',
  ]
    .filter(Boolean)
    .join(' ')
}
export function active(task: Task) {
  return ['queued', 'running', 'downloading', 'cancelling'].includes(task.phase)
}
export function eligible(item: Package, catalog: Catalog) {
  return statusOf(item) === 'update' && (!item.installed?.global || catalog.environment.admin)
}
export function conflictingInstall(items: Package[], catalog: Catalog) {
  const destinations = new Set(
    catalog.packages.filter((p) => p.installed && !p.installed.global).map((p) => p.name.toLowerCase()),
  )
  for (const item of items) {
    const name = item.name.toLowerCase()
    if (destinations.has(name)) return item.name
    destinations.add(name)
  }
  return null
}
export function isPackages(page: Page) {
  return page === 'packages' || page === 'updates' || page === 'discover'
}
export function packageRows(catalog: Catalog): Row[] {
  const sizes = new Map<string, number>()
  for (const file of catalog.cache) {
    const name = file.app.toLowerCase()
    sizes.set(name, (sizes.get(name) ?? 0) + file.size)
  }
  return catalog.packages.map((item) => ({
    item,
    status: statusOf(item),
    updated: item.installed?.updated ?? item.modified,
    size: sizes.get(item.name.toLowerCase()) ?? 0,
    search: [
      item.id,
      item.name,
      item.bucket,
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

export function queryRows(rows: Row[], page: Page, query: string, filters: Filters, stars: Set<string>) {
  const tokens = query.toLowerCase().trim().split(/\s+/).filter(Boolean)
  return rows.filter((row) => {
    const { item, status } = row
    if (page === 'packages' && !item.installed) return false
    if (page === 'updates' && !item.updatable) return false
    if (page === 'discover' && !item.latest) return false
    if (
      (filters.arch && item.arch !== filters.arch) ||
      (filters.bucket && item.bucket !== filters.bucket)
    )
      return false
    if ((filters.state && status !== filters.state) || (filters.pinned && !stars.has(item.id)))
      return false
    if (filters.scope && (!item.installed || item.installed.global !== (filters.scope === 'global')))
      return false
    return tokens.every((token) => {
      if (token.startsWith('bucket:')) return item.bucket.toLowerCase() === token.slice(7)
      if (token.startsWith('arch:'))
        return item.arch === token.slice(5) || archLabel(item.arch).toLowerCase() === token.slice(5)
      if (token.startsWith('is:')) {
        const type = token.slice(3)
        if (type === 'installed') return !!item.installed
        if (type === 'starred') return stars.has(item.id)
        if (type === 'global') return !!item.installed?.global
        return status === type
      }
      return row.search.includes(token)
    })
  })
}
export function sortRows(rows: Row[], sort: Sort, desc: boolean, query = '') {
  const words = query
    .toLowerCase()
    .trim()
    .split(/\s+/)
    .filter((word) => word && !/^(bucket|arch|is):/.test(word))
  // On a default search, prefer an exact package name to a description match.
  // Explicit sorting by versions, cache size, etc. still has priority.
  const rank = (r: Row) => {
    const name = r.item.name.toLowerCase()
    if (words.includes(name) || words.includes(r.item.id)) return 0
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
            : collator.compare(a.item[sort] ?? '', b.item[sort] ?? '')
    return (
      (desc ? -cmp : cmp) ||
      collator.compare(a.item.name, b.item.name) ||
      collator.compare(a.item.id, b.item.id)
    )
  })
}
export type RowGroup = { key: string; entries: Row[] }
export function groupRows(rows: Row[], group: Group): RowGroup[] {
  const map = new Map<string, Row[]>()
  for (const row of rows) {
    const key = group === 'bucket' ? row.item.bucket : group === 'status' ? row.status : ''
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
