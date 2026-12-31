import type { ManagerInventory, ManagerRecord, PackageSource, Translate } from '../types.ts'
import type { Capabilities, ManagedPackage, PackageManager, Status } from './model.ts'
import { packageKey } from './model.ts'

const defaultSource = { name: 'winget', url: 'https://cdn.winget.microsoft.com/cache' }

function normalize(
  p: ManagerRecord,
  inventory?: ManagerInventory,
  source?: PackageSource,
): ManagedPackage {
  const { id, multiple, pin } = p
  const installed = inventory ? { version: p.version, held: !!pin, pin: pin ?? undefined } : null
  const updatable = !!installed && !!p.available && !multiple && !pin
  const status: Status = multiple
    ? 'multiple'
    : !installed
      ? 'available'
      : pin
        ? 'held'
        : updatable
          ? 'update'
          : 'current'
  const actions: Capabilities = {}
  const target = source ? { manager: winget.id, source, id } : { manager: winget.id, id }
  if (!multiple) {
    if (!installed) actions.install = { ...target, kind: 'install' }
    else {
      if (updatable) actions.update = { ...target, kind: 'update' }
      actions.uninstall = { ...target, kind: 'uninstall' }
      if (inventory?.supportsPins) {
        if (pin) actions.unhold = { ...target, kind: 'unhold' }
        else actions.hold = { ...target, kind: 'hold' }
      }
    }
  }
  return {
    key: packageKey(winget, id),
    id,
    name: p.name,
    icon: appIcon(id),
    manager: winget,
    source: source?.name ?? defaultSource.name,
    status,
    latest: installed ? p.available : p.version,
    installed,
    installations: p.installations,
    updatable,
    actions,
    warning: multiple
      ? (t) =>
          t(
            '该 ID 对应多条记录，已停用写入操作。',
            'Multiple matches for this ID. Actions are disabled.',
          )
      : undefined,
  }
}

const agreement = (t: Translate) =>
  t(
    '将使用所选 WinGet 源并接受下列软件包和来源的协议。请先在软件详情中核对发布者和许可。安装时可能需要管理员授权。',
    'This uses the selected WinGet source and accepts the listed packages’ and source agreements. Check the publisher and license in Details. Windows may ask for administrator approval.',
  )
const mdm = 'AhmedNefzaoui.MisterDownloadManager'
const preview = (action: string, id: string, source = defaultSource) =>
  `winget ${action} --id ${id} --exact --source ${source.name} --disable-interactivity`
const download = (action: 'install' | 'upgrade', id: string, source?: PackageSource) =>
  `${preview(action, id, source)}${action === 'install' ? ' --no-upgrade' : ''} --silent --accept-package-agreements --accept-source-agreements`

export const winget: PackageManager = {
  id: 'winget',
  ecosystem: 'winget',
  features: ['installMdm', 'prefetch'],
  name: 'WinGet',
  describe: (t) =>
    t(
      '通过所选索引查询已安装软件、更新和在线搜索结果',
      'Query installed apps, updates and online matches using the selected index',
    ),
  icon: appIcon,
  defaultSource,
  sources: (_, __, source = defaultSource) => [
    { manager: winget, name: source.name, source: source.url, count: null },
  ],
  sync: { manager: 'winget', kind: 'sync' },
  operations: {
    sync: ({ source = defaultSource }) => ({
      action: 'sync',
      command: `winget source update --name ${source.name} --disable-interactivity`,
    }),
    install: ({ id, source }) => ({
      action: 'install',
      command: download('install', id, source),
      notice: agreement,
    }),
    update: ({ id, source }) => ({
      action: 'update',
      command: download('upgrade', id, source),
      notice: agreement,
    }),
    uninstall: ({ id, source }) => ({
      action: 'uninstall',
      command: preview('uninstall', id, source),
      destructive: true,
      notice: (t) =>
        t(
          'WinGet 将运行此程序的卸载器。请先保存工作，卸载器可能同时移除程序数据。',
          'WinGet will run the uninstaller. Save your work first. Application data may be removed.',
        ),
    }),
    hold: ({ id, source }) => ({
      action: 'hold',
      command: `${preview('pin add', id, source)} --blocking`,
      notice: (t) =>
        t(
          '将在 WinGet 中锁定当前版本，阻止单独和批量升级。软件自身的自动更新仍可能生效。',
          'This blocking pin prevents individual and bulk upgrades through WinGet. Apps may still update themselves.',
        ),
    }),
    unhold: ({ id, source }) => ({
      action: 'unhold',
      command: preview('pin remove', id, source),
      notice: (t) =>
        t(
          '将移除此软件在 WinGet 中的锁定规则，包括已有的版本范围。解除后不会立即升级。',
          'This removes the WinGet pin, including any version constraint. The app will stay at its current version.',
        ),
    }),
    installMdm: ({ source }) => ({
      action: (t) => t('安装 MDM', 'Install MDM'),
      targetId: mdm,
      command: download('install', mdm, source),
      notice: (t) =>
        t(
          '将使用 WinGet 安装并接受其软件包和来源协议。请先阅读相关协议。',
          'This uses WinGet and accepts the package and source agreements. Review them before confirming.',
        ),
    }),
  },
  load: async (client, _, source) => {
    const data = await client.inventory('winget')
    return { ...data, packages: data.packages.map((p) => normalize(p, data, source)) }
  },
  search: async (client, term, _, source) => {
    const data = await client.search('winget', term)
    return { ...data, packages: data.packages.map((p) => normalize(p, undefined, source)) }
  },
  details: {
    label: (t) => t('查看详情与许可', 'Details & license'),
    read: (client, id) => client.details('winget', id),
  },
}

export function appIcon(id: string) {
  if (id === 'GitHub.cli') return 'github'
  if (id === 'BurntSushi.ripgrep.MSVC') return 'ripgrep'
  if (id === 'OpenJS.NodeJS.LTS') return 'nodejs-lts'
  const token = id.split('.').pop()?.toLowerCase() ?? ''
  const icons: Record<string, string> = {
    '7zip': '7zip',
    vscode: 'vscode',
    visualstudiocode: 'vscode',
    chrome: 'chrome',
    powertoys: 'microsoft-windows-icon',
    windowsterminal: 'windows-terminal',
    dockerdesktop: 'docker',
    githubdesktop: 'github',
    edge: 'microsoft-edge',
    nodejs: 'nodejs',
    git: 'git',
    python: 'python',
    ubuntults: 'ubuntu',
  }
  if (id.startsWith('Python.Python.')) return 'python'
  return Object.hasOwn(icons, token) ? icons[token] : token
}
