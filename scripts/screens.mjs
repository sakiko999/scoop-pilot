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
      'discover',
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
    await page.keyboard.press('Control+9')
    await page.getByRole('button', { name: 'Microsoft.PowerToys', exact: true }).click()
    await capture('winget', 1320, 840, 'light')
    await capture('winget-laptop', 1060, 700, 'dark')
    await capture('winget-narrow', 780, 560, 'dark')
    await page.locator('.wing-mirror').click()
    await page.locator('#proxy-url').waitFor()
    await capture('ghproxy', 1100, 700, 'light')
    await page.getByRole('combobox', { name: '界面语言' }).selectOption('en-US')
    await page.keyboard.press('Control+9')
    await page.getByRole('button', { name: 'Microsoft.PowerToys', exact: true }).click()
    await capture('winget-en', 780, 560, 'light')
    await page.locator('#search').fill('GitHub')
    await page.locator('#search').press('Enter')
    await page.getByRole('button', { name: 'GitHub.GitHubDesktop', exact: true }).click()
    await capture('winget-search', 1024, 720, 'dark')
  }
} finally {
  await browser.close()
}
