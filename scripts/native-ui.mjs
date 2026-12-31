// Run the feature-gated walkthrough with the platform's native GPUI renderer.
// The debug process supplies its own deterministic fixture data and exits
// after the last capture. Keep its diagnostics even on a timeout or panic.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { mkdir, open, readFile, stat } from 'node:fs/promises'
import { join, resolve } from 'node:path'

const executable = resolve(process.argv[2])
const output = resolve(process.argv[3] ?? 'artifacts/windows')
const expected = [
  'light',
  'dark',
  'discovery',
  'downloads',
  'ghproxy',
  'mixed',
  'targets',
  'tools-updates',
]
await mkdir(output, { recursive: true })
const diagnostics = join(output, 'gpui.log')
const log = await open(diagnostics, 'w')
try {
  // A previous run may already have written files into the output folder.
  const started = Date.now()
  const child = spawn(
    executable,
    ['--demo', '--opaque-window', '--diagnostics', '--snapshots', output],
    {
      env: { ...process.env, RUST_BACKTRACE: '1' },
      stdio: ['ignore', log.fd, log.fd],
      timeout: 240_000,
      killSignal: 'SIGKILL',
    },
  )
  const [code, signal] = await once(child, 'close')
  if (child.killed) throw Error('GPUI walkthrough timed out after four minutes')
  assert.equal(code, 0, `GPUI walkthrough exited with ${signal ?? code}`)
  const captures = new Map()
  for (const name of expected) {
    const path = join(output, `${name}.png`)
    assert.ok((await stat(path)).mtimeMs >= started, `Stale snapshot: ${name}`)
    const image = await readFile(path)
    assert.equal(image.subarray(0, 8).toString('hex'), '89504e470d0a1a0a', `Invalid PNG: ${name}`)
    assert.equal(image.subarray(-8, -4).toString(), 'IEND', `Incomplete PNG: ${name}`)
    const width = image.readUInt32BE(16)
    const height = image.readUInt32BE(20)
    assert.ok(width && height, `Empty snapshot: ${name}`)
    const digest = createHash('sha256').update(image).digest('hex')
    assert.ok(!captures.has(digest), `Identical snapshots: ${name} and ${captures.get(digest)}`)
    captures.set(digest, name)
    console.log(`${name}.png · ${width} × ${height}`)
  }
} catch (error) {
  await log.write(`\n${error.message}\n`)
  throw error
} finally {
  await log.close()
  console.log((await readFile(diagnostics, 'utf8')).slice(-8192))
}
