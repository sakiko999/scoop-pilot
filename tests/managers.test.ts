import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  groupRows,
  matchesSource,
  noFilters,
  packageRows,
  queryRows,
  searchText,
  sortRows,
} from '../src/lib/catalog.ts'
import { managerSummary, managers, operation, registry, requestKey } from '../src/lib/managers/index.ts'
import {
  conflictingDestination,
  type ManagedPackage,
  mergeMatches,
  type PackageManager,
  packageKey,
} from '../src/lib/managers/model.ts'
import { scoop, scoopInventory } from '../src/lib/managers/scoop.ts'
import { winget } from '../src/lib/managers/winget.ts'
import { demoCatalog } from '../src/preview/catalog.ts'
import { previewClient } from '../src/preview/client.ts'

const catalog = demoCatalog()
const local = scoopInventory(catalog).packages
const client = previewClient({ demo: true, version: '0.2.0', mica: false })

test('an additional read-only manager participates in shared discovery, filtering and grouping without new UI', () => {
  const extra: PackageManager = {
    id: 'example',
    ecosystem: 'example',
    name: 'Example',
    guide: { kind: 'guide' },
    describe: () => '',
    detect: () => '/example',
    sources: () => [{ manager: extra, name: 'main', count: 1, source: null }],
    operations: {},
    local: () => ({ packages: [example], checkedAt: 1 }),
  }
  const git = local.find((p) => p.id === 'main/git')
  assert.ok(git)
  const example: ManagedPackage = {
    key: packageKey(extra, 'main/git'),
    id: 'main/git',
    name: 'git',
    source: 'main',
    manager: extra,
    icon: 'git',
    latest: '3',
    installed: { version: '2', held: false },
    status: 'current',
    updatable: false,
    actions: {},
  }
  const all = registry([...managers, extra])
  assert.equal(all.managers.length, managers.length + 1)
  const packages = all.managers.flatMap((m) => m.local?.(catalog).packages ?? [])
  const rows = queryRows(packageRows(packages), 'packages', 'main/git', noFilters, new Set())
  const pair = sortRows(
    rows.filter((r) => r.item.id === 'main/git'),
    'name',
    false,
  )
  assert.equal(pair.length, 2)
  assert.deepEqual(
    groupRows(pair, 'manager').map((g) => g.key),
    ['Example', 'Scoop'],
  )
  assert.deepEqual(
    groupRows(pair, 'bucket').map((g) => g.key),
    ['Example · main', 'Scoop · main'],
  )
  const filter = (query: string) =>
    queryRows(pair, 'packages', query, noFilters, new Set([example.key])).map((r) => r.item.key)
  assert.deepEqual(filter('manager:example source:main'), [example.key])
  assert.deepEqual(filter('is:starred'), [example.key])
  assert.deepEqual(filter('is:update'), [git.key])
  assert.deepEqual(filter('is:installed arch:x64'), [git.key])
  assert.equal(
    queryRows(pair, 'packages', '', { ...noFilters, bucket: 'example:main' }, new Set()).length,
    1,
  )
  assert.deepEqual(mergeMatches([git], [{ packages: [example] }]), [git, example])
  assert.equal(conflictingDestination([git, { ...example, destination: 'git' }]), null)
  assert.equal(conflictingDestination([git, { ...git, id: 'extras/git' }]), 'git')
  assert.throws(() => registry([extra, extra]), /duplicate/i)
  const shared = registry([
    scoop,
    { ...extra, operations: { install: () => ({ action: 'install', command: 'example install git' }) } },
  ])
  assert.equal(
    shared.operation({ manager: 'example', kind: 'install', id: 'main/git' }).command,
    'example install git',
  )
  assert.throws(
    () => shared.owner({ manager: 'example', kind: 'hold', id: 'main/git' }),
    /Unknown package operation/,
  )
})

test('Scoop and WinGet normalize identities and route the complete mixed selection', async () => {
  assert.ok(winget.load)
  const online = await winget.load(client)
  const items = [...local, ...online.packages]
  const installed = items.filter((p) => p.installed)
  assert.equal(installed.length, 50)
  const updates = items.flatMap((p) => p.actions.update ?? [])
  assert.equal(managerSummary(updates), 'Scoop × 4  ·  WinGet × 3')
  assert.equal(updates.filter((req) => operation(req).notice).length, 3)
  for (const item of items) {
    for (const [name, req] of Object.entries(item.actions)) {
      assert.equal(requestKey(req), item.key)
      assert.equal(operation(req).action, name)
      assert.ok(operation(req).command.startsWith(`${item.manager.id} `))
    }
  }
  const git = installed.filter((p) => p.name.toLowerCase() === 'git')
  assert.equal(git.length, 2)
  assert.deepEqual(
    git.map((p) => p.actions.uninstall?.kind),
    ['uninstall', 'uninstall'],
  )
  assert.equal(git[1].size, undefined)
  assert.equal(git[1].arch, undefined)
  assert.ok(git[0].size && git[0].arch)
  assert.equal(
    requestKey({ manager: 'winget', kind: 'installMdm' }),
    requestKey({ manager: 'winget', kind: 'install', id: 'AhmedNefzaoui.MisterDownloadManager' }),
  )
})

test('local query syntax is never sent to online managers', () => {
  assert.equal(
    searchText('  manager:winget GitHub cli is:installed   source:winget arch:x64 '),
    'GitHub cli',
  )
  assert.equal(searchText('BUCKET:main is:update'), '')
  assert.equal(matchesSource('winget', 'winget', 'manager:scoop github', noFilters), false)
  assert.equal(matchesSource('winget', 'winget', 'SOurCE:main', noFilters), false)
  assert.equal(matchesSource('winget', 'winget', 'git', { ...noFilters, manager: 'scoop' }), false)
  assert.equal(matchesSource('winget', 'winget', 'git', { ...noFilters, bucket: 'scoop:winget' }), false)
})
