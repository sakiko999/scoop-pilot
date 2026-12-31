import assert from 'node:assert/strict'
import { execFile } from 'node:child_process'
import { once } from 'node:events'
import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { promisify } from 'node:util'

const exec = promisify(execFile)
const id = 'sharkdp.hexyl'
const exact = ['--id', id, '--exact', '--source', 'winget', '--disable-interactivity']

// The fixture only allows the portable hexyl archive. WinGet's selected
// installer hash must match both before staging and in the official CLI.
async function mirror() {
  const hits = []
  let probes = 0
  const sums = (
    await readFile(new URL('../crates/scoop-engine/tests/data/sums-v0.1.0.txt', import.meta.url), 'utf8')
  ).replaceAll('\r\n', '\n')
  const server = createServer(async (req, res) => {
    if (
      req.method === 'GET' &&
      req.url === '/gh/https://github.com/sakiko999/scoop-pilot/releases/download/v0.1.0/SHA256SUMS.txt'
    ) {
      probes++
      res
        .writeHead(200, { 'content-type': 'text/plain' })
        .end(probes === 1 ? 'unexpected landing page' : sums)
      return
    }
    const url = req.url.slice('/gh/'.length)
    if (
      req.method !== 'GET' ||
      !req.url.startsWith('/gh/') ||
      !/^https:\/\/github\.com\/sharkdp\/hexyl\/releases\/download\/v[0-9.]+\/hexyl-v[0-9.]+-[\w-]+\.zip$/.test(
        url,
      )
    ) {
      res.writeHead(400).end()
      return
    }
    try {
      if (hits.length === 1) {
        // A 200 response is not proof of integrity. This must not reach the installer.
        hits.push(url)
        res.writeHead(200, { 'content-type': 'application/zip' }).end('fixture: incorrect checksum')
        return
      }
      const response = await fetch(url, { signal: AbortSignal.timeout(35000) })
      if (!response.ok) throw Error(`GitHub ${response.status}`)
      const data = Buffer.from(await response.arrayBuffer())
      hits.push(url)
      res.writeHead(200, { 'content-type': 'application/zip', 'content-length': data.length })
      res.end(data)
    } catch (error) {
      console.error('Fixture could not fetch installer', error.message)
      res.writeHead(502).end()
    }
  })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  return { hits, base: `http://127.0.0.1:${server.address().port}/gh/`, close: () => server.close() }
}

export async function verifyWinGet({ invoke, run, snapshot, page, waitFor, screenshots, scoopId }) {
  assert.equal(process.env.RUNNER_ENVIRONMENT, 'github-hosted')
  assert.ok(snapshot.environment.tools.winget, 'Expected App Installer')
  const exe = snapshot.environment.tools.winget
  const manager = 'winget'
  // Export the actual configured index without adding or changing a system
  // source. A URL supplied by the client must never be a free-form probe.
  const sources = await invoke('manager_sources', { manager })
  const community = sources.find((item) => item.name.toLowerCase() === 'winget')
  assert.ok(community?.url.startsWith('https://'), 'Missing WinGet community index')
  const forged = { ...community, url: 'https://unexpected.invalid' }
  await assert.rejects(invoke('test_manager_source', { manager, source: forged }))
  const prefs = await invoke('settings')
  await assert.rejects(
    invoke('configure', { settings: { ...prefs, managerSources: { winget: forged } } }),
  )
  if (new URL(community.url).hostname === 'cdn.winget.microsoft.com') {
    const elapsed = await invoke('test_manager_source', { manager, source: community })
    assert.ok(elapsed >= 0)
    console.log('Verified the configured WinGet index with an HTTP header check', elapsed, 'ms')
  }
  assert.deepEqual(await invoke('settings'), prefs)
  await page.locator('.source-picker').filter({ hasText: community.url }).waitFor()
  await page
    .locator('.source-picker')
    .evaluate((el) => el.scrollIntoView({ block: 'center', behavior: 'instant' }))
  await page.screenshot({ path: join(screenshots, 'index-source.png'), animations: 'disabled' })
  await invoke('configure', { settings: { ...prefs, managerSources: { winget: community } } })
  const query = () => invoke('manager_inventory', { manager })
  const pkg = (list) => list.packages.find((p) => p.id === id)
  const [first, same] = await Promise.all([query(), query()])
  assert.equal(first.checkedAt, same.checkedAt, 'Concurrent readers should share a scan')
  console.log(
    'WinGet',
    first.version,
    first.packages.length,
    'community packages',
    first.ignored,
    'unresolved rows',
    first.warning,
  )
  assert.equal(pkg(first), undefined, 'Refusing to touch a preinstalled package')
  await assert.rejects(invoke('enqueue', { requests: [{ manager, kind: 'install', id }] }))
  await assert.rejects(invoke('manager_search', { manager, query: '--all' }))
  const result = await invoke('manager_search', { manager, query: id })
  assert.ok(pkg(result), JSON.stringify(result))
  const detail = await invoke('manager_details', { manager, id })
  assert.ok(detail.includes('https://github.com/sharkdp/hexyl/releases/download/'))
  console.log('Verified WinGet search and exact show', id, pkg(result).version)
  await invoke('configure', { settings: prefs })
  await assert.rejects(invoke('manager_details', { manager, id }))
  console.log('Verified source selection and clearing stale WinGet authorizations on reset')
  const proxy = await mirror()
  const verified = (task) => {
    assert.ok(task.logs.some((line) => line.includes('SHA-256 verified')))
    assert.ok(!task.logs.some((line) => /Downloading https:\/\/github\.com\//i.test(line)))
    assert.ok(!task.logs.some((line) => line.includes('GHProxy → WinGet')))
  }
  const button = (name) => page.getByRole('button', { name, exact: true })
  const action = (kind, label) =>
    run(kind, async () => {
      if (kind === 'hold') await button('软件包操作').click()
      await page
        .locator(kind === 'hold' ? '.popup' : '.package-inspector')
        .getByRole('button', { name: label, exact: true })
        .click({ timeout: 100000 })
      const dialog = page.getByRole('dialog')
      await dialog.waitFor()
      assert.ok((await dialog.innerText()).includes('--id sharkdp.hexyl --exact --source winget'))
      await dialog.getByRole('button', { name: '确认', exact: true }).click()
    })
  try {
    await page.getByRole('combobox', { name: '下载方式' }).selectOption('native')
    await waitFor(async () => (await invoke('settings')).backend === 'native', 'native downloads')
    const field = page.locator('#proxy-url')
    const before = await invoke('settings')
    await field.fill(proxy.base)
    await button('测试连接').click()
    await page.locator('.proxy-error').waitFor({ timeout: 22000 })
    assert.match(await page.locator('.proxy-error').textContent(), /Checksum mismatch/)
    assert.deepEqual(await invoke('settings'), before)
    await button('测试连接').click()
    await page.locator('.proxy-check').waitFor({ timeout: 22000 })
    assert.ok((await page.locator('.proxy-check').textContent()).includes('SHA-256'))
    assert.deepEqual(await invoke('settings'), before)
    console.log('GHProxy address test verified the checksum without changing preferences')
    const toggle = page.getByRole('switch', { name: '启用 GHProxy' })
    if (await toggle.isChecked()) await button('保存地址').click()
    else await toggle.click()
    await waitFor(async () => {
      const saved = await invoke('settings')
      return saved.ghproxyEnabled && saved.ghproxyUrl === proxy.base
    }, 'GHProxy preferences')
    await page
      .locator('.proxy-options')
      .evaluate((el) => el.scrollIntoView({ block: 'center', behavior: 'instant' }))
    await page.screenshot({ path: join(screenshots, 'ghproxy.png'), animations: 'disabled' })
    // Start with an older, non-executed portable so an upgrade is available.
    await exec(
      exe,
      [
        'install',
        ...exact,
        '--version',
        '0.15.0',
        '--no-upgrade',
        '--silent',
        '--accept-package-agreements',
        '--accept-source-agreements',
      ],
      { timeout: 120000 },
    )
    const older = await query()
    console.log('WinGet previous version', pkg(older), older.warning)
    assert.equal(pkg(older)?.version, '0.15.0')
    assert.ok(pkg(older).available)
    await page.locator('nav [data-page="packages"]').click()
    await page.keyboard.press('F5')
    await page.locator('.library-notice .spin').waitFor({ state: 'hidden', timeout: 100000 })
    await page.screenshot({ path: join(screenshots, 'unified-list.png'), animations: 'disabled' })
    const search = page.locator('#search')
    await search.fill(id)
    await button(id).click({ timeout: 100000 })
    await page.screenshot({ path: join(screenshots, 'package-detail.png'), animations: 'disabled' })
    await button('查看详情与许可').click()
    await page.locator('dialog pre').filter({ hasText: id }).waitFor({ timeout: 80000 })
    await page.keyboard.press('Escape')
    const upgradeLabel = `更新至 ${pkg(older).available}`
    await button(upgradeLabel).waitFor({ timeout: 100000 })
    const lock = await action('hold', '锁定版本')
    assert.ok(lock.logs.some((line) => line.includes('--blocking')))
    await button('解除锁定').waitFor({ timeout: 100000 })
    assert.ok((await button(id).innerText()).includes('已锁定'))
    assert.equal(await button(upgradeLabel).count(), 0)
    await action('unhold', '解除锁定')
    await button(upgradeLabel).waitFor({ timeout: 100000 })
    console.log('Verified WinGet blocking pin, exclusion and unpin in WebView2')
    const upgrade = await action('update', upgradeLabel)
    verified(upgrade)
    assert.equal(pkg(await query())?.version, pkg(result).version)
    await action('uninstall', '卸载')
    await button(id).waitFor({ state: 'hidden', timeout: 100000 })
    assert.equal(pkg(await query()), undefined)
    // Test WinGet using the real MDM directly, with no GitHub proxy. Return
    // to the window's settings before testing the corrupt mirror response.
    const cli = process.env.PILOT_MDM
    assert.ok(cli)
    const saved = await invoke('settings')
    const previousCli = (await invoke('catalog')).environment.mdm
    await invoke('configure', {
      settings: { ...saved, backend: 'mdm', mode: 'cli', cli, proxy: 'none', ghproxyEnabled: false },
    })
    await waitFor(async () => (await invoke('catalog')).environment.mdm === cli, 'WinGet MDM discovery')
    const hits = proxy.hits.length
    await invoke('manager_search', { manager, query: id })
    const direct = await run('install', () =>
      invoke('enqueue', { requests: [{ manager, kind: 'install', id }] }),
    )
    verified(direct)
    assert.equal(direct.downloads?.[0].state, 'verified')
    assert.equal(direct.downloads[0].viaProxy, false)
    assert.equal(direct.downloads[0].transport, 'MDM CLI')
    assert.ok(direct.logs.includes('Downloader · MDM CLI'))
    assert.ok(direct.logs.some((v) => v.includes('Direct (GHProxy off)')))
    assert.equal(proxy.hits.length, hits)
    assert.equal(pkg(await query())?.version, pkg(result).version)
    await run('uninstall', () => invoke('enqueue', { requests: [{ manager, kind: 'uninstall', id }] }))
    assert.equal(pkg(await query()), undefined)
    await invoke('configure', { settings: saved })
    await waitFor(
      async () => (await invoke('catalog')).environment.mdm === previousCli,
      'restore prior downloader',
    )
    console.log('Verified direct MDM transfer, SHA-256 and WinGet cache reuse with GHProxy off')
    await page.locator('nav [data-page="packages"]').click()
    await search.fill(id)
    await search.press('Enter')
    await button(id).click({ timeout: 80000 })
    const installed = await action('install', '安装')
    assert.ok(installed.logs.some((line) => line.includes('GHProxy → WinGet · Checksum mismatch')))
    assert.equal(installed.downloads?.[0].state, 'failed')
    assert.equal(installed.downloads[0].viaProxy, true)
    assert.ok(!installed.logs.some((line) => line.includes('SHA-256 verified')))
    console.log('Rejected bad GHProxy bytes and recovered through WinGet')
    assert.equal(pkg(await query())?.version, pkg(result).version)
    await button('卸载').waitFor({ timeout: 100000 })
    // Exercise one mixed, atomic confirmation and both native handlers.
    // Only the two disposable fixtures are checked, never any runner software.
    await page.locator('nav [data-page="packages"]').click()
    for (const key of [scoopId, id]) {
      await search.fill(key)
      const row = page.locator('.package-row').filter({ has: button(key) })
      await row.getByRole('checkbox').check({ timeout: 100000 })
    }
    await search.fill('')
    await run('uninstall', async () => {
      await button('批量卸载').click()
      const dialog = page.getByRole('dialog')
      await dialog.waitFor()
      await dialog.getByRole('button', { name: '查看执行命令' }).click()
      assert.deepEqual((await dialog.locator('code').allTextContents()).sort(), [
        'scoop uninstall pilot-fixture',
        'winget uninstall --id sharkdp.hexyl --exact --source winget --disable-interactivity',
      ])
      await page.screenshot({
        path: join(screenshots, 'mixed-confirmation.png'),
        animations: 'disabled',
      })
      await dialog.getByRole('button', { name: '确认', exact: true }).click()
    })
    const removed = await waitFor(
      async () =>
        (await invoke('tasks')).find(
          (job) =>
            job.request.manager === 'scoop' &&
            job.request.kind === 'uninstall' &&
            job.request.id === scoopId &&
            job.finished,
        ),
      'Scoop batch result',
    )
    assert.equal(removed.phase, 'succeeded', removed.error)
    assert.equal(pkg(await query()), undefined)
    console.log('Verified one mixed Scoop and WinGet batch in WebView2')
    assert.equal(proxy.hits.length, 2)
    console.log('Verified WinGet install, upgrade and uninstall with GHProxy checks')
    console.log('Verified WinGet and GHProxy controls in WebView2')
  } catch (error) {
    if (error.stdout || error.stderr) console.error(error.stdout, error.stderr)
    throw error
  } finally {
    proxy.close()
  }
}
