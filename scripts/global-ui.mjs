// Exercise the packaged application through its actual controls. Only the
// loopback registry and temporary global directories belong to this test.
import assert from 'node:assert/strict'
import { existsSync, realpathSync, writeFileSync } from 'node:fs'
import { basename, dirname, isAbsolute, join, relative } from 'node:path'

export async function verifyGlobals({ invoke, run, page, waitFor, screenshots }) {
  assert.equal(process.env.RUNNER_ENVIRONMENT, 'github-hosted')
  const home = realpathSync.native(process.env.PILOT_TEST_GLOBALS)
  assert.ok(basename(home).startsWith('pilot-tools-'))
  function assertIsolated(path) {
    assert.ok(isAbsolute(path))
    let parent = path
    while (!existsSync(parent) && parent !== dirname(parent)) parent = dirname(parent)
    const suffix = relative(home, realpathSync.native(parent))
    assert.ok(!isAbsolute(suffix) && !suffix.startsWith('..'), `Unexpected global directory ${path}`)
  }
  const js = '@pilot-test/sample'
  const crate = 'pilot-test-tool'
  const managers = ['npm', 'pnpm', 'bun', 'cargo']
  const name = (manager) => (manager === 'cargo' ? crate : js)
  const inventory = (manager) => invoke('manager_inventory', { manager })
  const button = (value) => page.getByRole('button', { name: value, exact: true })
  const go = (value) => page.locator(`nav [data-page="${value}"]`).click()
  const row = (manager) =>
    page
      .locator('.package-row')
      .filter({ has: button(name(manager)) })
      .filter({ has: page.locator(`[data-manager="${manager}"]`) })
  const search = page.locator('#search')
  const locate = async (query, id) => {
    await search.fill(query)
    await search.press('Enter')
    await button(id).click({ timeout: 45000 })
  }
  const shot = (file) =>
    page.screenshot({ path: join(screenshots, `${file}.png`), animations: 'disabled' })
  const labels = { npm: 'npm', pnpm: 'pnpm', bun: 'Bun', cargo: 'Cargo' }
  const instances = new Map()
  for (const manager of managers) {
    const toggle = page.getByRole('switch', { name: `启用 ${labels[manager]}`, exact: true })
    assert.equal(await toggle.isChecked(), false)
    await toggle.click()
    await waitFor(
      async () => !(await invoke('settings')).disabledManagers.includes(manager),
      `enable ${manager}`,
    )
    const { instance, packages } = await inventory(manager)
    assertIsolated(instance.root)
    assertIsolated(instance.bin)
    assert.equal(packages.length, 0)
    instances.set(manager, instance)
  }
  assert.equal(new Set([...instances.values()].map((v) => v.key)).size, 4)
  assert.equal(
    realpathSync.native(instances.get('cargo').root),
    realpathSync.native(process.env.CARGO_INSTALL_ROOT),
    'CARGO_INSTALL_ROOT must override the root in the included profile',
  )
  await page.locator('.manager-settings .installation-paths').nth(3).waitFor()
  await shot('global-directories')

  const install = async (manager) => {
    const instance = instances.get(manager)
    const task = await run(
      'install',
      async () => {
        await page
          .locator('.package-inspector')
          .getByRole('button', { name: '安装', exact: true })
          .click()
        await page.locator('dialog .review-path').waitFor()
        assert.equal(await page.locator('dialog .review-path').textContent(), instance.root)
        assert.ok((await page.locator('dialog code').innerText()).startsWith(`${manager} `))
        await button('确认').click()
      },
      manager,
    )
    assert.equal(task.request.instance, instance.key)
    assert.equal(task.request.id, name(manager))
    assert.equal(task.request.targetVersion, '1.0.0')
    await button('卸载').waitFor({ timeout: 45000 })
  }
  await go('packages')
  await locate(`ecosystem:npm ${js}`, js)
  const targets = page.locator('.target-switch button')
  await targets.nth(2).waitFor({ timeout: 45000 })
  assert.equal(await page.locator('.package-row').count(), 1)
  for (const manager of ['bun', 'npm', 'pnpm']) {
    const target = targets.filter({ has: page.getByText(labels[manager], { exact: true }) })
    await target.click()
    if (manager === 'pnpm') await shot('global-targets')
    await install(manager)
    await target.filter({ hasText: '1.0.0' }).waitFor()
    assert.deepEqual(await page.locator('.target-switch button b').allTextContents(), [
      'npm',
      'pnpm',
      'Bun',
    ])
  }
  await locate(`manager:cargo ${crate}`, crate)
  await install('cargo')
  console.log(
    'Verified one discovery row, three independent install targets and a Cargo crate in WebView2',
  )

  writeFileSync(join(home, 'upgrade'), '2')
  await button('可更新').click()
  await search.fill('pilot-test')
  await button('检查更新').click({ timeout: 45000 })
  for (const manager of managers) {
    const entry = row(manager)
    await entry.getByRole('checkbox').check({ timeout: 60000 })
    assert.ok((await entry.innerText()).includes('2.0.0'))
  }
  await button('更新 4').click()
  await page.locator('dialog .review-path').nth(3).waitFor()
  await shot('global-batch')
  await button('查看执行命令').click()
  assert.deepEqual((await page.locator('dialog code').allTextContents()).sort(), [
    `bun add --global ${js}@2.0.0`,
    `cargo install ${crate} --version 2.0.0`,
    `npm install --global ${js}@2.0.0`,
    `pnpm add --global ${js}@2.0.0`,
  ])
  await button('确认').click()
  await waitFor(
    async () => {
      const jobs = (await invoke('tasks')).filter(
        (t) => t.request.kind === 'update' && instances.has(t.request.manager),
      )
      for (const job of jobs) {
        assert.equal(job.request.instance, instances.get(job.request.manager).key)
        if (job.finished) assert.equal(job.phase, 'succeeded', job.error)
      }
      return jobs.length === 4 && jobs.every((job) => job.finished)
    },
    'four-manager update',
    150000,
  )

  await go('packages')
  await search.fill('pilot-test')
  for (const manager of managers)
    await row(manager).filter({ hasText: '2.0.0' }).waitFor({ timeout: 45000 })
  await row('npm').locator('.row-hit').click()
  await run(
    'uninstall',
    async () => {
      await button('卸载').click()
      assert.equal(await page.locator('dialog code').innerText(), `npm uninstall --global ${js}`)
      await button('确认').click()
    },
    'npm',
  )
  await row('npm').waitFor({ state: 'hidden', timeout: 45000 })
  assert.equal(await page.locator('.package-row').count(), 3)
  for (const manager of managers) {
    const { packages } = await inventory(manager)
    assert.deepEqual(
      packages.map((p) => [p.id, p.version]),
      manager === 'npm' ? [] : [[name(manager), '2.0.0']],
    )
  }
  console.log('Verified four-manager batch and npm-only removal in WebView2')
}
