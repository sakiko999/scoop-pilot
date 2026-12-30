import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

const json = async (path) => JSON.parse(await readFile(path, 'utf8'))
const { version } = await json('package.json')
const dir = process.argv[2] ?? 'artifacts'
const manifest = await json('scoop/scoop-pilot.template.json')
assert.match(version, /^\d+\.\d+\.\d+$/)
assert.equal((await json('src-tauri/tauri.conf.json')).version, version)
assert.equal((await readFile('Cargo.toml', 'utf8')).match(/^version = "([^"]+)"/m)?.[1], version)
manifest.version = version
const file = 'scoop-pilot-x64.zip'
const content = await readFile(join(dir, file))
assert.equal(content.subarray(0, 4).toString('hex'), '504b0304', 'Expected an x64 ZIP archive')
assert.deepEqual(Object.keys(manifest.architecture), ['64bit'])
assert.deepEqual(Object.keys(manifest.autoupdate.architecture), ['64bit'])
const entry = manifest.architecture['64bit']
assert.equal(entry.url, manifest.autoupdate.architecture['64bit'].url)
entry.url = entry.url.replace('$version', version)
assert.equal(entry.url, `${manifest.homepage}/releases/download/v${version}/${file}`)
entry.hash = createHash('sha256').update(content).digest('hex')
await writeFile(join(dir, 'scoop-pilot.json'), `${JSON.stringify(manifest, null, 4)}\n`)
