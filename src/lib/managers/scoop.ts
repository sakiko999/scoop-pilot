import type { Catalog, Package, PackageAction, Request } from '../types.ts'
import type { Capabilities, ManagedPackage, PackageManager, Status } from './model.ts'
import { packageKey } from './model.ts'

function statusOf(item: Package): Status {
  if (!item.installed) return item.supported ? 'available' : 'unsupported'
  if (item.installed.broken) return 'broken'
  if (!item.latest) return 'missing'
  if (item.installed.held) return 'held'
  if (!item.supported) return 'unsupported'
  return item.updatable ? 'update' : 'current'
}

export function scoopInventory(catalog: Catalog) {
  const { environment: env, packages } = catalog
  const sizes = new Map<string, number>()
  for (const file of catalog.cache) {
    const name = file.app.toLowerCase()
    sizes.set(name, (sizes.get(name) ?? 0) + file.size)
  }
  const users = new Set<string>()
  const globals = new Set<string>()
  for (const p of packages) {
    if (p.installed) (p.installed.global ? globals : users).add(p.name.toLowerCase())
  }
  const entries = packages.map((p): ManagedPackage => {
    const { id, installed, name } = p
    const destination = name.toLowerCase()
    const conflict = !installed && users.has(destination)
    const admin = installed?.global && !env.admin
    const status = statusOf(p)
    const actions: Capabilities = {}
    if (env.scoop && env.powershell && destination !== 'scoop') {
      if (p.latest && p.supported) actions.download = { manager: 'scoop', kind: 'download', id }
      if (status === 'available' && !conflict)
        actions.install = { manager: 'scoop', kind: 'install', id }
      if (installed && !admin) {
        if (status === 'update') actions.update = { manager: 'scoop', kind: 'update', id }
        if (installed.held) actions.unhold = { manager: 'scoop', kind: 'unhold', id }
        else actions.hold = { manager: 'scoop', kind: 'hold', id }
        if (installed.global || !globals.has(destination))
          actions.reset = { manager: 'scoop', kind: 'reset', id, version: null }
        if (installed.previous.length) actions.cleanup = { manager: 'scoop', kind: 'cleanup', id }
        actions.uninstall = { manager: 'scoop', kind: 'uninstall', id }
      }
    }
    const warning: ManagedPackage['warning'] = !env.powershell
      ? (t) => t('请先安装 PowerShell。', 'Install PowerShell to manage these packages.')
      : admin
        ? (t) => t('管理全局软件包需要管理员权限。', 'Administrator privileges required.')
        : conflict
          ? (t) => t('已从其他软件源安装同名软件。', 'Already installed from another bucket.')
          : status === 'broken'
            ? (t) => t('安装元数据不完整。', 'Incomplete installation metadata.')
            : status === 'missing'
              ? (t) => t('本地软件源不包含此清单。', 'Missing from local buckets.')
              : !p.supported
                ? (t) => t('当前架构不受支持。', 'Architecture not supported.')
                : undefined

    return {
      key: packageKey(scoop, id),
      id,
      name,
      icon: name,
      manager: scoop,
      source: p.bucket,
      status,
      latest: p.latest,
      installed,
      updatable: p.updatable,
      actions,
      warning,
      destination,
      arch: p.arch,
      size: sizes.get(destination) ?? 0,
      modified: p.modified,
      description: p.description,
      homepage: p.homepage,
      license: p.license,
      depends: p.depends,
      notes: p.notes,
    }
  })
  return { packages: entries, version: env.scoopVersion, checkedAt: catalog.scannedAt }
}

function preview(req: Request & { kind: PackageAction }) {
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

export const scoop: PackageManager = {
  id: 'scoop',
  ecosystem: 'scoop',
  features: ['buckets', 'scoopfile', 'cache'],
  name: 'Scoop',
  guide: { kind: 'guide' },
  describe: (t) => t('本地清单、软件源和下载缓存', 'Local manifests, buckets and download cache'),
  detect: (env) => env.scoop,
  ready: (env) => !!env.powershell,
  local: scoopInventory,
  sources: (catalog) =>
    catalog.buckets.map((bucket) => ({
      ...bucket,
      manager: scoop,
      remove: { manager: 'scoop', kind: 'removeBucket', name: bucket.name },
    })),
  sync: { manager: 'scoop', kind: 'sync' },
  operations: {
    install: (req) => ({ action: 'install', command: preview(req) }),
    update: (req) => ({ action: 'update', command: preview(req) }),
    hold: (req) => ({ action: 'hold', command: preview(req) }),
    unhold: (req) => ({ action: 'unhold', command: preview(req) }),
    download: (req) => ({ action: 'download', command: preview(req) }),
    uninstall: (req) => ({
      action: 'uninstall',
      command: preview(req),
      destructive: true,
      notice: (t) =>
        t(
          '将移除程序和快捷方式，保留 Scoop 管理的持久化数据。',
          'Remove the app and shortcuts. Scoop persist data will be kept.',
        ),
    }),
    cleanup: (req) => ({
      action: 'cleanup',
      command: preview(req),
      destructive: true,
      notice: (t) =>
        t(
          '删除非当前版本的文件。清理后无法再切换到这些版本。',
          'Remove all other installed versions. They will no longer be available for rollback.',
        ),
    }),
    reset: (req) => ({
      action: req.version ? (t) => t('切换版本', 'Switch version') : 'reset',
      command: preview(req),
      notice: req.version
        ? (t) =>
            t(
              'Scoop 将切换当前版本并重新创建命令链接。',
              'Scoop will switch the current version and rebuild shims.',
            )
        : undefined,
    }),
    sync: () => ({ action: 'sync', command: 'scoop update' }),
    clearCache: () => ({
      action: (t) => t('删除缓存', 'Delete cache'),
      command: '',
      destructive: true,
      notice: (t) =>
        t(
          '仅删除下列缓存文件，不影响已安装的软件。此操作无法撤销。',
          'Only the listed downloads will be removed. Installed apps are unaffected. This cannot be undone.',
        ),
    }),
    addBucket: ({ name, url }) => ({
      action: (t) => t('添加软件源', 'Add bucket'),
      command: ['scoop bucket add', name, url].filter(Boolean).join(' '),
      notice: (t) =>
        t(
          '此软件源中的安装脚本可以在本机执行。请确认仓库来自可信来源。',
          'Manifests can execute installation scripts. Add only repositories you trust.',
        ),
    }),
    removeBucket: ({ name }) => ({
      action: (t) => t('移除软件源', 'Remove bucket'),
      command: `scoop bucket rm ${name}`,
      destructive: true,
      notice: (t) =>
        t(
          '已安装的软件会保留。重新添加此源之前，相关软件可能无法获得更新。',
          'Installed apps remain. Updates may be unavailable until this bucket is added again.',
        ),
    }),
  },
  details: {
    label: (t) => t('查看清单', 'View manifest'),
    read: (client, id) => client.details('scoop', id),
  },
}
