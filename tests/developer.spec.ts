import { expect, type Page, test } from '@playwright/test'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const row = (page: Page, id: string, manager: string) =>
  page
    .locator('.package-row')
    .filter({ has: button(page, id) })
    .filter({ has: page.locator(`[data-manager="${manager}"]`) })
const search = (page: Page) => page.locator('#search')
const inspector = (page: Page) => page.locator('.package-inspector')
test.beforeEach(async ({ page }) => {
  await page.goto('/')
  await expect(page.locator('.list-title h2')).toContainText('58')
})

test('same name, three roots, independent favorites and uninstall', async ({ page }) => {
  await search(page).fill('ecosystem:npm typescript')
  const packages = page.locator('.package-row')
  await expect(packages).toHaveCount(3)
  await row(page, 'typescript', 'pnpm').locator('.row-hit').click()
  const pnpmCheck = row(page, 'typescript', 'pnpm').getByRole('checkbox')
  await expect(pnpmCheck).not.toBeChecked()
  await pnpmCheck.check()
  await expect(pnpmCheck).toBeChecked()
  await expect(inspector(page)).toContainText('pnpm\\global\\v11\\e81e-0001-0\\node_modules\\typescript')
  await button(page, '收藏').click()
  await button(page, '仅收藏').click()
  await expect(packages).toHaveCount(1)
  await button(page, '仅收藏').click()
  await expect(packages).toHaveCount(3)
  await page.locator('.target-switch button').filter({ hasText: /^npm/ }).click()
  await expect(inspector(page)).toContainText('Roaming\\npm\\node_modules\\typescript')
  await expect(row(page, 'typescript', 'pnpm').getByRole('checkbox')).not.toBeChecked()
  await button(page, '卸载').click()
  await expect(page.locator('dialog code')).toHaveText('npm uninstall --global typescript')
  await expect(page.locator('dialog .review-path')).toContainText(
    'Roaming\\npm\\node_modules\\typescript',
  )
  await button(page, '确认').click()
  await expect(packages).toHaveCount(2)
  await expect(row(page, 'typescript', 'pnpm')).toContainText('6.0.2')
  await expect(row(page, 'typescript', 'bun')).toContainText('5.8.3')
  await page.keyboard.press('Control+4')
  await expect(page.locator('.task-tile')).toHaveCount(0)
  await button(page, '全部').click()
  await expect(page.locator('.terminal')).toContainText('npm uninstall --global typescript')
})

test('discover once, choose Bun explicitly, leave npm and pnpm untouched', async ({ page }) => {
  await page.keyboard.press('Control+2')
  await search(page).fill('ecosystem:npm http-server')
  await search(page).press('Enter')
  await expect(page.locator('.package-row')).toHaveCount(1)
  await button(page, 'http-server').click()
  await expect(page.locator('.target-switch button')).toHaveCount(3)
  await page.locator('.target-switch button').filter({ hasText: 'Bun' }).click()
  await expect(inspector(page)).toContainText('.bun\\install\\global\\node_modules')
  await button(page, '安装').click()
  await expect(page.locator('dialog code')).toHaveText('bun add --global http-server@14.1.1')
  await expect(page.locator('dialog')).toContainText('.bun\\install\\global')
  await button(page, '确认').click()
  await expect(button(page, '卸载')).toBeVisible()
  await expect(page.locator('.target-switch button b')).toHaveText(['npm', 'pnpm', 'Bun'])
  await page.keyboard.press('Control+1')
  await search(page).fill('http-server')
  await expect(page.locator('.package-row')).toHaveCount(1)
  await expect(row(page, 'http-server', 'bun')).toContainText('14.1.1')
})

test('manual registry checks and an exact three-manager batch', async ({ page }) => {
  await page.keyboard.press('Control+3')
  await expect(button(page, '全部更新 (7)')).toBeVisible()
  await button(page, '检查更新').click()
  await expect(button(page, '全部更新 (11)')).toBeVisible()
  for (const [id, manager] of [
    ['typescript', 'npm'],
    ['typescript', 'bun'],
    ['cargo-edit', 'cargo'],
  ]) {
    await row(page, id, manager).getByRole('checkbox').check()
  }
  await button(page, '更新 3').click()
  await expect(page.locator('dialog .review-path')).toHaveCount(3)
  await button(page, '查看执行命令').click()
  expect((await page.locator('dialog code').allTextContents()).sort()).toEqual([
    'bun add --global typescript@6.0.2',
    'cargo install cargo-edit --version 0.13.9',
    'npm install --global typescript@6.0.2',
  ])
  await button(page, '确认').click()
  await page.keyboard.press('Control+4')
  await expect(button(page, '进行中')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('.task-tile')).toHaveCount(3)
  await expect(page.locator('.task-tile')).toHaveCount(0, { timeout: 15000 })
  await button(page, '全部').click()
  await expect(page.locator('.task-tile .succeeded')).toHaveCount(3)
})

test('manager source sections collapse independently and settings show roots and bins', async ({
  page,
}) => {
  await page.keyboard.press('Control+5')
  const group = (id: string) => page.locator(`.source-group[data-manager="${id}"]`)
  await group('scoop').locator('.group-row').click()
  await expect(group('scoop').locator('.bucket-entry')).toHaveCount(0)
  await group('npm').locator('.group-row').click()
  await expect(group('npm').locator('.bucket-entry')).toHaveCount(0)
  await expect(group('winget').locator('.bucket-entry')).toHaveCount(1)
  await group('pnpm').locator('.bucket-entry').click()
  await button(page, '浏览软件包').click()
  await expect(page.locator('.filter-clear')).toHaveText('pnpm')
  await expect(page.locator('.package-row')).toHaveCount(2)
  await page.keyboard.press('Control+7')
  await expect(page.locator('.manager-settings .installation-paths')).toHaveCount(4)
  await expect(page.locator('.manager-settings')).toContainText('.cargo\\bin')
  await expect(page.locator('.manager-settings')).toContainText('pnpm\\global\\v11')
  await expect(page.locator('.manager-settings')).toContainText('.bun\\bin')
})
