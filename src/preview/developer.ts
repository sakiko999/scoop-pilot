import type { Client, GlobalInstance, ManagerRecord, Request } from '../lib/types.ts'

const home = 'C:\\Users\\Pilot'
const local = `${home}\\AppData\\Local`
const prefix = `${home}\\AppData\\Roaming\\npm`
const bun = `${home}\\.bun`
const cargo = `${home}\\.cargo`
export const demoTools: Record<string, string> = {
  npm: 'C:\\Program Files\\nodejs\\npm.cmd',
  pnpm: `${local}\\pnpm\\pnpm.exe`,
  bun: `${bun}\\bin\\bun.exe`,
  cargo: `${cargo}\\bin\\cargo.exe`,
}

type Example = [string, string, string]
const javascript: Example[] = [
  ['typescript', '6.0.2', 'TypeScript compiler and language server.'],
  ['prettier', '3.8.1', 'Opinionated code formatter.'],
  ['@biomejs/biome', '2.3.0', 'Formatter and linter for web projects.'],
  ['eslint', '10.1.0', 'Find and fix problems in JavaScript.'],
  ['vite', '8.4.6', 'Frontend build tool.'],
  ['http-server', '14.1.1', 'Static HTTP server.'],
]
const crates: Example[] = [
  ['cargo-edit', '0.13.9', 'Manage Rust crate dependencies.'],
  ['bat', '0.26.1', 'A file viewer with syntax highlighting.'],
  ['ripgrep', '15.1.0', 'Recursive line-oriented search.'],
  ['eza', '0.23.4', 'A modern file listing tool.'],
]
export function developerDemo() {
  const tools = new Map<
    string,
    {
      instance: GlobalInstance
      packages: Example[]
      version: string
      installed: Map<string, string>
      checked: Set<string>
    }
  >()
  function add(
    id: string,
    version: string,
    root: string,
    bin: string,
    installed: Record<string, string>,
  ) {
    const instance = {
      key: `preview-${id}`,
      rootKey: `preview-root-${id}`,
      binKey: `preview-bin-${id}`,
      root,
      bin,
      registry: id === 'cargo' ? 'crates.io' : 'https://registry.npmjs.org/',
    }
    tools.set(id, {
      instance,
      packages: id === 'cargo' ? crates : javascript,
      version,
      installed: new Map(Object.entries(installed)),
      checked: new Set(),
    })
  }
  add('npm', '11.21.3', `${prefix}\\node_modules`, prefix, { typescript: '5.9.3', prettier: '3.8.1' })
  add('pnpm', '12.31.0', `${local}\\pnpm\\global\\v11`, `${local}\\pnpm\\bin`, {
    typescript: '6.0.2',
    '@biomejs/biome': '2.2.4',
  })
  add('bun', '1.4.5', `${bun}\\install\\global\\node_modules`, `${bun}\\bin`, {
    typescript: '5.8.3',
    vite: '8.4.6',
  })
  add('cargo', '1.101.0', cargo, `${cargo}\\bin`, { 'cargo-edit': '0.13.7', bat: '0.26.1' })
  function tool(id: string) {
    const entry = tools.get(id)
    if (!entry) throw Error('Unknown tool')
    return entry
  }
  const result = ([id, version, description]: Example): ManagerRecord => ({
    id,
    name: id,
    version,
    description,
    available: null,
    multiple: false,
    pin: null,
  })
  const api: Pick<Client, 'inventory' | 'search' | 'details'> = {
    inventory: async (manager, checkUpdates) => {
      const { version, instance, installed, packages, checked } = tool(manager)
      return {
        version,
        instance,
        checkedAt: Date.now(),
        ignored: 0,
        warning: null,
        supportsPins: false,
        packages: packages.flatMap((example) => {
          const [id, latest] = example
          const current = installed.get(id)
          if (!current) return []
          if (checkUpdates) checked.add(id)
          const location =
            manager === 'cargo'
              ? instance.bin
              : [
                  instance.root,
                  manager === 'pnpm' ? 'e81e-0001-0\\node_modules' : '',
                  id.replace('/', '\\'),
                ]
                  .filter(Boolean)
                  .join('\\')
          return [
            {
              ...result(example),
              version: current,
              versionChecked: checked.has(id),
              available: checked.has(id) && current !== latest ? latest : null,
              location,
            },
          ]
        }),
      }
    },
    search: async (manager, query) => {
      const { instance, packages } = tool(manager)
      const term = query.toLowerCase()
      return {
        instance,
        packages: packages
          .filter(([name, , description]) =>
            manager === 'bun' ? name === term : `${name} ${description}`.toLowerCase().includes(term),
          )
          .map(result),
        ignored: 0,
      }
    },
    details: async (manager, id) => {
      const item = tool(manager).packages.find(([name]) => name === id)
      if (!item) throw Error('Unknown package')
      return `${item[0]} @ ${item[1]}\n${manager}\n\n${item[2]}`
    },
  }
  return {
    api,
    apply(req: Request) {
      const { instance, installed } = tool(req.manager)
      if (!('id' in req) || !req.targetVersion || req.instance !== instance.key)
        throw Error('Invalid global tool target')
      tool(req.manager).checked.delete(req.id)
      if (req.kind === 'uninstall') installed.delete(req.id)
      else installed.set(req.id, req.targetVersion)
    },
  }
}
