// Run the feature-gated walkthrough with the platform's native GPUI renderer.
// The default walkthrough uses demo data. Only windows-smoke.mjs passes
// --test-scoop and supplies a disposable installation on a hosted runner.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { mkdir, open, readFile, stat } from 'node:fs/promises'
import { join, resolve } from 'node:path'

const executable = resolve(process.argv[2])
const output = resolve(process.argv[3] ?? 'artifacts/windows')
assert.ok(process.argv[4] === undefined || process.argv[4] === '--test-scoop')
const live = process.argv[4] === '--test-scoop'
const expected = live ? ['scoop-installed', 'scoop-log', 'scoop-cleanup', 'scoop-recovery'] : [
  'about',
  'cache',
  'cleanup',
  'mdm',
  'cleanup-start',
  'text-cleanup-start',
  'failed-installer',
  'uninstall-review',
  'leftovers',
  'leftover-review',
  'quarantine',
  'broken-entry',
  'text-cleanup',
  'text-recovery',
  'commands',
  'compact',
  'compact-inspector',
  'dark',
  'discovery',
  'downloads',
  'ghproxy',
  'index',
  'inspector',
  'install',
  'light',
  'managers',
  'menu',
  'mixed',
  'sources',
  'targets',
  'tasks',
  'tools-updates',
  'text-150',
  'text-225',
  'text-review',
  'text-tasks',
  'text-queue',
  'text-downloads',
  'text-files',
  'text-log',
  'text-stats',
  'text-empty',
  'text-pref-package-managers',
  'text-pref-downloads',
  'text-pref-github-acceleration',
  'text-pref-scoop',
  'text-general',
  'text-import',
  'text-import-list',
  'text-pref-package-managers-more',
  'text-pref-downloads-more',
  'text-pref-github-acceleration-more',
  'text-pref-scoop-more',
  'text-menu',
  'text-inspector',
  'text-small',
  'text-typing',
  'text-actions',
  'text-short-sources',
  'text-batch',
  'text-updates',
  'text-update-batch',
  'text-no-results',
  'text-settings',
  'text-sources',
  'text-source-details',
  'text-cache',
  'text-about',
  ...(process.platform === 'win32' ? ['dpi-120', 'dpi-144', 'dpi-168', 'dpi-192', 'dpi-192-large'] : []),
]
await mkdir(output, { recursive: true })
const diagnostics = join(output, live ? 'gpui-scoop.log' : 'gpui.log')
const log = await open(diagnostics, 'w')
try {
  // A previous run may already have written files into the output folder.
  const started = Date.now()
  const child = spawn(
    executable,
    [live ? '--test-scoop' : '--demo', '--opaque-window', '--diagnostics', '--snapshots', output],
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
