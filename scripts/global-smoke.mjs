// Integration test. The child gets isolated HOME, configuration and global
// directories. No published package or existing user installation is modified.
import { execFileSync, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:http'
import { homedir, tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { checkRunner } from './windows-fixture.mjs'

function buildTests(target) {
  const build = execFileSync(
    'cargo',
    [
      'test',
      '--locked',
      '-p',
      'scoop-engine',
      '--test',
      'global_managers',
      '--no-run',
      '--message-format=json',
      ...(target ? ['--target', target] : []),
    ],
    { encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 },
  )
  const binary = build
    .trim()
    .split('\n')
    .map((s) => JSON.parse(s))
    .find((msg) => msg.target?.name === 'global_managers' && msg.executable)?.executable
  if (!binary) throw Error('Missing integration test binary')
  return binary
}
const target = process.argv[2]
const hosted = process.platform === 'win32' && process.env.GITHUB_ACTIONS === 'true'
if (hosted) checkRunner(target)
const binary = buildTests(target)
const home = realpathSync(mkdtempSync(join(tmpdir(), 'pilot-tools-')))
const directory = (name) => {
  const path = join(home, name)
  mkdirSync(path, { recursive: true })
  return path
}
const label = '@pilot-test/sample'
const crate = 'pilot-test-tool'
const hash = (algorithm, data, encoding = 'hex') => createHash(algorithm).update(data).digest(encoding)

// npm is itself one of the tools under test and comes with Node. For the two
// additional CLIs, unpack only the pinned executables in the temporary tree.
// No package installation, lifecycle scripts or project files are required.
async function portableTools() {
  if (!hosted) return []
  const folder = directory('test tools')
  for (const [path, integrity, executable] of [
    [
      '@pnpm/exe.win32-x64/-/exe.win32-x64-12.31.0.tgz',
      'Nhj88NukbtfxL4tkH7S050ALVyNWASRIUnWaWccd4QRcDEansWbirYajrm/FeZt+VLz4gmi9lUGNi78wl0vT6Q==',
      'package/pnpm.exe',
    ],
    [
      '@oven/bun-windows-x64/-/bun-windows-x64-1.4.5.tgz',
      'FNvply651vcE/GHgNWz6mZvhmkwBuu8Hw54oNzA+CQog+HW+542rXQmZqNHRkFxazD9L3xi+iTtvO3engAgJfw==',
      'package/bin/bun.exe',
    ],
  ]) {
    const response = await fetch(`https://registry.npmjs.org/${path}`, {
      signal: AbortSignal.timeout(90000),
    })
    if (!response.ok) throw Error(`${path} returned HTTP ${response.status}`)
    const input = Buffer.from(await response.arrayBuffer())
    if (hash('sha512', input, 'base64') !== integrity) throw Error(`SHA-512 mismatch for ${path}`)
    execFileSync('tar', ['-xzf', '-', '-C', folder, executable], { input })
    if (!existsSync(join(folder, executable))) throw Error(`Missing ${executable}`)
  }
  return [join(folder, 'package'), join(folder, 'package', 'bin')]
}

function pack(folder, files) {
  const base = directory('source')
  for (const [path, data] of Object.entries(files)) {
    const full = join(base, folder, path)
    mkdirSync(join(full, '..'), { recursive: true })
    writeFileSync(full, data)
  }
  const file = join(home, 'test.tgz')
  execFileSync('tar', ['-czf', file, '-C', base, folder], {
    env: { ...process.env, COPYFILE_DISABLE: '1' },
  })
  return readFileSync(file)
}
const releases = ['1.0.0', '2.0.0'].map((version) => {
  const pkg = {
    name: label,
    version,
    description: 'Pilot fixture',
    bin: { 'pilot-test-tool': 'cli.js' },
  }
  const js = pack('package', {
    'package.json': JSON.stringify(pkg),
    'cli.js': '#!/usr/bin/env node\nconsole.log("fixture")\n',
  })
  const rust = pack(`${crate}-${version}`, {
    'Cargo.toml': `[package]\nname = "${crate}"\nversion = "${version}"\nedition = "2021"\n`,
    'src/main.rs': 'fn main() { println!("fixture"); }\n',
  })
  return { version, js, rust, pkg }
})
const server = createServer((req, res) => {
  const url = new URL(req.url, 'http://localhost')
  const path = decodeURIComponent(url.pathname)
  const data = existsSync(join(home, 'upgrade')) ? releases : releases.slice(0, 1)
  const current = data.at(-1)
  const json = (value) =>
    res
      .writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' })
      .end(JSON.stringify(value))
  if (path === '/-/v1/search')
    return json({ objects: [{ package: current.pkg }], total: 1, time: '2020-01-01T00:00:00Z' })
  if (path === `/${label}` || path === `/${label}/`)
    return json({
      name: label,
      'dist-tags': { latest: current.version },
      time: Object.fromEntries(data.map((r) => [r.version, '2020-01-01T00:00:00Z'])),
      versions: Object.fromEntries(
        data.map(({ pkg, version, js }) => [
          version,
          {
            ...pkg,
            dist: {
              tarball: `${origin}/sample-${version}.tgz`,
              shasum: hash('sha1', js),
              integrity: `sha512-${hash('sha512', js, 'base64')}`,
            },
          },
        ]),
      ),
    })
  if (path === `/${label}/latest`) return json(current.pkg)
  if (path === '/config.json') return json({ api: origin, dl: `${origin}/api/v1/crates` })
  if (path === '/api/v1/crates')
    return json({
      crates: [
        { id: crate, name: crate, max_version: current.version, description: 'Pilot Rust fixture' },
      ],
      meta: { total: 1 },
    })
  if (path === `/pi/lo/${crate}`) {
    return res.writeHead(200, { 'Content-Type': 'text/plain', ETag: `"${current.version}"` }).end(
      `${data
        .map(({ rust, version }) =>
          JSON.stringify({
            name: crate,
            vers: version,
            deps: [],
            cksum: hash('sha256', rust),
            features: {},
            yanked: false,
          }),
        )
        .join('\n')}\n`,
    )
  }
  for (const { version, js, rust } of data) {
    if (path === `/sample-${version}.tgz`)
      return res.writeHead(200, { 'Content-Type': 'application/octet-stream' }).end(js)
    if (path === `/api/v1/crates/${crate}/${version}/download`)
      return res.writeHead(200, { 'Content-Type': 'application/octet-stream' }).end(rust)
  }
  console.log('Unhandled fixture URL', path)
  res.writeHead(404).end()
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
const origin = `http://127.0.0.1:${server.address().port}`
try {
  const cargo = directory('cargo home')
  const pnpm = directory('pnpm home')
  const bun = directory('bun home')
  const cwd = directory('launch')
  writeFileSync(join(cwd, 'package.json'), '{"name":"untouched","version":"1.0.0"}')
  const profile = directory('cargo home/profile')
  directory('cargo home/crates root')
  writeFileSync(join(profile, 'install.toml'), '[install]\nroot="./crates root"\n')
  writeFileSync(
    join(cargo, 'config.toml'),
    `include = ["profile/install.toml"]\n[registry]\ndefault="pilot"\n[registries.pilot]\nindex="sparse+${origin}/"\n`,
  )
  const npmrc = join(home, '.npmrc')
  const prefix = directory('npm prefix').replaceAll('\\', '/')
  writeFileSync(
    npmrc,
    `prefix=${prefix}\nregistry=${origin}/\naudit=false\nfund=false\nfetch-retries=0\n`,
  )
  const path = [
    directory('pnpm home/bin'),
    pnpm,
    directory('bun home/bin'),
    ...(await portableTools()),
    process.env.PATH,
  ].join(delimiter)
  const env = {
    ...process.env,
    HOME: home,
    USERPROFILE: home,
    APPDATA: directory('appdata'),
    LOCALAPPDATA: directory('localappdata'),
    PILOT_TEST_GLOBALS: home,
    XDG_CONFIG_HOME: directory('config'),
    XDG_CACHE_HOME: directory('cache'),
    XDG_DATA_HOME: directory('data'),
    SCOOP: directory('scoop'),
    SCOOP_GLOBAL: directory('global'),
    CARGO_HOME: cargo,
    RUSTUP_HOME: process.env.RUSTUP_HOME ?? join(homedir(), '.rustup'),
    npm_config_registry: `${origin}/`,
    npm_config_userconfig: npmrc,
    npm_config_cache: directory('npm cache'),
    npm_config_audit: 'false',
    npm_config_fund: 'false',
    BUN_INSTALL: bun,
    BUN_CONFIG_REGISTRY: `${origin}/`,
    BUN_INSTALL_CACHE_DIR: directory('bun cache'),
    PNPM_HOME: pnpm,
    PNPM_CONFIG_REGISTRY: `${origin}/`,
    PNPM_CONFIG_MINIMUM_RELEASE_AGE: '0',
    NO_PROXY: '127.0.0.1,localhost',
    NO_COLOR: '1',
    PATH: path,
  }
  // Exercise config-relative Cargo paths and separately configured package
  // and command directories. Neither can be inferred from the CLI's home.
  delete env.CARGO_INSTALL_ROOT
  env.PNPM_CONFIG_GLOBAL_DIR = directory('pnpm packages')
  env.PNPM_CONFIG_GLOBAL_BIN_DIR = directory('pnpm commands')
  const packages = directory('bun project')
  const commands = directory('bun commands')
  const bunfig = `[install]\nglobalDir = ${JSON.stringify(packages)}\nglobalBinDir = ${JSON.stringify(commands)}\n`
  for (const dir of [env.HOME, env.XDG_CONFIG_HOME]) writeFileSync(join(dir, '.bunfig.toml'), bunfig)
  env.PATH = [commands, env.PNPM_CONFIG_GLOBAL_BIN_DIR, env.PATH].join(delimiter)
  // Windows environment keys are case-insensitive; avoid inheriting a
  // second spelling of PATH from the host instead of the isolated one.
  if (process.platform === 'win32')
    for (const k of Object.keys(env)) if (k !== 'PATH' && k.toUpperCase() === 'PATH') delete env[k]
  for (const k of Object.keys(env)) if (k.toLowerCase() === 'npm_config_prefix') delete env[k]
  const child = spawn(binary, ['--ignored', '--nocapture'], { cwd, env, stdio: 'inherit' })
  const [code] = await once(child, 'exit')
  if (code !== 0) throw Error(`Global manager integration failed (${code})`)
} finally {
  server.close()
  rmSync(home, { recursive: true, force: true, maxRetries: 5 })
}
