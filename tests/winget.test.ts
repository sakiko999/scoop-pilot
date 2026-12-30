import assert from 'node:assert/strict'
import { test } from 'node:test'
import { command } from '../src/lib/catalog.ts'
import { proxyPrefix, publicPrefix } from '../src/lib/ghproxy.ts'
import type { WinGetItem } from '../src/lib/types.ts'
import { rowAction, wingetRows } from '../src/lib/winget.ts'

test('WinGet confirmation previews the entire exact command and separates providers', () => {
  assert.equal(
    command({ kind: 'wingetInstall', id: 'Git.Git' }),
    'winget install --id Git.Git --exact --source winget --disable-interactivity --no-upgrade --silent --accept-package-agreements --accept-source-agreements',
  )
  assert.equal(
    command({ kind: 'wingetUpgrade', id: 'Git.Git' }),
    'winget upgrade --id Git.Git --exact --source winget --disable-interactivity --silent --accept-package-agreements --accept-source-agreements',
  )
  assert.equal(
    command({ kind: 'wingetUninstall', id: 'Git.Git' }),
    'winget uninstall --id Git.Git --exact --source winget --disable-interactivity',
  )
  assert.equal(
    command({ kind: 'wingetPin', id: 'Git.Git' }),
    'winget pin add --id Git.Git --exact --source winget --disable-interactivity --blocking',
  )
  assert.equal(
    command({ kind: 'wingetUnpin', id: 'Git.Git' }),
    'winget pin remove --id Git.Git --exact --source winget --disable-interactivity',
  )
  assert.equal(command({ kind: 'install', id: 'main/git' }), 'scoop install main/git')
  assert.equal(
    command({ kind: 'wingetSync' }),
    'winget source update --name winget --disable-interactivity',
  )
})
test('only WinGet upgrade eligibility can authorize an upgrade in the view', () => {
  const sample: WinGetItem = {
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
  const rows = wingetRows(installed, results, 'search', '', 'id', false)
  assert.deepEqual(rows.map(rowAction), [null, 'wingetUpgrade', null, 'wingetInstall'])
  assert.equal(rows[0].id, 'A.First')
  assert.equal(rows[0].latest, '2')
  assert.equal(rows[0].current, '1')
  assert.equal(wingetRows(installed, [], 'upgrades', '', 'name', false).length, 1)
  assert.equal(wingetRows(installed, [], 'installed', 'exam SECOND', 'state', false)[0]?.id, 'A.Second')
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
