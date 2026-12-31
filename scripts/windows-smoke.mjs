// Windows CI only. A private Scoop installation in RUNNER_TEMP uses a
// disposable, locally served text file. WinGet tests only a portable fixture.
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { existsSync } from 'node:fs'
import { cp, mkdir, mkdtemp, readFile, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { dirname, join, resolve } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { promisify } from 'node:util'
import { chromium } from 'playwright'
import { verifyGlobals } from './global-ui.mjs'
import { verifyWinGet } from './winget-smoke.mjs'

if (process.platform !== 'win32' || !process.env.RUNNER_TEMP || !process.env.GITHUB_ACTIONS)
  throw Error('Run in an isolated Windows CI job')
const engineOnly = process.argv[2] === '--engine'
const temp = await mkdtemp(join(process.env.RUNNER_TEMP, 'pilot 试用-'))
const root = join(temp, 'Scoop')
const current = join(root, 'apps', 'scoop', 'current')
const manifests = join(root, 'buckets', 'main', 'bucket')
const app = 'pilot-fixture'
const id = `main/${app}`
const screenshots = resolve('artifacts/windows')
await Promise.all([
  mkdir(manifests, { recursive: true }),
  mkdir(join(root, 'shims'), { recursive: true }),
  mkdir(screenshots, { recursive: true }),
  cp(resolve('target/scoop-upstream'), current, { recursive: true, filter: (p) => !p.endsWith('.git') }),
])
await writeFile(
  join(root, 'config.json'),
  JSON.stringify({
    last_update: new Date().toISOString(),
    aria2_enabled: false,
    show_update_log: false,
  }),
)
const payload = 'Scoop Pilot integration test\n'.repeat(engineOnly ? 1 : 16384)
const hash = createHash('sha256').update(payload).digest('hex')
const publicAsset = 'https://github.com/sakiko999/scoop-pilot/releases/download/v0.0.0/pilot.txt'
let transfers = 0
let mirrored = 0
const server = createServer(async (req, res) => {
  if (req.method === 'GET') {
    transfers++
    if (req.url === `/gh/${publicAsset}`) mirrored++
  }
  res.writeHead(200, { 'content-length': Buffer.byteLength(payload), 'content-type': 'text/plain' })
  // Stream the first fixture slowly enough for several real curl speed readings.
  // Subsequent MDM transfers exercise quick completion and the cache path.
  if (!engineOnly && mirrored === 1 && req.method === 'GET' && req.url === `/gh/${publicAsset}`) {
    const block = payload.length / 32
    let offset = 0
    for (const length of [1, 2, 1, 3, 4, 2, 1, 1, 3, 4, 1, 2, 3, 2, 1, 1]) {
      if (res.destroyed) return
      res.write(payload.slice(offset, offset + length * block))
      offset += length * block
      if (offset < payload.length) await delay(180)
    }
    res.end(payload.slice(offset))
  } else res.end(payload)
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
const fixture = async (version) => {
  const manifest = {
    version,
    description: '本地安装测试',
    homepage: 'https://scoop.sh/',
    license: 'MIT',
    url: engineOnly ? `http://127.0.0.1:${server.address().port}/pilot.txt` : publicAsset,
    hash,
  }
  await writeFile(join(manifests, `${app}.json`), JSON.stringify(manifest))
}
await fixture('1.0.0')
const environment = {
  ...process.env,
  SCOOP: root,
  SCOOP_GLOBAL: join(temp, 'global'),
  SCOOP_CACHE: join(root, 'cache'),
  XDG_CONFIG_HOME: join(temp, 'config'),
}
if (engineOnly) {
  // Exercise Windows PowerShell 5.1 for this process only. The UI run
  // below keeps the ordinary PATH and uses PowerShell 7.
  const pathKey = Object.keys(environment).find((key) => key.toLowerCase() === 'path')
  assert.ok(pathKey)
  environment[pathKey] = environment[pathKey]
    .split(';')
    .filter((p) => !existsSync(join(p.replaceAll('"', ''), 'pwsh.exe')))
    .join(';')
  const test = spawn(
    'cargo',
    [
      'test',
      '-p',
      'scoop-engine',
      '--locked',
      '--target',
      process.argv[3],
      '--test',
      'windows',
      '--',
      '--ignored',
      '--nocapture',
    ],
    { env: environment, stdio: 'inherit' },
  )
  const [code] = await once(test, 'exit')
  server.close()
  process.exit(code ?? 1)
}
const exe = resolve(process.argv[2])
const port = Number(process.env.PILOT_TEST_PORT)
assert.ok(Number.isInteger(port) && port > 1024 && port <= 65535, 'Run with scripts/webview-test.ps1')
// Start from a legacy two-manager profile and enable the rest in the UI.
const profile = join(process.env.APPDATA, 'scoop-pilot')
await mkdir(profile, { recursive: true })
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
  { flag: 'wx' },
)
const child = spawn(exe, ['--diagnostics'], {
  env: {
    ...environment,
    WEBVIEW2_USER_DATA_FOLDER: await mkdtemp(join(process.env.RUNNER_TEMP, 'pilot-webview-')),
  },
  stdio: 'inherit',
})
console.log('Started Scoop Pilot', child.pid, 'on', process.arch, 'for local CDP on', port)
let browser
let page
let endpointError
async function diagnostics() {
  const probe = spawn(
    'pwsh',
    [
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      `
   Get-Process -Id ${child.pid} -ErrorAction SilentlyContinue | Select-Object ProcessName, Responding, MainWindowTitle, CPU | Format-List
   Add-Type -AssemblyName UIAutomationClient
   $handle=(Get-Process -Id ${child.pid}).MainWindowHandle
   if ($handle -ne [IntPtr]::Zero) {
     $win=[System.Windows.Automation.AutomationElement]::FromHandle($handle)
     $win.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | Select-Object -First 30 | ForEach-Object { $_.Current.Name }
   }
   Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' AND ParentProcessId=${child.pid}" | ForEach-Object {
     [pscustomobject]@{ PID=$_.ProcessId; Runtime=$_.ExecutablePath; Debugger=($_.CommandLine -match 'remote-debugging-port=${port}') }
   } | Format-List
 `,
    ],
    { stdio: 'inherit' },
  )
  await once(probe, 'exit')
}
async function waitFor(fn, label, timeout = 45000) {
  const end = Date.now() + timeout
  while (Date.now() < end) {
    if (child.exitCode !== null) throw Error(`The desktop application exited with ${child.exitCode}`)
    const result = await fn()
    if (result) return result
    await delay(250)
  }
  throw Error(`Timed out waiting for ${label}`)
}
// Exercise the other download path with a real, disposable MDM process.
// MDM's server mode (--headless) ignores local destination parameters.
// Use its desktop process with off-screen software drawing. Keep remote
// control off, and never print ipc.json or its token.
async function withRunningMdm(cli, test) {
  const bin = dirname(cli)
  assert.ok(bin.startsWith(join(process.env.RUNNER_TEMP, 'pilot-downloader')))
  const data = join(bin, 'data')
  const downloads = join(temp, 'mdm downloads')
  await Promise.all([mkdir(data, { recursive: true }), mkdir(downloads)])
  const env = {
    ...environment,
    MDM_OFFSCREEN: '1',
    MDM_DATA_DIR: data,
    MDM_DOWNLOADS: downloads,
    MDM_REMOTE: 'off',
    MDM_ARIA2: 'off',
  }
  const mdm = spawn(join(bin, 'misterdownloadmanager.exe'), ['--software-drawing'], {
    env,
    stdio: 'ignore',
  })
  const api = (state) => promisify(execFile)(cli, ['api', state], { env, timeout: 12000 })
  let enabled = false
  try {
    await waitFor(
      async () => {
        if (mdm.exitCode !== null) throw Error(`MDM exited with ${mdm.exitCode}`)
        try {
          const session = JSON.parse(await readFile(join(data, 'ipc.json'), 'utf8'))
          return session.pid === mdm.pid
        } catch {
          return false
        }
      },
      'private MDM instance',
      20000,
    )
    await waitFor(
      async () => {
        if (mdm.exitCode !== null) throw Error(`MDM exited with ${mdm.exitCode}`)
        try {
          await api('on')
          return true
        } catch {
          return false
        }
      },
      'desktop MDM automation API',
      25000,
    )
    enabled = true
    try {
      await test()
    } catch (error) {
      const snapshot = await promisify(execFile)(cli, ['--json', 'status'], {
        env,
        timeout: 5000,
      }).catch(() => null)
      if (snapshot) {
        const list = JSON.parse(snapshot.stdout)
        console.log(
          'MDM fixture status',
          list.downloads?.map((item) => ({
            status: item.status,
            inStaging: item.path?.includes('.pilot-'),
            fixture: item.file?.startsWith('pilot-fixture#'),
          })),
        )
      }
      throw error
    }
  } finally {
    if (enabled) await api('off').catch(() => {})
    if (mdm.exitCode === null) mdm.kill()
  }
}
try {
  const endpoint = `http://127.0.0.1:${port}`
  await waitFor(async () => {
    try {
      const response = await fetch(`${endpoint}/json/version`, { signal: AbortSignal.timeout(1500) })
      if (!response.ok) endpointError = `HTTP ${response.status}`
      return response.ok
    } catch (error) {
      endpointError = error.cause?.code ?? error.message
      return false
    }
  }, 'WebView2')
  browser = await chromium.connectOverCDP(endpoint)
  page = await waitFor(
    () =>
      browser
        .contexts()
        .flatMap((c) => c.pages())
        .find((p) => p.url().includes('tauri.localhost')),
    'Tauri window',
  )
  page.setDefaultTimeout(15000)
  page.on('pageerror', (error) => console.error('Window error', error.message))
  await page.locator('.app').waitFor()
  const invoke = (cmd, args = {}) =>
    page.evaluate(([command, params]) => window.__TAURI_INTERNALS__.invoke(command, params), [cmd, args])
  assert.equal((await invoke('mode')).demo, false)
  const state = () => invoke('catalog')
  const snapshot = await state()
  console.log('Scoop', snapshot.environment.scoopVersion, '·', snapshot.environment.arch)
  assert.equal(snapshot.environment.root, root)
  assert.match(snapshot.environment.powershell, /[\\/]pwsh\.exe$/i)
  assert.equal(snapshot.packages.length, 1)
  const run = async (kind, click, manager = 'scoop') => {
    const before = (await invoke('tasks'))[0]?.id ?? 0
    await click()
    const task = await waitFor(
      async () => {
        const current = (await invoke('tasks')).find(
          (job) => job.id > before && job.request.manager === manager && job.request.kind === kind,
        )
        return ['failed', 'succeeded', 'cancelled'].includes(current?.phase) ? current : null
      },
      kind,
      manager === 'winget' ? 150000 : 45000,
    )
    console.log(kind, task.phase, task.logs.join('\n'))
    assert.equal(task.phase, 'succeeded', task.error ?? kind)
    assert.ok(
      manager === 'winget' || !task.logs.some((line) => line.startsWith('[stderr]')),
      `Unexpected Scoop diagnostics for ${kind}`,
    )
    return task
  }
  const button = (name) => page.getByRole('button', { name, exact: true })
  const installed = async () => (await state()).packages.find((pkg) => pkg.id === id)?.installed
  const selectFixture = async () => {
    await page.locator('nav [data-page=packages]').click()
    await button('软件包范围').click()
    await page.locator('.popup').getByText('全部软件包', { exact: true }).click()
    await page.locator('#search').fill(id)
    await button(id).click()
  }
  const verifyTransfer = (task, transport) => {
    assert.equal(task.downloads?.length, 1)
    const [download] = task.downloads
    assert.equal(download.state, 'verified')
    assert.equal(download.transport, transport)
    assert.equal(download.file, 'pilot.txt')
    assert.equal(download.viaProxy, true)
    assert.equal(download.progress.downloaded, Buffer.byteLength(payload))
    assert.equal(download.progress.total, Buffer.byteLength(payload))
    assert.equal(download.progress.speed, null)
    assert.ok(!('samples' in download))
    return download
  }
  await selectFixture()
  // A strict MDM-only download must succeed without invoking Scoop, and
  // Scoop must then use these exact bytes without a second transfer.
  const cli = process.env.PILOT_MDM
  assert.ok(cli)
  // With MDM disabled, the inbox curl must also be able to populate the
  // canonical cache entry. Delete just this fixture before the MDM test.
  const settings = await invoke('settings')
  assert.equal(settings.backend, 'native', 'Legacy downloader preference')
  await button('GHProxy · 已开启').waitFor()
  const native = await run('download', async () => {
    await invoke('enqueue', { requests: [{ manager: 'scoop', kind: 'download', id }] })
    await page.locator('nav [data-page=downloads]').click()
  })
  const transfer = verifyTransfer(native, 'curl')
  const readings = await invoke('download_samples', { taskId: native.id, downloadId: transfer.id })
  assert.ok(readings.length >= 2 && readings.length <= 241)
  assert.ok(readings.some(({ speed }) => speed > 0))
  assert.ok(readings.every((point, index) => index === 0 || readings[index - 1].elapsed < point.elapsed))
  assert.deepEqual(await invoke('download_samples', { taskId: native.id, downloadId: 0 }), [])
  await page.locator('.transfer-detail .verified').waitFor()
  assert.equal(await page.locator('.transfer-position strong').innerText(), '100%')
  assert.equal(await page.locator('.transfer-position progress').evaluate((el) => el.position), 1)
  await page.locator('.speed-line').first().waitFor()
  await page.locator('.sample-picker').press('Home')
  await page.locator('.sample-info').waitFor()
  await page.screenshot({ path: join(screenshots, 'downloads.png'), animations: 'disabled' })
  await button('查看任务日志').click()
  await page.locator('.terminal').filter({ hasText: 'Downloader · curl' }).waitFor()
  console.log('Verified per-file download samples and task log in WebView2', readings.length)
  await selectFixture()
  assert.ok(native.logs.some((line) => line.includes('GHProxy · checksum verified')))
  assert.equal(mirrored, 1)
  const nativeCache = (await state()).cache
  assert.equal(nativeCache.length, 1)
  assert.equal(await readFile(join(root, 'cache', nativeCache[0].file), 'utf8'), payload)
  await run('clearCache', () =>
    invoke('enqueue', { requests: [{ manager: 'scoop', kind: 'clearCache', files: nativeCache }] }),
  )
  assert.equal((await state()).cache.length, 0)
  console.log('Verified GHProxy → system curl → Scoop cache without MDM')
  await invoke('configure', { settings: { ...settings, backend: 'mdm', proxy: 'none', cli } })
  await waitFor(async () => (await state()).environment.mdm === cli, 'MDM discovery')
  const cliTask = await run('download', () =>
    invoke('enqueue', { requests: [{ manager: 'scoop', kind: 'download', id }] }),
  )
  verifyTransfer(cliTask, 'MDM CLI')
  assert.equal(await installed(), null)
  const downloads = (await state()).cache
  assert.equal(downloads.length, 1)
  assert.equal(await readFile(join(root, 'cache', downloads[0].file), 'utf8'), payload)
  assert.ok(transfers > 1)
  assert.equal(mirrored, transfers, 'MDM CLI must use the GHProxy prefix')
  const count = transfers
  const reuse = await run('install', () => button('安装').click())
  assert.ok(!reuse.downloads?.length, 'No transfer should be recorded for a cache hit')
  assert.equal(transfers, count, 'Scoop did not reuse the MDM download')
  console.log('Verified MDM → Scoop cache reuse', downloads[0].file)
  assert.equal((await installed()).version, '1.0.0')
  assert.equal((await state()).packages[0].arch, snapshot.packages[0].arch)
  assert.equal(await readFile(join(root, 'apps', app, 'current', 'pilot.txt'), 'utf8'), payload)
  await run('hold', () => button('锁定版本').click())
  assert.equal((await installed()).held, true)
  await fixture('2.0.0')
  await invoke('refresh')
  await waitFor(async () => (await state()).packages[0].updatable, 'catalog refresh')
  await assert.rejects(invoke('enqueue', { requests: [{ manager: 'scoop', kind: 'update', id }] }))
  await run('unhold', () => button('解除锁定').click())
  await withRunningMdm(cli, async () => {
    const before = transfers
    await invoke('configure', {
      settings: { ...settings, backend: 'mdm', mode: 'ipc', cli },
    })
    await invoke('refresh')
    await waitFor(async () => (await state()).environment.ipc, 'portable MDM discovery')
    const ipcTask = await run('update', () => button('更新至 2.0.0').click())
    verifyTransfer(ipcTask, 'MDM IPC')
    assert.ok(transfers > before, 'Missing MDM IPC download')
    assert.equal(mirrored, transfers, 'MDM IPC must use the GHProxy prefix')
    assert.equal(await readFile(join(root, 'apps', app, 'current', 'pilot.txt'), 'utf8'), payload)
    console.log('Verified running MDM app → IPC → Scoop update')
  })
  assert.equal((await installed()).version, '2.0.0')
  assert.deepEqual((await installed()).previous, ['1.0.0'])
  await page.screenshot({ path: join(screenshots, 'installed.png') })
  await run('cleanup', () =>
    invoke('enqueue', { requests: [{ manager: 'scoop', kind: 'cleanup', id }] }),
  )
  assert.deepEqual((await installed()).previous, [])
  const cached = (await state()).cache
  assert.equal(cached.length, 2)
  await run('clearCache', () =>
    invoke('enqueue', { requests: [{ manager: 'scoop', kind: 'clearCache', files: [cached[0]] }] }),
  )
  assert.deepEqual(
    (await state()).cache.map((f) => f.file),
    [cached[1].file],
  )
  // Keep the disposable package installed for the mixed-manager batch below.
  await page.getByRole('navigation').getByText('设置', { exact: true }).click()
  // Subsequent WinGet progress must still reach the window after changing
  // languages, without requiring an application restart.
  await page.getByRole('combobox', { name: '界面语言' }).selectOption('en-US')
  await page.getByRole('combobox', { name: 'Language', exact: true }).selectOption('zh-CN')
  await page.locator('html[lang="zh-CN"]').waitFor()
  await verifyWinGet({
    invoke,
    run: (kind, click) => run(kind, click, 'winget'),
    snapshot,
    page,
    waitFor,
    screenshots,
    scoopId: id,
  })
  assert.equal(await installed(), null)
  await page.getByRole('navigation').getByText('设置', { exact: true }).click()
  // The runner is disposable. Toggle the mirror back through the UI as well,
  // keeping native and view preferences in sync through the final theme save.
  const toggle = page.getByRole('switch', { name: '启用 GHProxy' })
  assert.ok(await toggle.isChecked())
  await toggle.click()
  await waitFor(async () => !(await invoke('settings')).ghproxyEnabled, 'Disable GHProxy')
  await verifyGlobals({ invoke, run, page, waitFor, screenshots })
  await page.locator('nav [data-page="settings"]').click()
  await button('深色').click()
  await page.locator('html[data-theme=dark]').waitFor()
  assert.equal((await invoke('settings')).theme, 'dark')
  await page.getByRole('navigation').getByText('任务', { exact: true }).click()
  await button('全部').click()
  await page.locator('.task-detail').waitFor()
  await page.screenshot({ path: join(screenshots, 'tasks.png') })
  const [exited] = await Promise.all([
    once(child, 'exit', { signal: AbortSignal.timeout(12000) }),
    button('关闭窗口')
      .click()
      .catch((error) => {
        if (!page.isClosed()) throw error
      }),
  ])
  assert.equal(exited[0], 0)
  const stored = async (file) => JSON.parse(await readFile(join(profile, file), 'utf8'))
  const geometry = await stored('window.json')
  assert.ok(geometry.width >= 780 && geometry.height >= 560)
  assert.equal((await stored('preferences.json')).theme, 'dark')
  console.log('Normal exit and saved window dimensions verified', geometry.width, geometry.height)
  console.log('Windows UI → Rust queue → PowerShell → Scoop verified.')
} catch (error) {
  if (!page) {
    console.error('WebView2 connection', endpointError)
    await diagnostics().catch(() => {})
  }
  if (page && !page.isClosed()) {
    console.error(
      (
        await page
          .locator('body')
          .innerText({ timeout: 2000 })
          .catch(() => '')
      ).slice(0, 3000),
    )
    await page.screenshot({ path: join(screenshots, 'failure.png') }).catch(() => {})
  }
  throw error
} finally {
  await browser?.close().catch(() => {})
  if (child.exitCode === null) child.kill()
  server.close()
}
