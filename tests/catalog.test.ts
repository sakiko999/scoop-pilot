import assert from 'node:assert/strict'
import test from 'node:test'
import {
  bytes,
  command,
  daySeries,
  groupRows,
  noFilters,
  outdatedCache,
  packageRows,
  queryRows,
  sortRows,
} from '../src/lib/catalog.ts'
import { scoopInventory } from '../src/lib/managers/scoop.ts'
import { demoCatalog } from '../src/preview/catalog.ts'

const catalog = demoCatalog()
const rows = packageRows(scoopInventory(catalog).packages)

test('queries intersect tokens and filters and preserve bucket and scope', () => {
  const held = queryRows(rows, 'packages', 'arch:64bit is:held bucket:versions', noFilters, new Set())
  assert.deepEqual(
    held.map((r) => r.item.name),
    ['nodejs18', 'python311'],
  )
  assert.equal(
    queryRows(rows, 'packages', 'is:global', noFilters, new Set())[0].item.installed?.global,
    true,
  )
  const starred = queryRows(
    rows,
    'packages',
    'git',
    { ...noFilters, pinned: true },
    new Set(['scoop:main/git']),
  )
  assert.equal(starred.length, 1)
  assert.equal(starred[0].item.id, 'main/git')
  assert.equal(
    queryRows(rows, 'discover', 'extension GiT', noFilters, new Set())[0].item.name,
    'git-lfs',
  )
})
test('update all excludes held, broken, missing, protected and already current packages', () => {
  const updates = rows.filter((r) => r.item.actions.update)
  assert.equal(updates.length, 4)
  const origin = catalog.packages.find((p) => p.id === updates[0].item.id)
  assert.ok(origin?.installed)
  const installed = origin.installed
  const cases = [
    { ...origin, installed: { ...installed, global: true } },
    { ...origin, latest: null },
    { ...origin, installed: { ...installed, broken: true } },
    { ...origin, installed: { ...installed, held: true } },
    { ...origin, updatable: false },
  ]
  const result = scoopInventory({ ...catalog, packages: cases }).packages
  assert.deepEqual(
    result.map((p) => p.status),
    ['update', 'missing', 'broken', 'held', 'current'],
  )
  assert.ok(result.every((p) => !p.actions.update))
})
test('grouping and numeric version sorting keep a stable package identity', () => {
  const installed = queryRows(rows, 'packages', '', noFilters, new Set())
  const groups = groupRows(sortRows(installed, 'name', false), 'status')
  assert.deepEqual(
    groups.map((g) => g.key),
    ['update', 'current', 'held'],
  )
  const first = { ...rows[0], item: { ...rows[0].item, latest: '1.11' } }
  const second = { ...rows[1], item: { ...rows[1].item, latest: '1.2' } }
  assert.equal(sortRows([first, second], 'latest', false)[0], second)
  assert.equal(sortRows([first, second], 'latest', true)[0], first)
  assert.equal(groups.flatMap((g) => g.entries).length, installed.length)
})
test('cache cleanup retains all active versions, candidates and unknown files', () => {
  const files = [
    ...catalog.cache,
    { app: 'git', version: '2.52.0', file: 'git#2.52.0#latest', modified: 0, size: 1 },
    { app: 'missing', version: '1', file: 'missing#1#old', modified: 0, size: 1 },
  ]
  const old = outdatedCache(files, catalog)
  assert.equal(old.length, 3)
  assert.ok(old.some((f) => f.app === 'git' && f.version === '2.50.1'))
  assert.ok(!old.some((f) => f.app === 'missing' || f.version === '2.52.0' || f.version === '2.51.0'))
})
test('date series use calendar days and ignore future or expired samples', () => {
  const noon = new Date(2026, 5, 15, 12).getTime()
  const day = 24 * 3600000
  assert.deepEqual(
    daySeries(
      [
        { value: 3, stamp: noon },
        { value: 5, stamp: noon - day },
        { value: 99, stamp: noon - 4 * day },
        { value: 99, stamp: noon + day },
      ],
      noon,
      3,
    ),
    [0, 5, 3],
  )
  assert.equal(bytes(1024 ** 2 * 1.25, 2), '1.25 MB')
  assert.equal(bytes(0), '0 B')
})
test('command display distinguishes local, global and bucket-qualified actions', () => {
  assert.equal(
    command({ manager: 'scoop', kind: 'update', id: 'main/git@global' }),
    'scoop update git --global',
  )
  assert.equal(
    command({ manager: 'scoop', kind: 'install', id: 'extras/vscode' }),
    'scoop install extras/vscode',
  )
  assert.equal(
    command({ manager: 'scoop', kind: 'reset', id: 'main/git', version: '1.0' }),
    'scoop reset git@1.0',
  )
})
test('names outrank description matches and search accepts display architecture and bucket/name', () => {
  const results = queryRows(rows, 'discover', 'git arch:x64', noFilters, new Set())
  const ranked = sortRows(results, 'name', false, 'git arch:x64')
  assert.equal(ranked[0].item.id, 'main/git')
  assert.equal(ranked[1].item.id, 'main/git-lfs')
  assert.equal(queryRows(rows, 'discover', 'main/git-lfs', noFilters, new Set()).length, 1)
})
