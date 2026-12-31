import assert from 'node:assert/strict'
import { test } from 'node:test'
import { command } from '../src/lib/catalog.ts'
import { proxyPrefix, publicPrefix } from '../src/lib/ghproxy.ts'
import { mergeMatches } from '../src/lib/managers/model.ts'
import { winget } from '../src/lib/managers/winget.ts'
import type { ManagerRecord } from '../src/lib/types.ts'
import { previewClient } from '../src/preview/client.ts'

test('WinGet confirmation previews the entire exact command and separates providers', () => {
  assert.equal(
    command({ manager: 'winget', kind: 'install', id: 'Git.Git' }),
    'winget install --id Git.Git --exact --source winget --disable-interactivity --no-upgrade --silent --accept-package-agreements --accept-source-agreements',
  )
  assert.equal(
    command({ manager: 'winget', kind: 'update', id: 'Git.Git' }),
    'winget upgrade --id Git.Git --exact --source winget --disable-interactivity --silent --accept-package-agreements --accept-source-agreements',
  )
  assert.equal(
    command({ manager: 'winget', kind: 'uninstall', id: 'Git.Git' }),
    'winget uninstall --id Git.Git --exact --source winget --disable-interactivity',
  )
  assert.equal(
    command({ manager: 'winget', kind: 'hold', id: 'Git.Git' }),
    'winget pin add --id Git.Git --exact --source winget --disable-interactivity --blocking',
  )
  assert.equal(
    command({ manager: 'winget', kind: 'unhold', id: 'Git.Git' }),
    'winget pin remove --id Git.Git --exact --source winget --disable-interactivity',
  )
  assert.equal(command({ manager: 'scoop', kind: 'install', id: 'main/git' }), 'scoop install main/git')
  assert.equal(
    command({ manager: 'winget', kind: 'sync' }),
    'winget source update --name winget --disable-interactivity',
  )
})
test('only WinGet upgrade eligibility can authorize an upgrade in the view', async () => {
  const sample: ManagerRecord = {
    name: 'Example',
    id: 'A.First',
    version: '1',
    available: null,
    multiple: false,
    pin: null,
  }
  const installed = [
    sample,
    { ...sample, id: 'A.Second', available: '3' },
    { ...sample, id: 'A.Third', multiple: true },
    { ...sample, id: 'A.Pinned', available: '2', pin: 'Blocking' },
  ]
  const results = [
    { ...sample, id: 'a.first', version: '2' },
    { ...sample, id: 'A.Second', version: '3' },
    { ...sample, id: 'A.Third' },
    { ...sample, id: 'B.New' },
  ]
  const client = previewClient({ demo: true, version: '0.2.0', mica: false })
  client.inventory = async () => ({
    version: '1.10',
    warning: null,
    checkedAt: 1,
    supportsPins: true,
    packages: installed,
    ignored: 0,
  })
  client.search = async () => ({ packages: results, ignored: 0, limited: false })
  assert.ok(winget.load && winget.search)
  const local = await winget.load(client)
  const matches = await winget.search(client, 'example')
  const rows = mergeMatches(local.packages, [matches])
  assert.equal(rows.length, 5)
  assert.deepEqual(
    rows.map((p) => p.actions.update?.kind ?? p.actions.install?.kind ?? null),
    [null, 'update', null, null, 'install'],
  )
  assert.equal(rows[0].id, 'A.First')
  assert.equal(rows[0].latest, '2')
  assert.equal(rows[0].installed?.version, '1')
  assert.equal(rows[3].actions.unhold?.kind, 'unhold')
  assert.deepEqual(rows[2].actions, {})
  const multiple = { ...rows[0], status: 'multiple' as const }
  assert.deepEqual(mergeMatches(rows, [{ packages: [multiple] }])[0].actions, {})
})
test('GHProxy permits only explicit HTTPS prefixes or local HTTP', () => {
  assert.equal(proxyPrefix(publicPrefix), publicPrefix)
  assert.equal(
    proxyPrefix(' https://download.example.org:8443/gh '),
    'https://download.example.org:8443/gh/',
  )
  assert.equal(proxyPrefix('http://127.0.0.1:8181'), 'http://127.0.0.1:8181/')
  assert.equal(proxyPrefix('http://[::1]/gh'), 'http://[::1]/gh/')
  for (const url of [
    '',
    'ftp://example.org',
    'http://example.com',
    'http://127.0.0.1.bad.test/',
    'https://user:pw@host.org',
    'https://host.org/q?token=yes',
    'https://host.org/#frag',
    'https:///host',
    'https://host/../d',
    'https://host/https://github.com/',
    'https://host/%2e%2e/',
    'https://a.example/\npath',
  ])
    assert.equal(proxyPrefix(url), null, url)
})
