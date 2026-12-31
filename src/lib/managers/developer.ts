import type { GlobalInstance, ManagerRecord, Request, Translate } from '../types.ts'
import type { Capabilities, ManagedPackage, PackageManager } from './model.ts'
import { packageKey } from './model.ts'

type Definition = {
  id: string
  name: string
  ecosystem: string
  description: (t: Translate) => string
  command: (id: string, version?: string) => string
}

function entry(
  manager: PackageManager,
  instance: GlobalInstance,
  record: ManagerRecord,
  installed: boolean,
): ManagedPackage {
  const { id, version, multiple, local } = record
  const base = { manager: manager.id, instance: instance.key, id }
  const actions: Capabilities = {}
  if (!multiple) {
    if (installed) {
      actions.uninstall = { ...base, kind: 'uninstall', targetVersion: version }
      if (record.available && !local)
        actions.update = { ...base, kind: 'update', targetVersion: record.available }
    } else {
      actions.install = { ...base, kind: 'install', targetVersion: version }
    }
  }
  return {
    manager,
    instance,
    key: packageKey(manager, id, instance.key),
    id,
    name: record.name,
    icon: id.split('/').at(-1) ?? id,
    source: manager.id,
    description: record.description,
    installed: installed
      ? { version, held: false, global: true, location: record.location ?? undefined }
      : null,
    latest: installed ? record.available : version,
    updatable: !!actions.update,
    actions,
    destination: id,
    status: multiple ? 'multiple' : !installed ? 'available' : actions.update ? 'update' : 'current',
    installations: record.installations,
    local,
    warning: multiple
      ? (t) =>
          t('检测到多个安装位置，已停用写入操作。', 'Several installations found. Changes are disabled.')
      : local
        ? (t) =>
            t(
              '来源与当前仓库不一致，已跳过更新检查。',
              'This installation is not from the active registry. Updates are skipped.',
            )
        : undefined,
  }
}

function globalTools({ id, name, ecosystem, description, command }: Definition): PackageManager {
  const change = (req: Request & { kind: 'install' | 'update' }) => ({
    action: req.kind,
    command: command(req.id, req.targetVersion),
    notice: (t: Translate) =>
      ecosystem === 'crates'
        ? t(
            '将编译并安装命令行工具，构建脚本可以执行代码。只有提供可执行程序的 crate 才能安装。',
            'This builds a CLI and can run build scripts. Only crates with executable targets can be installed.',
          )
        : t(
            '将安装到所选管理器的全局目录，安装脚本可能执行代码。请核对包名和版本。',
            'Installs globally using the selected manager. Install scripts may run code. Check the name and version.',
          ),
  })
  const manager: PackageManager = {
    id,
    name,
    ecosystem,
    globalTools: true,
    features: ['checkUpdates'],
    guide: { kind: 'managerGuide', manager: id },
    describe: description,
    sources: (_, inventory) => [
      {
        manager,
        name: id,
        source: inventory?.instance?.registry ?? null,
        count: null,
      },
    ],
    operations: {
      install: change,
      update: change,
      uninstall: (req) => ({
        action: 'uninstall',
        command: command(req.id),
        destructive: true,
        notice: (t) =>
          t(
            `将从 ${name} 的全局目录移除该软件包和它提供的命令。`,
            `Remove the package and its commands from the ${name} global installation.`,
          ),
      }),
    },
    load: async (client, checkUpdates = false) => {
      const data = await client.inventory(id, checkUpdates)
      const instance = data.instance
      if (!instance) throw Error(`${name} did not report a global installation`)
      return {
        ...data,
        instance,
        updatesChecked: data.packages.every((p) => p.local || p.multiple || p.versionChecked),
        packages: data.packages.map((p) => entry(manager, instance, p, true)),
      }
    },
    search: async (client, term, instance) => {
      if (!instance) throw Error(`${name} global installation unavailable`)
      const data = await client.search(id, term, instance.key)
      if (data.instance?.key !== instance.key) throw Error(`${name} installation changed`)
      return { ...data, packages: data.packages.map((p) => entry(manager, instance, p, false)) }
    },
    details: {
      label: (t) => t('查看仓库信息', 'Registry details'),
      read: (client, pkg, instance) => client.details(id, pkg, instance?.key),
    },
  }
  return manager
}

function javascript(
  id: string,
  name: string,
  verbs: [string, string],
  description: Definition['description'],
) {
  return globalTools({
    id,
    name,
    ecosystem: 'npm',
    description,
    command: (pkg, version) =>
      `${id} ${version ? verbs[0] : verbs[1]} --global ${pkg}${version ? `@${version}` : ''}`,
  })
}

export const globals = [
  javascript('npm', 'npm', ['install', 'uninstall'], (t) =>
    t('管理当前 Node.js 环境中的全局包', 'Global tools in the active Node.js environment'),
  ),
  javascript('pnpm', 'pnpm', ['add', 'remove'], (t) =>
    t('使用 pnpm 报告的全局目录和工具路径', 'Global tools in pnpm’s own installation directories'),
  ),
  javascript('bun', 'Bun', ['add', 'remove'], (t) =>
    t('管理 Bun 全局包，按完整包名在线查找', 'Global tools in Bun. Search by exact package name.'),
  ),
  globalTools({
    id: 'cargo',
    name: 'Cargo',
    ecosystem: 'crates',
    description: (t) =>
      t('管理 cargo install 安装的命令行工具', 'Executable crates installed with cargo install'),
    command: (pkg, version) =>
      version ? `cargo install ${pkg} --version ${version}` : `cargo uninstall ${pkg}`,
  }),
]
