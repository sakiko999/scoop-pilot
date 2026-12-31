// Isolated engine or GPUI lifecycle test with Windows PowerShell 5.1.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { checkRunner, engineTest, scoopFixture } from './windows-fixture.mjs'

assert.ok(['--engine', '--gpui'].includes(process.argv[2]))
const gui = process.argv[2] === '--gpui'
const target = process.argv[3]
checkRunner(target)
const { env, manifest } = await scoopFixture(gui ? 'pilot GPUI 试用-' : 'pilot 试用-')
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
  if (gui) {
    const exe = join('target', target, 'debug', 'scoop-pilot.exe')
    const args = ['scripts/native-ui.mjs', exe, 'artifacts/windows', '--test-scoop']
    const run = spawn(process.execPath, args, { env, stdio: 'inherit' })
    const [code] = await once(run, 'exit')
    assert.equal(code, 0, 'The native GPUI fixture failed')
  } else {
    await engineTest(target, 'windows', env)
  }
} finally {
  server.close()
}
