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
         // Legacy two-manager scenarios explicitly opt out of the developer tools.
         const {scoop,winget}=catalog.environment.tools
         catalog.environment.tools={scoop,winget}
         client.catalog=async()=>structuredClone(catalog)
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
 client.catalog=async()=>scanned?catalog:{...catalog,packages:[],buckets:[],environment:{...catalog.environment,tools:{}}}
 `,
  )
  await expect(page.locator('.onboarding')).toContainText('连接包管理器')
  await expect(page.locator('.onboarding')).toContainText('Scoop 安装指南')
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
 const fail={id:42,request:{manager:'scoop',kind:'update',id:'main/git'},phase:'failed',created:Date.now(),started:Date.now(),finished:Date.now(),progress:null,error:'Checksum mismatch',logs:['> scoop update git','Integrity check failed']}
 client.tasks=async()=>[...await jobs(),fail]
 `,
  )
  await page.keyboard.press('Control+4')
  await expect(page.locator('.task-tile')).toHaveCount(0)
  await page.getByRole('button', { name: '失败', exact: true }).click()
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
test('task queue and log fill the window without long output pushing controls out', async ({ page }) => {
  await fixture(
    page,
    `
    const record = (id,long) => ({
      id,request:{manager:'scoop',kind:'install',id:long?'extras/'+'long-name-'.repeat(13):'main/git'},phase:'succeeded',
      created:Date.now(),started:Date.now(),finished:Date.now(),progress:null,error:null,
      logs:long?Array.from({length:120},(_,i)=>String(i)+'x'.repeat(170)):['Done']
    })
    client.tasks=async()=>[record(3,false),record(2,true),record(1,false)]
  `,
  )
  await page.keyboard.press('Control+4')
  await page.getByRole('button', { name: '全部', exact: true }).click()
  const jobs = page.locator('.task-tile')
  const terminal = page.locator('.terminal')
  await expect(terminal).toHaveText('Done')
  for (const [width, height] of [
    [1440, 900],
    [1024, 720],
    [780, 560],
    [430, 760],
  ]) {
    await page.setViewportSize({ width, height })
    await jobs.first().click()
    const geometry = await page.locator('.tasks-workspace').evaluate((el) => {
      const box = el.getBoundingClientRect()
      const queue = el.querySelector('.task-queue')?.getBoundingClientRect()
      const detail = el.querySelector('.task-detail')?.getBoundingClientRect()
      if (!queue || !detail) throw Error('Expected a task queue with details')
      return { missing: Math.abs(box.right - detail.right), stacked: detail.top >= queue.bottom - 1 }
    })
    expect(geometry.missing).toBeLessThanOrEqual(2)
    expect(geometry.stacked).toBe(width < 780)
    const compact = await terminal.boundingBox()
    await jobs.nth(1).click()
    await expect(terminal).toContainText('119xxx')
    const expanded = await terminal.boundingBox()
    expect(expanded?.width).toEqual(compact?.width)
    expect(
      await terminal.evaluate(
        (el) => el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight > el.clientHeight,
      ),
    ).toBe(true)
    await expect(page.getByRole('button', { name: '复制日志', exact: true })).toBeInViewport()
    await terminal.evaluate((el) => {
      el.scrollTop = 0
    })
    const latest = page.getByRole('button', { name: '回到最新输出' })
    await expect(latest).toBeVisible()
    await latest.click()
    await expect(latest).toHaveCount(0)
    expect(
      await terminal.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight),
    ).toBeLessThan(2)
  }
})
test('live output respects manual scrolling and resumes after jumping to the latest line', async ({
  page,
}) => {
  await fixture(
    page,
    `
    const task={id:17,request:{manager:'scoop',kind:'update',id:'main/git'},phase:'running',created:Date.now(),started:Date.now(),finished:null,progress:null,error:null,
      logs:Array.from({length:90},(_,i)=>'line'+i)}
    client.tasks=async()=>[structuredClone(task)]
    client.subscribe=async(notify)=>{
      const append=()=>{task.logs.push('line'+task.logs.length);notify('tasks')}
      window.addEventListener('append-line',append)
      return ()=>window.removeEventListener('append-line',append)
    }
  `,
  )
  await page.keyboard.press('Control+4')
  const terminal = page.locator('.terminal')
  const append = () =>
    page.evaluate(() => {
      window.dispatchEvent(new Event('append-line'))
    })
  const bottom = () => terminal.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight)
  await expect(terminal).toContainText('line89')
  await expect.poll(bottom).toBeLessThan(2)
  await terminal.evaluate((el) => {
    el.scrollTop = 100
  })
  const latest = page.getByRole('button', { name: '回到最新输出' })
  await expect(latest).toBeVisible()
  await append()
  await expect(terminal).toContainText('line90')
  expect(await terminal.evaluate((el) => el.scrollTop)).toBeCloseTo(100, 0)
  await latest.click()
  await append()
  await expect(terminal).toContainText('line91')
  await expect.poll(bottom).toBeLessThan(2)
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
  const compact = page.getByRole('switch', { name: '紧凑行高' })
  const panel = page.getByRole('switch', { name: '显示详情栏' })
  await compact.click()
  await panel.click()
  await expect(panel).toHaveAttribute('aria-checked', 'false')
  await expect(compact).toHaveAttribute('aria-checked', 'true')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await page.reload()
  await expect(page.locator('.app')).toBeVisible()
  await page.keyboard.press('Control+7')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await expect(panel).toHaveAttribute('aria-checked', 'false')
  await expect(compact).toHaveAttribute('aria-checked', 'true')
})
test('a 12,000 item catalog retains bounded DOM size, search, and keyboard navigation', async ({
  page,
}) => {
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  await fixture(
    page,
    `
 delete catalog.environment.tools.winget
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
 delete catalog.environment.tools.winget
 const base=catalog.packages.find(p=>p.id==='main/bat')
 catalog.packages=['extras','main'].map(bucket=>({...base,name:'flux',bucket,id:bucket+'/flux'}))
 client.catalog=async()=>catalog
 `,
  )
  await page.keyboard.press('Control+2')
  await page.getByRole('checkbox', { name: '全选可见软件包' }).check()
  await page.getByRole('button', { name: '安装 2', exact: true }).click()
  await expect(page.getByRole('status')).toContainText('flux 的安装位置重复')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.keyboard.press('Control+4')
  await expect(page.locator('.task-tile')).toHaveCount(0)
})

test('aliases of one global root warn before a change and reject a duplicate batch', async ({
  page,
}) => {
  await fixture(
    page,
    `
    catalog.environment.tools = {npm:'npm.cmd', bun:'bun.exe'}
    const npm = (await client.inventory('npm')).instance
    const inventory=client.inventory
    client.inventory=async(...args)=>{
      const list=await inventory(...args)
      if(args[0]==='bun'){
        // The CLI spells both directory paths differently but the engine
        // has resolved their filesystem aliases.
        list.instance={...list.instance,rootKey:npm.rootKey,binKey:npm.binKey}
      }
      return list
    }
  `,
  )
  await page.locator('#search').fill('typescript')
  const rows = page.locator('.package-row')
  await expect(rows).toHaveCount(2)
  await rows.first().locator('.row-hit').click()
  await page.locator('.package-inspector').getByRole('button', { name: '卸载', exact: true }).click()
  const warnings = page.locator('dialog .shared-directory')
  await expect(warnings).toHaveCount(2)
  await expect(warnings.first()).toContainText('npm / Bun 共用全局目录')
  await expect(warnings.last()).toContainText('共用命令目录')
  await page.getByRole('button', { name: '取消', exact: true }).click()
  await rows.first().getByRole('checkbox').check()
  await rows.last().getByRole('checkbox').check()
  await page.getByRole('button', { name: '批量卸载', exact: true }).click()
  await expect(page.locator('.toast')).toContainText('typescript 的安装位置重复')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.keyboard.press('Control+4')
  await expect(page.locator('.task-tile')).toHaveCount(0)
})

test('WinGet drops late results and refreshes only a submitted online query', async ({ page }) => {
  await fixture(
    page,
    `
    window.terms = []
    client.search = async (_,term) => {
      const n = window.terms.push(term)
      if (term === 'older') await new Promise(resolve => {window.releaseOlder = resolve})
      return { ignored: 0, limited: false, packages: [
        {id:'Example.'+term,name:term,version:'1.'+n,available:null,multiple:false},
      ] }
    }
  `,
  )
  await page.keyboard.press('Control+2')
  const q = page.locator('#search')
  await expect(page.locator('.list-title h2')).toContainText('全部软件包72')
  await q.fill('older')
  await q.press('Enter')
  await expect(page.getByText('正在查询在线软件源…')).toBeVisible()
  await q.fill('current')
  await q.press('Enter')
  const row = page.getByRole('button', { name: 'Example.current', exact: true })
  await expect(row).toContainText('1.2')
  await page.evaluate('window.releaseOlder()')
  await page.keyboard.press('F5')
  await expect(row).toContainText('1.3')
  await q.fill('new draft')
  await page.keyboard.press('F5')
  await expect(page.locator('.library-notice')).toContainText('按 Enter 搜索在线软件源')
  await expect(row).toHaveCount(0)
  expect(await page.evaluate('window.terms')).toEqual(['older', 'current', 'current'])
})

test('WinGet can recover after detection and read errors without Scoop', async ({ page }) => {
  await fixture(
    page,
    `
    let detected = false
    const refresh = client.refresh
    client.refresh = async () => { detected = true; await refresh() }
    client.catalog = async () => ({...catalog,packages:[],buckets:[],environment:{
      ...catalog.environment,tools:detected?{winget}:{},
    }})
    let first = true
    const list = client.inventory
    client.inventory = async () => {
      if (first) { first=false; throw Error('Source data missing') }
      return list('winget')
    }
    client.details = async () => ''
  `,
  )
  const button = (name: string) => page.getByRole('button', { name, exact: true })
  await expect(button('WinGet 安装指南')).toBeVisible()
  await page.keyboard.press('F5')
  await expect(page.locator('.library-notice')).toContainText('Source data missing')
  await button('重试').click()
  await button('Microsoft.PowerToys').click()
  await button('查看详情与许可').click()
  await expect(page.getByRole('dialog')).toContainText('未读取到软件详情')
  await page.keyboard.press('Escape')
  await expect(button('更新至 0.99.0')).toBeEnabled()
})

test('changing tabs reuses the inventory and explicit refresh revalidates stale actions', async ({
  page,
}) => {
  await fixture(
    page,
    `
    let calls=0
    const list=client.inventory
    client.inventory=async()=>{
      if(++calls===2) await new Promise(resolve=>{window.resolveRefresh=resolve})
      return list('winget')
    }
  `,
  )
  const button = (name: string) => page.getByRole('button', { name, exact: true })
  await button('Microsoft.PowerToys').click()
  await expect(button('更新至 0.99.0')).toBeEnabled()
  await page.keyboard.press('Control+4')
  await page.keyboard.press('Control+1')
  await button('Microsoft.PowerToys').click()
  await expect(button('更新至 0.99.0')).toBeEnabled()
  await page.keyboard.press('F5')
  await expect(button('Microsoft.PowerToys')).toBeVisible()
  await expect(button('更新至 0.99.0')).toHaveCount(0)
  await expect(button('卸载')).toHaveCount(0)
  await expect(button('锁定版本')).toHaveCount(0)
  await page.evaluate('window.resolveRefresh()')
  await expect(button('更新至 0.99.0')).toBeEnabled()
})

test('provider failures are isolated and drafts, source filters and edits stay local', async ({
  page,
}) => {
  await fixture(
    page,
    `
    let calls=0
    window.terms=[]
    const list=client.inventory
    client.inventory=async()=>{
      if (++calls===1) throw Error('WinGet unavailable')
      return list('winget')
    }
    client.search=async (_,text) => {
      window.terms.push(text)
      if(window.terms.length===1) throw Error('Online search failed')
      return {ignored:0,limited:false,packages:[]}
    }
  `,
  )
  await expect(page.locator('.library-notice')).toContainText('WinGet unavailable')
  await expect(page.getByRole('button', { name: 'main/git', exact: true })).toBeVisible()
  await expect(page.locator('.update-all')).toContainText('(4)')
  await page.locator('.library-notice button').first().click()
  await expect(page.locator('.update-all')).toContainText('(7)')
  await page.keyboard.press('Control+2')
  const q = page.locator('#search')
  const filter = page.getByRole('combobox', { name: '包管理器' })
  await filter.selectOption('scoop')
  await q.fill('git')
  await expect(page.getByRole('button', { name: '在线搜索', exact: true })).toHaveCount(0)
  await q.press('Enter')
  await expect(page.locator('.virtual-list')).toBeFocused()
  await filter.selectOption('')
  await q.fill('bucket:main git')
  await q.press('Enter')
  await q.fill('git is:installed')
  expect(await page.evaluate('window.terms')).toEqual([])
  await q.press('Enter')
  await expect(page.locator('.library-notice')).toContainText('Online search failed')
  await expect(page.getByRole('button', { name: 'main/git', exact: true })).toBeVisible()
  await page.locator('.library-notice button').first().click()
  await expect(page.locator('.library-notice')).toContainText('已搜索')
  expect(await page.evaluate('window.terms')).toEqual(['git', 'git'])
  await q.fill('private text')
  await page.keyboard.press('F5')
  await expect(page.locator('.library-notice')).toContainText('按 Enter')
  expect(await page.evaluate('window.terms')).toEqual(['git', 'git'])
})

test('late manager scans cannot restore a disabled inventory, even after re-enabling', async ({
  page,
}) => {
  await fixture(
    page,
    `
    let n=0
    const list=client.inventory
    client.inventory=async()=>{
      if(++n===1){
        await new Promise(resolve=>{window.late=resolve})
        return {version:'1', packages:[],ignored:0,warning:null,checkedAt:1,supportsPins:true}
      }
      return list('winget')
    }
  `,
  )
  await expect(page.locator('.list-title h2')).toContainText('34')
  await page.keyboard.press('Control+7')
  const toggle = page.getByRole('switch', { name: '启用 WinGet' })
  await toggle.click()
  await expect(toggle).not.toBeChecked()
  await toggle.click()
  await page.keyboard.press('Control+1')
  await expect(page.locator('.list-title h2')).toContainText('50')
  await page.evaluate('window.late()')
  await page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  )
  await expect(page.locator('.list-title h2')).toContainText('50')
})

test('an alias matched by a provider survives merging while explicit filters still apply', async ({
  page,
}) => {
  await fixture(
    page,
    `
    const search=client.search
    client.search=async (manager,term)=>term==='editor' ? search(manager,'Microsoft.VisualStudioCode') : search(manager,term)
  `,
  )
  await page.keyboard.press('Control+2')
  const q = page.locator('#search')
  const editor = page.getByRole('button', { name: 'Microsoft.VisualStudioCode', exact: true })
  await q.fill('manager:winget editor')
  await expect(editor).toHaveCount(0)
  await q.press('Enter')
  await expect(editor).toHaveCount(1)
  await editor.click()
  await expect(page.locator('.package-inspector')).toContainText('更新至 1.120.0')
  await q.fill('manager:winget editor is:available')
  await q.press('Enter')
  await expect(page.locator('.library-notice')).toContainText('已搜索')
  await expect(editor).toHaveCount(0)
})

test('multi-install rows keep every architecture without making an ambiguous ID actionable', async ({
  page,
}) => {
  await fixture(
    page,
    `
    client.inventory=async()=>({
      version:'1.12',supportsPins:true,ignored:0,warning:null,checkedAt:Date.now(),packages:[
        {id:'Example.Runtime',name:'Runtime',version:'9.0.3',pin:null,available:null,multiple:true,installations:[
          {version:'9.0.1',arch:null},{version:'9.0.3',arch:'x86'},{version:'9.0.3',arch:'x64'}
        ]}
      ]
    })
  `,
  )
  await page.locator('#search').fill('Example.Runtime')
  const row = page.locator('.package-row')
  await expect(row).toHaveCount(1)
  await expect(row).toContainText('9.0.3')
  await expect(row).toContainText('×3')
  const toggle = row.locator('.expand-records')
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
  await toggle.click()
  await expect(page.locator('.installation-record')).toHaveCount(3)
  await expect(page.locator('.installation-record').nth(1)).toContainText('x86')
  await expect(page.locator('.installation-record').last()).toContainText('x64')
  await expect(page.locator('.package-row.marked')).toHaveCount(0)
  await row.locator('.row-hit').click()
  await expect(page.locator('.package-inspector')).toContainText('已停用写入操作')
  await expect(page.getByRole('button', { name: '卸载', exact: true })).toHaveCount(0)
  await toggle.click()
  await expect(page.locator('.installation-record')).toHaveCount(0)
})

test('a stalled index cannot block source selection or replace the new inventory', async ({ page }) => {
  await fixture(
    page,
    `
    const list=client.inventory
    client.inventory=async (manager)=>{
      if(!(await client.settings()).managerSources[manager]) {
        await new Promise(resolve=>{window.releaseIndex=resolve})
        return {...await list(manager),packages:[]}
      }
      return list(manager)
    }
  `,
  )
  await page.waitForFunction('typeof window.releaseIndex === "function"')
  await page.keyboard.press('Control+7')
  const group = page.locator('.source-picker')
  await group.getByRole('combobox').selectOption('demo-mirror')
  await group.getByRole('button', { name: '使用此源' }).click()
  await expect(group.getByRole('button', { name: '恢复默认源' })).toBeVisible()
  await page.keyboard.press('Control+1')
  const tool = page.getByRole('button', { name: 'Microsoft.PowerToys', exact: true })
  await expect(tool).toBeVisible()
  await page.evaluate('window.releaseIndex()')
  await tool.click()
  await page.getByRole('button', { name: '更新至 0.99.0' }).click()
  await expect(page.locator('dialog code')).toContainText(' --source demo-mirror ')
})

test('typing at home stays local, only Enter searches the selected managers, and scope changes discard stale replies', async ({
  page,
}) => {
  await fixture(
    page,
    `
    window.calls = []
    const search = client.search
    client.search=async(manager,query,instance)=>{
      window.calls.push([manager,query])
      const result=await search(manager,query,instance)
      await new Promise(resolve=>{window.respond=resolve})
      return result
    }
  `,
  )
  const q = page.locator('#search')
  const manager = page.getByRole('combobox', { name: '包管理器' })
  await manager.selectOption('winget')
  await q.fill('GitHub')
  await expect(page.locator('.library-notice')).toContainText('按 Enter')
  await page.keyboard.press('F5')
  await expect(page.getByRole('button', { name: 'GitHub.cli', exact: true })).toBeVisible()
  expect(await page.evaluate('window.calls')).toEqual([])
  await q.press('Enter')
  await page.waitForFunction('!!window.respond')
  await expect(page.locator('.package-scope')).toContainText('全部软件包')
  await page.keyboard.press('Control+3')
  await page.evaluate('window.respond()')
  await expect(page.locator('.package-scope')).toContainText('可更新')
  await expect(page.getByRole('button', { name: 'GitHub.GitHubDesktop', exact: true })).toHaveCount(0)
  await page.keyboard.press('Control+1')
  await expect(manager).toHaveValue('winget')
  await expect(q).toHaveValue('GitHub')
  expect(await page.evaluate('window.calls')).toEqual([['winget', 'GitHub']])
})

test('download attempts stay isolated when readings arrive late, with no graph for missing speed', async ({
  page,
}) => {
  await fixture(
    page,
    `
    const when=Date.now()-10000
    const base={transport:'MDM CLI',elapsed:2500, file:'shared.zip',viaProxy:false,
      progress:{downloaded:2048,total:2048,speed:null,connections:null}}
    const task={id:72,request:{manager:'scoop',kind:'download',id:'main/git'},phase:'succeeded',
      created:when, started:when, finished:when+9000,logs:['download succeeded'], error:null, progress:base.progress,
      downloads:[
        {...base,id:3,started:when+6000,state:'verified',peak:512},
        {...base,id:2,started:when+3000,state:'failed',viaProxy:true,peak:8192},
        {...base,id:1,started:when,state:'cancelled',file:'offline.zip',peak:null,progress:null}
      ]}
    client.tasks=async()=>[task]
    window.reads=[]
    client.downloadSamples=async(taskId,id)=>{
      window.reads.push([taskId,id])
      if(id===3)await new Promise(resolve=>{window.release=resolve})
      const speed=id===3?512:8192
      return [{elapsed:250,speed,downloaded:512,connections:2},{elapsed:500,speed,downloaded:1024,connections:3}]
    }
  `,
  )
  const btn = (name: string) => page.getByRole('button', { name, exact: true })
  expect(await page.evaluate('window.reads')).toEqual([])
  await btn('下载').click()
  await expect(page.locator('.transfer-item')).toHaveCount(3)
  await page.waitForFunction('!!window.release')
  await page.locator('.transfer-item').filter({ hasText: 'GHProxy' }).click()
  const stats = page.locator('.transfer-stats')
  await expect(stats).toContainText('8 KB/s')
  await page.evaluate('window.release()')
  const slider = page.getByRole('slider')
  await slider.focus()
  await expect(slider).toHaveAttribute('aria-valuetext', /8 KB\/s/)
  await expect(page.locator('.sample-info')).toContainText('3 个连接')
  await expect(page.locator('.transfer-detail .failed')).toBeVisible()
  await expect(btn('取消任务')).toHaveCount(0)
  await page.locator('.transfer-item').filter({ hasText: 'offline.zip' }).click()
  await expect(page.locator('.transfer-detail .cancelled')).toBeVisible()
  await expect(page.locator('.chart-empty')).toContainText('没有速度样本')
  await expect(page.locator('progress,.speed-chart')).toHaveCount(0)
  expect(await page.evaluate('window.reads')).toEqual([
    [72, 3],
    [72, 2],
  ])
  await btn('查看任务日志').click()
  await expect(page.locator('.terminal')).toContainText('download succeeded')
})

test('unknown totals and zero readings remain distinct, active cancellation is scoped to the task', async ({
  page,
}) => {
  await fixture(
    page,
    `
    const started=Date.now()
    const progress={downloaded:2048,total:null,speed:0,connections:null}
    const task={id:51,request:{manager:'scoop',kind:'download',id:'main/git'},phase:'downloading',
      created:started, started, finished:null,logs:[], error:null, progress,downloads:[
       {id:1,started,elapsed:2000,file:'example.exe',transport:'curl',viaProxy:true,progress,state:'downloading',peak:0}
      ]}
    client.tasks=async()=>structuredClone([task])
    client.downloadSamples=async()=>[{...progress,elapsed:2000}]
    const subscribe=client.subscribe
    client.subscribe=async (notify)=>{
      const off=await subscribe(notify)
      client.cancel=async(id)=>{
        window.cancelled=id
        task.phase=task.downloads[0].state='cancelled'
        task.finished=Date.now()
        notify('tasks')
      }
      return off
    }
  `,
  )
  await page.keyboard.press('Control+j')
  await expect(page.locator('.speed-heading b')).toHaveText('0 B/s')
  await expect(page.locator('.transfer-position')).toContainText('大小未知')
  await expect(page.locator('.transfer-position')).not.toContainText('%')
  await expect(page.locator('.transfer-position progress')).not.toHaveAttribute('value')
  await expect(page.locator('.transfer-stats dd').last()).toHaveText('—')
  await page.getByRole('button', { name: '取消任务' }).click()
  await expect(page.locator('dialog')).toContainText('main/git')
  await page.locator('dialog .danger').click()
  await expect(page.locator('.transfer-detail .cancelled')).toBeVisible()
  await expect(page.locator('.transfer-detail progress')).toHaveCount(0)
  expect(await page.evaluate('window.cancelled')).toBe(51)
})
