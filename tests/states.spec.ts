import { expect, type Page, test } from '@playwright/test'

// Replace the data source at the test server boundary, keeping test-only
// fixtures and automation switches out of the packaged application.
async function fixture(page: Page, setup: string) {
  await page.route('**/src/lib/client.ts*', (route) =>
    route.fulfill({
      contentType: 'text/javascript',
      body: `import { previewClient } from '/src/preview/client.ts'
        export const native = false
        export const desktop = null
        export async function createClient(){
         const client=previewClient({demo:true,version:'0.2.0',mica:false})
         const catalog=await client.catalog()
         ${setup}
         return client
        }`,
    }),
  )
  await page.goto('/')
  await expect(page.locator('.app')).toBeVisible()
}

test('a missing installation presents a recovery path and refresh reconnects the catalog', async ({
  page,
}) => {
  await fixture(
    page,
    `
 let scanned=false
 const refresh=client.refresh
 client.refresh=async()=>{scanned=true;await refresh()}
 client.catalog=async()=>scanned?catalog:{...catalog,packages:[],buckets:[],environment:{...catalog.environment,scoop:null}}
 `,
  )
  await expect(page.locator('.onboarding')).toContainText('连接到 Scoop')
  await expect(page.locator('.onboarding')).toContainText('C:\\Users\\Pilot\\scoop')
  await expect(page.locator('.package-row')).toHaveCount(0)
  await page.keyboard.press('F5')
  await expect(page.getByRole('button', { name: 'main/git', exact: true })).toBeVisible()
  await expect(page.locator('.onboarding')).toHaveCount(0)
})
test('a failed task shows its log and can be retried without replaying its batch', async ({ page }) => {
  await fixture(
    page,
    `
 const jobs=client.tasks
 const fail={id:42,request:{kind:'update',id:'main/git'},phase:'failed',created:Date.now(),started:Date.now(),finished:Date.now(),progress:null,error:'Checksum mismatch',logs:['> scoop update git','Integrity check failed']}
 client.tasks=async()=>[...await jobs(),fail]
 `,
  )
  await page.keyboard.press('Control+4')
  await expect(page.locator('.task-detail .phase')).toHaveText('失败')
  await expect(page.locator('.task-detail .inline-alert')).toContainText('Checksum mismatch')
  await expect(page.locator('.terminal')).toContainText('Integrity check failed')
  await page.getByRole('button', { name: '失败', exact: true }).click()
  await page.locator('.task-tile').click()
  await page.getByRole('button', { name: '重试', exact: true }).click()
  await expect(page.locator('.task-tile')).toHaveCount(2)
  await expect(page.locator('.task-tile .succeeded')).toHaveCount(1)
  await expect(page.locator('.task-tile .failed')).toHaveCount(1)
  await expect(page.locator('.task-detail .phase')).toHaveText('已完成')
  await expect(page.locator('.task-detail .inline-alert')).toHaveCount(0)
})
test('slow preference writes preserve rapid edits and survive a reload', async ({ page }) => {
  await fixture(
    page,
    `
    const save = client.configure
    client.configure = async (next) => {
      await new Promise((resolve)=>setTimeout(resolve,220))
      return save(next)
    }
  `,
  )
  await page.keyboard.press('Control+7')
  await page.getByRole('button', { name: '深色', exact: true }).click()
  const overview = page.getByRole('switch', { name: '显示概览' })
  const panel = page.getByRole('switch', { name: '显示详情栏' })
  await overview.click()
  await panel.click()
  await expect(panel).toHaveAttribute('aria-checked', 'false')
  await expect(overview).toHaveAttribute('aria-checked', 'false')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await page.reload()
  await expect(page.locator('.app')).toBeVisible()
  await page.keyboard.press('Control+7')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await expect(panel).toHaveAttribute('aria-checked', 'false')
  await expect(overview).toHaveAttribute('aria-checked', 'false')
})
test('a 12,000 item catalog retains bounded DOM size, search, and keyboard navigation', async ({
  page,
}) => {
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  await fixture(
    page,
    `
 const base=catalog.packages.find(p=>p.id==='main/bat')
 catalog.packages=Array.from({length:12000},(_,i)=>{
  const name=i===0?'constructor':'tool-'+String(i).padStart(5,'0')
  return {...base,name,id:'main/'+name}
 })
 client.catalog=async()=>catalog
 `,
  )
  await page.keyboard.press('Control+2')
  await expect(page.locator('.list-title')).toContainText(/12,?000/)
  expect(await page.locator('.package-row').count()).toBeLessThan(50)
  await page.locator('.virtual-list').focus()
  await page.keyboard.press('End')
  await expect(page.locator('.package-head h2')).toHaveText('tool-11999')
  await expect(page.getByRole('button', { name: 'main/tool-11999', exact: true })).toBeInViewport()
  await page.locator('#search').fill('main/tool-00888')
  await expect(page.locator('.package-row')).toHaveCount(1)
  await page.locator('#search').press('Enter')
  await page.keyboard.press('ArrowDown')
  await expect(page.locator('.package-head h2')).toHaveText('tool-00888')
  expect(errors).toEqual([])
})
test('same package name in two buckets requires an explicit choice before installing', async ({
  page,
}) => {
  await fixture(
    page,
    `
 const base=catalog.packages.find(p=>p.id==='main/bat')
 catalog.packages=['extras','main'].map(bucket=>({...base,name:'flux',bucket,id:bucket+'/flux'}))
 client.catalog=async()=>catalog
 `,
  )
  await page.keyboard.press('Control+2')
  await page.getByRole('checkbox', { name: '全选可见软件包' }).check()
  await page.getByRole('button', { name: '安装 2', exact: true }).click()
  await expect(page.getByRole('status')).toContainText('flux 存在同名软件包')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.keyboard.press('Control+4')
  await expect(page.locator('.task-tile')).toHaveCount(0)
})
