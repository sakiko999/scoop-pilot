import type { ManagerInventory, ManagerRecord, Translate } from '../types.ts'
import type { Capabilities, ManagedPackage, PackageManager, Status } from './model.ts'
import { packageKey } from './model.ts'

function normalize(p: ManagerRecord, inventory?: ManagerInventory): ManagedPackage {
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
  if (!multiple) {
    if (!installed) actions.install = { manager: 'winget', kind: 'install', id }
    else {
      if (updatable) actions.update = { manager: 'winget', kind: 'update', id }
      actions.uninstall = { manager: 'winget', kind: 'uninstall', id }
      if (inventory?.supportsPins) {
        if (pin) actions.unhold = { manager: 'winget', kind: 'unhold', id }
        else actions.hold = { manager: 'winget', kind: 'hold', id }
      }
    }
  }
  return {
    key: packageKey(winget, id),
    id,
    name: p.name,
    icon: appIcon(id),
    manager: winget,
    source: 'winget',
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
    '将使用 WinGet 社区源并接受下列软件包和来源的协议。请先在软件详情中核对发布者和许可。安装时可能需要管理员授权。',
    'This uses the WinGet community source and accepts the listed packages’ and source agreements. Check the publisher and license in Details. Windows may ask for administrator approval.',
  )
const mdm = 'AhmedNefzaoui.MisterDownloadManager'
const preview = (action: string, id: string) =>
  `winget ${action} --id ${id} --exact --source winget --disable-interactivity`
const download = (action: 'install' | 'upgrade', id: string) =>
  `${preview(action, id)}${action === 'install' ? ' --no-upgrade' : ''} --silent --accept-package-agreements --accept-source-agreements`

export const winget: PackageManager = {
  id: 'winget',
  ecosystem: 'winget',
  features: ['installMdm'],
  name: 'WinGet',
  guide: { kind: 'winget' },
  describe: (t) =>
    t(
      '通过社区源查询已安装软件、更新和在线搜索结果',
      'Query installed apps, updates and online matches using the community source',
    ),
  icon: appIcon,
  detect: (env) => env.winget,
  sources: () => [
    { manager: winget, name: 'winget', source: 'https://cdn.winget.microsoft.com/cache', count: null },
  ],
  sync: { manager: 'winget', kind: 'sync' },
  operations: {
    sync: () => ({
      action: 'sync',
      command: 'winget source update --name winget --disable-interactivity',
    }),
    install: ({ id }) => ({
      action: 'install',
      command: download('install', id),
      notice: agreement,
    }),
    update: ({ id }) => ({
      action: 'update',
      command: download('upgrade', id),
      notice: agreement,
    }),
    uninstall: ({ id }) => ({
      action: 'uninstall',
      command: preview('uninstall', id),
      destructive: true,
      notice: (t) =>
        t(
          'WinGet 将运行此程序的卸载器。请先保存工作，卸载器可能同时移除程序数据。',
          'WinGet will run the uninstaller. Save your work first. Application data may be removed.',
        ),
    }),
    hold: ({ id }) => ({
      action: 'hold',
      command: `${preview('pin add', id)} --blocking`,
      notice: (t) =>
        t(
          '将在 WinGet 中锁定当前版本，阻止单独和批量升级。软件自身的自动更新仍可能生效。',
          'This blocking pin prevents individual and bulk upgrades through WinGet. Apps may still update themselves.',
        ),
    }),
    unhold: ({ id }) => ({
      action: 'unhold',
      command: preview('pin remove', id),
      notice: (t) =>
        t(
          '将移除此软件在 WinGet 中的锁定规则，包括已有的版本范围。解除后不会立即升级。',
          'This removes the WinGet pin, including any version constraint. The app will stay at its current version.',
        ),
    }),
    installMdm: () => ({
      action: (t) => t('安装 MDM', 'Install MDM'),
      targetId: mdm,
      command: download('install', mdm),
      notice: (t) =>
        t(
          '将使用 WinGet 安装并接受其软件包和来源协议。请先阅读相关协议。',
          'This uses WinGet and accepts the package and source agreements. Review them before confirming.',
        ),
    }),
  },
  load: async (client) => {
    const data = await client.inventory('winget')
    return { ...data, packages: data.packages.map((p) => normalize(p, data)) }
  },
  search: async (client, term) => {
    const data = await client.search('winget', term)
    return { ...data, packages: data.packages.map((p) => normalize(p)) }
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
