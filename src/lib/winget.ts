import { collator } from './catalog.ts'
import type { WinGetAction, WinGetItem } from './types.ts'

export type WinGetView = 'installed' | 'upgrades' | 'search'
export type WinGetRow = {
  id: string
  name: string
  current: string | null
  latest: string | null
  multiple: boolean
  pin: string | null
  update: boolean
}
export type WinGetSort = 'name' | 'current' | 'latest' | 'id' | 'state'

export function wingetRows(
  installed: WinGetItem[],
  results: WinGetItem[],
  view: WinGetView,
  filter: string,
  order: WinGetSort,
  reverse: boolean,
) {
  const apps = new Map(installed.map((item) => [item.id.toLowerCase(), item]))
  const search = view === 'search'
  const terms = filter.toLowerCase().trim().split(/\s+/)
  const rows: WinGetRow[] = []
  for (const entry of search ? results : installed) {
    const local = apps.get(entry.id.toLowerCase())
    if (view === 'upgrades' && (!local?.available || local.pin || local.multiple)) continue
    const multiple = !!(entry.multiple || local?.multiple)
    const row: WinGetRow = {
      id: local?.id ?? entry.id,
      name: entry.name,
      current: local?.version ?? null,
      latest: local?.available ?? (search ? entry.version : null),
      multiple,
      pin: local?.pin ?? null,
      update: !multiple && !local?.pin && !!local?.available,
    }
    const haystack = [row.id, row.name, row.current, row.latest].join(' ').toLowerCase()
    if (terms.every((word) => haystack.includes(word))) rows.push(row)
  }
  const score = (r: WinGetRow) => (r.update ? 0 : r.multiple ? 4 : r.pin ? 3 : r.current ? 2 : 1)
  return rows.sort((a, b) => {
    const d = order === 'state' ? score(a) - score(b) : collator.compare(a[order] ?? '', b[order] ?? '')
    return (reverse ? -1 : 1) * (d || collator.compare(a.name, b.name) || collator.compare(a.id, b.id))
  })
}
export const rowAction = (item: WinGetRow): WinGetAction | null =>
  item.multiple ? null : item.update ? 'wingetUpgrade' : !item.current ? 'wingetInstall' : null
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
