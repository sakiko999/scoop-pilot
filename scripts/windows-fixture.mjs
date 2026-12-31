// Both PowerShell versions need a fresh private Scoop tree, including paths
// containing spaces and non-ASCII characters. Never use a real Scoop profile.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { cp, mkdir, mkdtemp, writeFile } from 'node:fs/promises'
import { isAbsolute, join, resolve } from 'node:path'

export function checkRunner(target) {
  const { GITHUB_ACTIONS, RUNNER_ENVIRONMENT, RUNNER_TEMP, RUNNER_OS, RUNNER_ARCH } = process.env
  if (
    process.platform !== 'win32' ||
    process.arch !== 'x64' ||
    GITHUB_ACTIONS !== 'true' ||
    RUNNER_ENVIRONMENT !== 'github-hosted' ||
    RUNNER_OS !== 'Windows' ||
    RUNNER_ARCH !== 'X64' ||
    target !== 'x86_64-pc-windows-msvc' ||
    !RUNNER_TEMP ||
    !isAbsolute(RUNNER_TEMP)
  ) {
    throw Error('Requires a disposable GitHub-hosted Windows x64 runner')
  }
}

export async function scoopFixture(prefix) {
  const temp = await mkdtemp(join(process.env.RUNNER_TEMP, prefix))
  const root = join(temp, 'Scoop')
  const manifests = join(root, 'buckets', 'main', 'bucket')
  await Promise.all([
    mkdir(manifests, { recursive: true }),
    mkdir(join(root, 'shims'), { recursive: true }),
    cp(resolve('target/scoop-upstream'), join(root, 'apps', 'scoop', 'current'), {
      recursive: true,
      filter: (path) => !path.endsWith('.git'),
    }),
  ])
  await writeFile(
    join(root, 'config.json'),
    JSON.stringify({
      last_update: new Date().toISOString(),
      aria2_enabled: false,
      show_update_log: false,
    }),
  )
  const env = {
    ...process.env,
    SCOOP: root,
    SCOOP_GLOBAL: join(temp, 'global'),
    SCOOP_CACHE: join(root, 'cache'),
    XDG_CONFIG_HOME: join(temp, 'config'),
  }
  const manifest = (url, payload) =>
    writeFile(
      join(manifests, 'pilot-fixture.json'),
      JSON.stringify({
        version: '1.0.0',
        description: '本地安装测试',
        homepage: 'https://scoop.sh/',
        license: 'MIT',
        url,
        hash: createHash('sha256').update(payload).digest('hex'),
      }),
    )
  return { temp, env, manifest }
}

export async function engineTest(target, name, env) {
  checkRunner(target)
  const test = spawn(
    'cargo',
    [
      'test',
      '--locked',
      '-p',
      'scoop-engine',
      '--target',
      target,
      '--test',
      name,
      '--',
      '--ignored',
      '--nocapture',
    ],
    { env, stdio: 'inherit' },
  )
  const [code] = await once(test, 'exit')
  assert.equal(code, 0, `Integration test ${name} failed`)
}
