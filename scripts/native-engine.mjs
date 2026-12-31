// End-to-end coverage for the native queue. Only the two disposable packages
// below are touched. This runner needs the WinGet and MDM fixture steps.
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { appendFile, mkdir, readFile, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { basename, dirname, isAbsolute, join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'

import { checkRunner, engineTest, scoopFixture } from './windows-fixture.mjs'

const target = process.argv[2]
checkRunner(target)
const { PILOT_MDM, RUNNER_TEMP } = process.env
assert.ok(PILOT_MDM && isAbsolute(PILOT_MDM), 'Run scripts/mdm-fixture.ps1 first')
assert.equal(basename(PILOT_MDM), 'misterdownloadmanager-cli.exe')
assert.equal(dirname(dirname(PILOT_MDM)), join(RUNNER_TEMP, 'pilot-downloader'))

const { temp, env, manifest } = await scoopFixture('pilot-native 试用-')
const profile = join(temp, 'profile')
const data = join(dirname(PILOT_MDM), 'data')
const downloads = join(temp, 'mdm downloads')
await Promise.all([mkdir(profile), mkdir(data, { recursive: true }), mkdir(downloads)])

const payload = Buffer.from('Scoop Pilot integration test\n'.repeat(16384))
const releases = 'https://github.com/sakiko999/scoop-pilot/releases/download/'
const asset = `${releases}v0.0.0/pilot.txt`
const sums = (
  await readFile(new URL('../crates/scoop-engine/tests/data/sums-v0.1.0.txt', import.meta.url), 'utf8')
).replaceAll('\r\n', '\n')
await manifest(asset, payload)
await writeFile(join(temp, 'expected.txt'), payload)

let probes = 0
let mirrored = 0
let archives = 0
// A one-byte entry per GET lets Rust check for redundant transfers at the
// exact cache boundaries. No control endpoint is exposed by the application.
async function serve(req, res) {
  if (req.url === `/gh/${asset}` && ['HEAD', 'GET'].includes(req.method)) {
    if (req.method === 'GET') {
      await appendFile(join(temp, 'scoop.get'), 'x')
      mirrored++
    }
    res.writeHead(200, { 'content-length': payload.length, 'content-type': 'text/plain' })
    if (req.method === 'HEAD') return res.end()
    if (mirrored !== 1) return res.end(payload)
    // Leave time for multiple real curl throughput readings.
    let offset = 0
    for (const blocks of [1, 2, 1, 3, 4, 2, 1, 1, 3, 4, 1, 2, 3, 2, 1, 1]) {
      if (res.destroyed) return
      const end = offset + (blocks * payload.length) / 32
      res.write(payload.subarray(offset, end))
      offset = end
      if (offset < payload.length) await delay(180)
    }
    return res.end(payload.subarray(offset))
  }
  if (req.method === 'GET' && req.url === `/gh/${releases}v0.1.0/SHA256SUMS.txt`) {
    probes++
    return res.writeHead(200, { 'content-type': 'text/plain' }).end(probes === 1 ? 'landing page' : sums)
  }
  // The only upstream request allowed is a published portable hexyl archive.
  const url = req.url.slice('/gh/'.length)
  if (
    req.method !== 'GET' ||
    !req.url.startsWith('/gh/') ||
    !/^https:\/\/github\.com\/sharkdp\/hexyl\/releases\/download\/v[0-9.]+\/hexyl-v[0-9.]+-[\w-]+\.zip$/.test(
      url,
    )
  ) {
    return res.writeHead(400).end()
  }
  await appendFile(join(temp, 'winget.get'), 'x')
  archives++
  if (archives > 1) {
    // A successful status code must never bypass either SHA-256 check.
    return res.writeHead(200, { 'content-type': 'application/zip' }).end('fixture: incorrect checksum')
  }
  const response = await fetch(url, { signal: AbortSignal.timeout(35000) })
  if (!response.ok) throw Error(`GitHub ${response.status}`)
  const archive = Buffer.from(await response.arrayBuffer())
  res.writeHead(200, { 'content-type': 'application/zip', 'content-length': archive.length })
  res.end(archive)
}

const server = createServer((req, res) => {
  serve(req, res).catch((error) => {
    console.error('Fixture failed', error.message)
    if (res.headersSent) res.destroy()
    else res.writeHead(502).end()
  })
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
try {
  // Verify migration of an old profile without touching the real user profile.
  await writeFile(
    join(profile, 'preferences.json'),
    JSON.stringify({
      disabledManagers: ['npm', 'pnpm', 'bun', 'cargo'],
      scoop_root_override: '',
      proxy: '',
      download_backend: 'scoop',
      ghproxyEnabled: true,
      ghproxyUrl: `http://127.0.0.1:${server.address().port}/gh/`,
    }),
  )
  await engineTest(target, 'native_managers', {
    ...env,
    MDM_OFFSCREEN: '1',
    MDM_DATA_DIR: data,
    MDM_DOWNLOADS: downloads,
    MDM_REMOTE: 'off',
    MDM_ARIA2: 'off',
  })
  assert.equal(probes, 2)
  assert.equal(archives, 2)
  assert.ok(mirrored >= 3)
} finally {
  server.close()
}
