// Standalone Scoop lifecycle test with Windows PowerShell 5.1.
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { checkRunner, engineTest, scoopFixture } from './windows-fixture.mjs'

assert.equal(process.argv[2], '--engine')
const target = process.argv[3]
checkRunner(target)
const { env, manifest } = await scoopFixture('pilot 试用-')
// Only this process should use PowerShell 5.1. The native suite uses pwsh.
const path = Object.keys(env).find((key) => key.toLowerCase() === 'path')
assert.ok(path)
env[path] = env[path]
  .split(';')
  .filter((p) => !existsSync(join(p.replaceAll('"', ''), 'pwsh.exe')))
  .join(';')

const payload = 'Scoop Pilot integration test\n'
const server = createServer((req, res) => {
  if (req.url !== '/pilot.txt') return res.writeHead(404).end()
  res.writeHead(200, { 'content-length': Buffer.byteLength(payload), 'content-type': 'text/plain' })
  res.end(payload)
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
try {
  await manifest(`http://127.0.0.1:${server.address().port}/pilot.txt`, payload)
  await engineTest(target, 'windows', env)
} finally {
  server.close()
}
