import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

// Cargo resolves workspace inheritance for the same package that produced the
// executable. Neither version checks nor manifest generation need a JS project.
const { packages } = JSON.parse(
  execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version=1'], {
    encoding: 'utf8',
  }),
)
const desktop = packages.find((pkg) => pkg.name === 'scoop-desktop')
assert.equal(desktop?.default_run, 'scoop-pilot')
const { version } = desktop
assert.match(version, /^\d+\.\d+\.\d+$/)
assert.equal(packages.find((pkg) => pkg.name === 'scoop-engine')?.version, version)
if (process.argv[2] === '--version') {
  console.log(version)
} else {
  const dir = process.argv[2] ?? 'artifacts'
  const manifest = JSON.parse(await readFile('scoop/scoop-pilot.template.json', 'utf8'))
  const file = 'scoop-pilot-x64.zip'
  const content = await readFile(join(dir, file))
  assert.equal(content.subarray(0, 4).toString('hex'), '504b0304', 'Expected an x64 ZIP archive')
  assert.equal(manifest.bin, `${desktop.default_run}.exe`)
  assert.deepEqual(Object.keys(manifest.architecture), ['64bit'])
  assert.deepEqual(Object.keys(manifest.autoupdate.architecture), ['64bit'])
  assert.equal(manifest.autoupdate.hash.url, '$baseurl/SHA256SUMS.txt')
  manifest.version = version
  const entry = manifest.architecture['64bit']
  assert.equal(entry.url, manifest.autoupdate.architecture['64bit'].url)
  entry.url = entry.url.replace('$version', version)
  assert.equal(entry.url, `${manifest.homepage}/releases/download/v${version}/${file}`)
  entry.hash = createHash('sha256').update(content).digest('hex')
  await writeFile(join(dir, 'SHA256SUMS.txt'), `${entry.hash}  ${file}\n`)
  await writeFile(join(dir, 'scoop-pilot.json'), `${JSON.stringify(manifest, null, 4)}\n`)
}
