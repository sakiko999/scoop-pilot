import { expect, type Page, test } from '@playwright/test'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const open = async (page: Page) => {
  await page.goto('/')
  await button(page, 'WinGet').click()
  await expect(button(page, 'Microsoft.PowerToys')).toBeVisible()
}

test('WinGet inventory, local filtering, explicit online search, details, install and uninstall', async ({
  page,
}) => {
  await open(page)
  const field = page.locator('#search')
  await field.fill('github')
  await expect(button(page, 'GitHub.cli')).toBeVisible()
  await expect(button(page, 'GitHub.GitHubDesktop')).toHaveCount(0)
  await field.press('Enter')
  await button(page, 'GitHub.GitHubDesktop').click()
  await button(page, '查看详情与许可').click()
  await expect(page.getByRole('dialog')).toContainText('winget show --id GitHub.GitHubDesktop')
  await page.keyboard.press('Escape')
  await button(page, '安装').click()
  await expect(page.getByRole('dialog')).toContainText(
    'winget install --id GitHub.GitHubDesktop --exact --source winget',
  )
  await button(page, '确认').click()
  await expect(button(page, '卸载')).toBeEnabled()
  await expect(page.locator('.wing-panel')).toContainText('3.5.5')
  await button(page, '卸载').click()
  await expect(page.getByRole('dialog')).toContainText('winget uninstall --id GitHub.GitHubDesktop')
  await button(page, '确认').click()
  await expect(button(page, '安装')).toBeEnabled()
  await page.keyboard.press('Control+4')
  await expect(page.locator('.terminal')).toContainText('winget uninstall --id GitHub.GitHubDesktop')
  await page.keyboard.press('Control+9')
  await expect(button(page, 'Microsoft.PowerToys')).toBeVisible()
})

test('batch upgrades apply only to checked WinGet IDs, remain independent of Scoop, and support keyboard selection', async ({
  page,
}) => {
  await page.goto('/')
  const before = await button(page, 'extras/vscode').textContent()
  await button(page, 'WinGet').click()
  await button(page, '可升级 3').click()
  await expect(page.locator('button.wing-cols')).toHaveCount(3)
  await page.locator('.virtual-list').focus()
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Space')
  await page.keyboard.press('End')
  await page.keyboard.press('Space')
  await button(page, '升级所选 (2)').click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.locator('.confirm-list code')).toHaveCount(2)
  await expect(dialog).toContainText('Microsoft.PowerToys')
  await expect(dialog).toContainText('Microsoft.VisualStudioCode')
  await expect(dialog).not.toContainText('Mozilla.Firefox')
  await button(page, '确认').click()
  await expect(page.locator('button.wing-cols')).toHaveCount(1, { timeout: 12000 })
  await expect(button(page, 'Mozilla.Firefox')).toBeVisible()
  await page.keyboard.press('Control+1')
  expect(await button(page, 'extras/vscode').textContent()).toEqual(before)
})

test('GHProxy defaults to off and persists a validated custom prefix independently of MDM', async ({
  page,
}) => {
  await open(page)
  await page.locator('.wing-mirror').click()
  const toggle = page.getByRole('switch', { name: '启用 GHProxy' })
  const input = page.getByLabel('加速地址前缀')
  await expect(input).toBeInViewport()
  await expect(toggle).not.toBeChecked()
  await input.fill('https://user:pass@proxy.local')
  await toggle.click()
  await expect(toggle).not.toBeChecked()
  await expect(button(page, '保存地址')).toBeDisabled()
  await expect(button(page, '测试连接')).toBeDisabled()
  await expect(page.locator('.proxy-error')).toBeVisible()
  await input.fill('https://example.org/gh')
  await button(page, '测试连接').click()
  await expect(page.locator('.proxy-check')).toContainText('预览模式不会联网')
  await expect(toggle).not.toBeChecked()
  await toggle.click()
  await expect(toggle).toBeChecked()
  await expect(input).toHaveValue('https://example.org/gh/')
  await page.getByRole('combobox', { name: '下载方式' }).selectOption('scoop')
  await expect(toggle).toBeChecked()
  await page.reload()
  await button(page, 'WinGet').click()
  await expect(page.locator('.wing-mirror')).toContainText('已开启')
  await page.locator('.wing-mirror').click()
  await expect(input).toHaveValue('https://example.org/gh/')
  await toggle.click()
  await expect(toggle).not.toBeChecked()
  await page.reload()
  await button(page, '设置').click()
  await expect(toggle).not.toBeChecked()
  await expect(input).toHaveValue('https://example.org/gh/')
})

test('Scoop discovery can hand off a missing query to WinGet and source sync is scoped', async ({
  page,
}) => {
  await page.goto('/')
  await button(page, '发现').click()
  await page.locator('#search').fill('sharkdp.hexyl')
  await button(page, '在 WinGet 搜索').click()
  await expect(button(page, 'sharkdp.hexyl')).toBeVisible()
  await button(page, '更新 WinGet 源').click()
  await page.keyboard.press('Control+4')
  await expect(page.locator('.terminal')).toContainText('winget source update --name winget')
})

test('blocking a WinGet upgrade excludes it everywhere until the pin is explicitly removed', async ({
  page,
}) => {
  await open(page)
  const id = 'Microsoft.PowerToys'
  await button(page, id).click()
  await button(page, '锁定版本').click()
  const confirm = page.getByRole('dialog')
  await expect(confirm).toContainText(
    'winget pin add --id Microsoft.PowerToys --exact --source winget --disable-interactivity --blocking',
  )
  await button(page, '确认').click()
  await expect(button(page, id)).toContainText('已锁定')
  await expect(page.locator('.wing-panel')).toContainText('Blocking')
  await expect(button(page, '升级')).toHaveCount(0)
  await page.locator('.wing-batch').click()
  await expect(confirm.locator('.confirm-list code')).toHaveCount(2)
  await expect(confirm).not.toContainText(id)
  await page.keyboard.press('Escape')
  const q = page.locator('#search')
  await q.fill(id)
  await q.press('Enter')
  await button(page, id).click()
  await expect(button(page, '升级')).toHaveCount(0)
  await button(page, '解除锁定').click()
  await expect(confirm).toContainText('winget pin remove --id Microsoft.PowerToys')
  await button(page, '确认').click()
  await expect(button(page, '升级')).toBeEnabled()
  await expect(page.locator('.wing-panel')).toContainText('0.98.0')
})
