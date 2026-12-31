import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import type { Page } from '@playwright/test'
import { expect, test } from '@playwright/test'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const nav = (page: Page, name: string) =>
  page.locator('nav').getByRole('button', { name: new RegExp(`^${name}`) })
const search = (page: Page) => page.locator('#search')

test.beforeEach(async ({ page }) => {
  await page.goto('/')
  await expect(page.locator('.app')).toBeVisible()
  await expect(button(page, 'Microsoft.PowerToys')).toBeVisible()
})

test('offline preview is self contained, explicitly labelled, and renders local icons', async ({
  page,
}) => {
  const network: string[] = []
  page.on('request', (req) => {
    if (/^https?:/.test(req.url())) network.push(req.url())
  })
  await page.goto(pathToFileURL(resolve('artifacts/Scoop-Pilot-preview.html')).href)
  await expect(page.locator('.preview-flag')).toHaveText('交互预览')
  await expect(page.locator('.wordmark img')).toHaveJSProperty('complete', true)
  expect(
    await page.locator('.wordmark img').evaluate((img: HTMLImageElement) => img.naturalWidth),
  ).toBeGreaterThan(0)
  await button(page, 'main/git').click()
  await expect(page.locator('.package-head h2')).toHaveText('git')
  expect(network).toEqual([])
})

test('search, keyboard focus, selection, manifest, favorites and panel toggle', async ({ page }) => {
  await page.keyboard.press('Control+f')
  await expect(search(page)).toBeFocused()
  await search(page).fill('bucket:main is:update arch:64bit')
  await expect(page.locator('.package-row')).toHaveCount(3)
  await page.keyboard.press('Enter')
  await page.keyboard.press('ArrowDown')
  await expect(page.locator('.package-head h2')).toHaveText('git')
  await button(page, '收藏').click()
  await button(page, '查看清单').click()
  await expect(page.locator('dialog pre')).toContainText('git-scm.com')
  await page.keyboard.press('Escape')
  await expect(page.locator('dialog')).toHaveCount(0)
  await button(page, '仅收藏').click()
  await expect(page.locator('.package-row')).toHaveCount(1)
  await button(page, '详细信息面板').click()
  await expect(page.locator('.inspector')).toHaveCount(0)
  await button(page, '详细信息面板').click()
  await expect(page.locator('.inspector')).toBeVisible()
  await page.reload()
  await button(page, '仅收藏').click()
  await expect(page.locator('.package-row')).toHaveCount(1)
})

test('keyboard filters keep native select behavior and return focus on Escape', async ({ page }) => {
  const trigger = button(page, '筛选')
  await trigger.click()
  await expect(page.locator('.filter-menu')).toBeVisible()
  await page.keyboard.press('ArrowUp')
  const scope = page.getByRole('combobox', { name: '范围' })
  await expect(scope).toBeFocused()
  // Headless platforms use different native pickers. Check that the menu
  // passes the arrow through, then make the selection via the control.
  const allowed = await scope.evaluate((el) =>
    el.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }),
    ),
  )
  expect(allowed).toBe(true)
  await expect(scope).toBeFocused()
  await scope.selectOption('user')
  await expect(scope).toHaveValue('user')
  await expect(scope).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(page.locator('.popup')).toHaveCount(0)
  await expect(trigger).toBeFocused()
  await trigger.press('Enter')
  await page.keyboard.press('ArrowDown')
  await expect(button(page, '重置')).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.locator('.popup')).toHaveCount(0)
})

test('group, sort, select range, cancel confirmations and open context actions', async ({ page }) => {
  await page.getByRole('combobox', { name: '包管理器' }).selectOption('scoop')
  await button(page, '平铺列表').click()
  await expect(page.locator('.group-row')).toHaveCount(0)
  await button(page, '名称').click()
  await expect(page.locator('.app-name b').first()).toHaveText('zig')
  await button(page, '名称').click()
  await button(page, 'main/7zip').click()
  await button(page, 'main/bun').click({ modifiers: ['Shift'] })
  await expect(page.locator('.list-title')).toContainText('已选 3 项')
  await button(page, '批量卸载').click()
  await expect(page.locator('dialog code')).toHaveCount(3)
  await button(page, '取消').click()
  await button(page, '取消多选').click()
  await button(page, 'main/bun').click({ button: 'right' })
  await page.locator('.popup').getByText('锁定版本').click()
  await expect(page.locator('.package-inspector')).toContainText('已锁定')
  await button(page, '解除锁定').click()
  await expect(page.locator('.package-inspector')).toContainText('已安装')
})

test('updating all excludes held versions, cancellation and retry are scoped to one job', async ({
  page,
}) => {
  await nav(page, '更新').click()
  await page.getByRole('combobox', { name: '包管理器' }).selectOption('scoop')
  await button(page, '更新筛选结果 (4)').click()
  await expect(page.locator('dialog code')).toHaveCount(4)
  await expect(page.locator('dialog')).not.toContainText('nodejs18')
  await button(page, '确认').click()
  await nav(page, '任务').click()
  await expect(page.locator('.task-tile')).toHaveCount(4)
  await page.locator('.task-tile').first().click()
  await button(page, '取消任务').click()
  await expect(page.locator('.task-tile')).toHaveCount(3)
  await button(page, '全部').click()
  await expect(page.locator('.task-detail .phase')).toHaveText('已取消')
  await expect(page.locator('.task-tile .cancelled')).toHaveCount(1)
  await expect(page.locator('.task-tile .succeeded')).toHaveCount(3, { timeout: 12000 })
  await button(page, '重试').click()
  await expect(page.locator('.task-tile .succeeded')).toHaveCount(4, { timeout: 7000 })
  await expect(page.locator('.task-detail .phase')).toHaveText('已完成')
  await button(page, '清空已结束的任务记录').click()
  await expect(page.locator('.task-tile')).toHaveCount(0)
  await nav(page, '更新').click()
  await page.getByRole('combobox', { name: '包管理器' }).selectOption('scoop')
  await expect(page.locator('.package-row')).toHaveCount(2)
  await expect(page.locator('.update-all')).toHaveCount(0)
})

test('discover, install and remove a package, including live progress and task log', async ({
  page,
}) => {
  await page.keyboard.press('Control+2')
  await search(page).fill('blender')
  await button(page, 'extras/blender').click()
  await button(page, '安装').click()
  await button(page, '查看任务').first().click()
  await expect(page.locator('.download-progress progress')).toBeVisible()
  await expect(page.locator('.terminal')).toContainText('scoop install extras/blender')
  await expect(page.locator('.task-detail .phase')).toHaveText('已完成')
  await nav(page, '软件包').click()
  await search(page).fill('blender')
  await button(page, 'extras/blender').click()
  await button(page, '卸载').click()
  await expect(page.locator('dialog')).toContainText('scoop uninstall blender')
  await button(page, '确认').click()
  await expect(page.locator('.empty')).toContainText('没有匹配的软件包')
})

test('delete an exact cache file, then clear only obsolete files', async ({ page }) => {
  await nav(page, '缓存').click()
  await search(page).fill('git#')
  await expect(page.locator('.cache-row')).toHaveCount(3)
  await page.locator('.cache-row').first().locator('.tool').click()
  await expect(page.locator('dialog code')).toHaveCount(1)
  await button(page, '确认').click()
  await expect(page.locator('.cache-row')).toHaveCount(2)
  await search(page).fill('')
  await page.getByRole('button', { name: /旧版本 \(/ }).click()
  await expect(page.locator('.cache-row')).toHaveCount(3)
  await button(page, '清理旧缓存').click()
  await expect(page.locator('dialog code')).toHaveCount(3)
  await button(page, '确认').click()
  await expect(page.locator('.empty')).toContainText('没有可清理的旧缓存')
})

test('add trusted buckets, browse scoped manifests and confirm removal', async ({ page }) => {
  await nav(page, '软件源').click()
  await button(page, '添加软件源').click()
  await page.getByPlaceholder('extras').fill('newtools')
  const url = page.getByPlaceholder('https://github.com/owner/bucket.git')
  await url.fill('file:///bad')
  await expect(button(page, '下一步')).toBeDisabled()
  await url.fill('https://example.org/repo.git')
  await button(page, '下一步').click()
  await expect(page.locator('dialog')).toContainText('scoop bucket add newtools')
  await button(page, '确认').click()
  await page.locator('.bucket-entry').filter({ hasText: 'newtools' }).click()
  await button(page, '移除软件源').click()
  await button(page, '确认').click()
  await expect(page.locator('.source-group[data-manager=scoop] .bucket-entry')).toHaveCount(4)
  await expect(page.locator('.source-group')).toHaveCount(6)
  await page.locator('.bucket-entry').filter({ hasText: 'extras' }).click()
  await button(page, '浏览软件包').click()
  await expect(page.locator('.filter-clear')).toHaveText('extras')
  await expect(page.locator('.package-row .source-name').first()).toHaveText('extras')
})
test('theme and language persist and small windows retain working controls', async ({ page }) => {
  await nav(page, '设置').click()
  await button(page, '深色').click()
  await page.getByRole('combobox', { name: '界面语言' }).selectOption('en-US')
  await expect(page.locator('html')).toHaveAttribute('lang', 'en-US')
  await page.reload()
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await expect(nav(page, 'Packages')).toBeVisible()
  for (const [width, height] of [
    [1600, 1000],
    [1024, 640],
    [780, 560],
    [430, 760],
  ]) {
    await page.setViewportSize({ width, height })
    await expect(page.locator('.virtual-list')).toBeVisible()
    expect(await page.evaluate(() => document.body.scrollWidth <= window.innerWidth)).toBe(true)
    expect(
      await page.locator('.virtual-list').evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
    ).toBe(true)
  }
  await button(page, 'main/git').click()
  await button(page, 'Clear selection').click()
  await page.keyboard.press('F1')
  await expect(page.locator('dialog')).toContainText('Keyboard shortcuts')
})
test('import previews version changes and installs only selected local IDs', async ({ page }) => {
  await nav(page, '设置').click()
  const input = page.locator('input[type=file]')
  const choose = async (payload: string) => {
    const picker = page.waitForEvent('filechooser')
    await button(page, '导入 Scoopfile').click()
    await (await picker).setFiles({
      name: 'scoopfile.json',
      mimeType: 'application/json',
      buffer: Buffer.from(payload),
    })
  }
  await choose('invalid')
  await expect(page.getByRole('status')).toContainText('无法读取 Scoopfile')
  await choose(
    JSON.stringify({
      apps: [
        { Name: 'git', Source: 'main' },
        { Name: 'bat', Version: '1.0', Source: 'main' },
        { Name: 'blender', Source: 'extras' },
        { Name: 'foo', Source: 'http://bad' },
      ],
    }),
  )
  await expect(page.locator('.import-summary')).toContainText('可安装 2 项 · 跳过 2 项')
  await expect(page.locator('.import-entry').nth(1)).toContainText('1.0 →')
  await page.getByRole('checkbox', { name: '选择 extras/blender' }).uncheck()
  await button(page, '安装所选 (1)').click()
  await nav(page, '任务').click()
  await button(page, '全部').click()
  await expect(page.locator('.task-tile')).toHaveCount(1)
  await expect(page.locator('.task-tile')).toContainText('main/bat')
  await expect(page.locator('.task-detail .phase')).toHaveText('已完成')
  await expect(input).toHaveValue('')
  await nav(page, '软件包').click()
  await search(page).fill('bat')
  await expect(button(page, 'main/bat')).toBeVisible()
})
