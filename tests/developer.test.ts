import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  command,
  matchesSource,
  noFilters,
  offers,
  packageRows,
  queryRows,
  searchText,
} from '../src/lib/catalog.ts'
import { globals } from '../src/lib/managers/developer.ts'
import { managers, owner, requestKey } from '../src/lib/managers/index.ts'
import { conflictingDestination, identity, mergeMatches, packageKey } from '../src/lib/managers/model.ts'
import { previewClient } from '../src/preview/client.ts'

const demo = () => previewClient({ demo: true, version: '0.2.0', mica: false })

test('the npm ecosystem shares related offers without merging installations or favorites', async () => {
  const client = demo()
  const tools = globals.filter((m) => m.ecosystem === 'npm')
  assert.deepEqual(
    tools.map((m) => m.id),
    ['npm', 'pnpm', 'bun'],
  )
  const inventories = await Promise.all(
    tools.map(async (m) => {
      assert.ok(m.load)
      return m.load(client)
    }),
  )
  const items = inventories.flatMap((i) => i.packages)
  const installed = items.filter((p) => p.id === 'typescript')
  assert.equal(installed.length, 3)
  assert.equal(new Set(installed.map(identity)).size, 1)
  assert.equal(new Set(installed.map((p) => p.key)).size, 3)
  assert.equal(new Set(installed.map((p) => p.installed?.location)).size, 3)
  assert.equal(new Set(installed.map((p) => p.instance?.bin)).size, 3)
  assert.equal(conflictingDestination(installed), null)
  const rows = packageRows(installed)
  assert.equal(offers(rows, null, false).visible.length, 3)
  const bun = installed[2]
  const discovery = offers(rows, bun.key, true)
  assert.deepEqual(
    discovery.visible.map((r) => r.item.key),
    [bun.key],
  )
  assert.deepEqual(discovery.related.get(identity(bun)), installed)
  assert.deepEqual(offers([...rows].reverse(), bun.key, true).related.get(identity(bun)), installed)
  const favorite = queryRows(
    rows,
    'installed',
    'ecosystem:npm is:starred',
    noFilters,
    new Set([bun.key]),
  )
  assert.deepEqual(
    favorite.map((r) => r.item.manager.id),
    ['bun'],
  )
  assert.notEqual(packageKey(bun.manager, bun.id, 'different-global-dir'), bun.key)
  const expression = 'ecosystem:npm @scope/test'
  assert.equal(searchText(expression), '@scope/test')
  assert.deepEqual(
    managers.filter((m) => matchesSource(m.id, m.id, expression, noFilters)).map((m) => m.id),
    tools.map((m) => m.id),
  )
})

test('all CLI adapters dispatch common operations with explicit manager, installation and version', async () => {
  const client = demo()
  for (const manager of globals) {
    assert.ok(manager.load && manager.search && manager.details)
    const local = await manager.load(client)
    const env = local.instance
    assert.ok(env)
    assert.ok(!local.updatesChecked && local.packages.every((p) => !p.actions.update))
    const data = await manager.load(client, true)
    const update = data.packages.find((p) => p.actions.update)
    assert.ok(update?.actions.update)
    assert.equal(update.actions.update.targetVersion, update.latest)
    const id = manager.ecosystem === 'npm' ? 'http-server' : 'eza'
    const result = await manager.search(client, id, env)
    const install = result.packages[0].actions.install
    const remove = update.actions.uninstall
    assert.ok(install && remove)
    assert.equal(remove.targetVersion, update.installed?.version)
    for (const req of [install, update.actions.update, remove]) {
      assert.equal(req.manager, manager.id)
      assert.equal(req.instance, env.key)
      assert.equal(owner(req), manager)
      assert.equal(requestKey(req), req === install ? result.packages[0].key : update.key)
    }
    assert.equal(
      command(install),
      {
        npm: 'npm install --global http-server@14.1.1',
        pnpm: 'pnpm add --global http-server@14.1.1',
        bun: 'bun add --global http-server@14.1.1',
        cargo: 'cargo install eza --version 0.23.4',
      }[manager.id],
    )
    const match = await manager.search(client, update.id, env)
    const merged = mergeMatches(local.packages, [match]).find((p) => p.key === update.key)
    assert.ok(merged?.installed && !merged.actions.install && !merged.actions.update)
    await assert.rejects(manager.search(client, id, { ...env, key: 'old' }), /installation changed/)
    assert.match(await manager.details.read(client, id, env), new RegExp(id))
  }
})
