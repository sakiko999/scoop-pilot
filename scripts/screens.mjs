import { mkdir } from 'node:fs/promises'
import { chromium } from 'playwright'

const browser = await chromium.launch()
const directory = 'artifacts/screens'
await mkdir(directory, { recursive: true })
try {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, colorScheme: 'light' })
  page.on('pageerror', (error) => console.error(error))
  page.on('console', (message) => {
    if (['error', 'warning'].includes(message.type())) console.error(message.text().slice(0, 600))
  })
  await page.goto(process.env.PILOT_URL ?? 'http://127.0.0.1:1420/', { waitUntil: 'networkidle' })
  const capture = async (name, width, height, theme = 'light') => {
    await page.setViewportSize({ width, height })
    await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
    await page.mouse.move(0, 0)
    await page.waitForTimeout(220)
    await page.screenshot({ path: `${directory}/${name}.png` })
  }
  await capture('light', 1440, 900)
  if (!(await page.locator('.app').count())) throw Error('Could not load the application')
  await capture('dark', 1600, 1000, 'dark')
  await page.getByRole('button', { name: 'main/git', exact: true }).click()
  await capture('selected', 1320, 840)
  await capture('narrow', 780, 560, 'dark')
  await capture('laptop', 1100, 700, 'dark')
  if (process.argv.includes('--all')) {
    for (const [key, name] of [
      'catalog',
      'updates',
      'tasks',
      'buckets',
      'cache',
      'preferences',
      'about',
    ].entries()) {
      await page.keyboard.press(`Control+${key + 2}`)
      await capture(name, 1280, 800, key % 2 ? 'dark' : 'light')
    }
    await page.keyboard.press('Control+1')
    await page.getByRole('button', { name: 'Microsoft.PowerToys', exact: true }).click()
    await capture('managed', 1320, 840, 'light')
    await capture('managed-laptop', 1060, 700, 'dark')
    await capture('managed-narrow', 780, 560, 'dark')
    await page.keyboard.press('Escape')
    await page.locator('.update-all').click()
    await capture('mixed', 1320, 840, 'light')
    await page.keyboard.press('Escape')
    await page.locator('footer').getByText('GHProxy').click()
    await page.locator('#proxy-url').waitFor()
    await capture('ghproxy', 1100, 700, 'light')
    await page.locator('#package-managers').scrollIntoViewIfNeeded()
    await capture('managers', 1100, 740, 'dark')
    await page.keyboard.press('Control+2')
    await page.locator('#search').fill('ecosystem:npm typescript')
    await page.locator('#search').press('Enter')
    await page.getByRole('button', { name: 'typescript', exact: true }).click()
    await page.locator('.target-switch button').filter({ hasText: 'pnpm' }).click()
    await capture('targets', 1260, 820, 'light')
    await capture('targets-narrow', 780, 560, 'dark')
    await page.locator('#search').clear()
    await page.keyboard.press('Control+3')
    await page.getByRole('button', { name: '检查更新', exact: true }).click()
    await capture('tools-updates', 1160, 750, 'dark')
    await capture('tools-narrow', 780, 560, 'light')
    await page.keyboard.press('Control+2')
    await page.locator('#search').fill('GitHub')
    await page.locator('#search').press('Enter')
    await page.getByRole('button', { name: 'GitHub.GitHubDesktop', exact: true }).click()
    await capture('discovery', 1320, 840, 'dark')
    await page.keyboard.press('Control+j')
    await capture('downloads-empty', 1140, 720)
    await page.keyboard.press('Control+2')
    await page.locator('#search').fill('blender')
    await page.getByRole('button', { name: 'extras/blender', exact: true }).click()
    await page.getByRole('button', { name: '安装', exact: true }).click()
    await page.keyboard.press('Control+j')
    await page.locator('.speed-line').waitFor()
    await page.waitForTimeout(450)
    await capture('live', 1280, 800)
    await page.locator('.transfer-detail .verified').waitFor()
    await page.locator('.toast').waitFor({ state: 'hidden' })
    await capture('downloads', 1280, 800)
    await capture('downloads-narrow', 780, 560, 'dark')
    await capture('downloads-mobile', 430, 760)

    await page.keyboard.press('Control+7')
    await page.getByRole('combobox', { name: '界面语言' }).selectOption('en-US')
    await page.keyboard.press('Control+3')
    await page.getByRole('button', { name: 'Microsoft.PowerToys', exact: true }).click()
    await capture('managed-en', 780, 560, 'light')
  }
} finally {
  await browser.close()
}
