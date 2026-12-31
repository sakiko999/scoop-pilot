import { active, command } from '../lib/catalog.ts'
import { owner } from '../lib/managers/index.ts'
import type {
  Client,
  Mode,
  Notice,
  Request,
  Settings,
  SpeedPoint,
  Task,
  Transfer,
} from '../lib/types.ts'
import { baseSettings, demoCatalog } from './catalog.ts'
import { developerDemo } from './developer.ts'
import { winGetDemo } from './winget.ts'

const pause = (delay: number) => new Promise((resolve) => setTimeout(resolve, delay))
const address: Record<string, string> = {
  repo: 'https://github.com/sakiko999/scoop-pilot',
  scoop: 'https://scoop.sh/',
  winget: 'https://learn.microsoft.com/windows/package-manager/winget/',
  powershell:
    'https://learn.microsoft.com/powershell/scripting/install/installing-powershell-on-windows',
  mdm: 'https://github.com/anefzaoui/misterdownloadmanager',
  argus: 'https://github.com/Ray-lea/Argus',
  npm: 'https://docs.npmjs.com/downloading-and-installing-node-js-and-npm',
  pnpm: 'https://pnpm.io/installation',
  bun: 'https://bun.com/docs/installation',
  cargo: 'https://rustup.rs/',
}

export function previewClient(mode: Mode): Client {
  const data = demoCatalog()
  const winget = winGetDemo(() => settings.managerSources.winget?.name ?? 'winget')
  const developer = developerDemo()
  const service = (manager: string) => (manager === 'winget' ? winget : developer)
  let settings = { ...baseSettings }
  try {
    const saved = JSON.parse(localStorage.getItem('pilot-preview-settings') ?? '{}')
    delete saved.metrics
    if (saved.backend === 'scoop') saved.backend = 'native'
    settings = { ...settings, ...saved }
  } catch {}
  const t = (zh: string, en: string) => (settings.language === 'zh-CN' ? zh : en)
  let jobs: Task[] = []
  const readings = new Map<number, SpeedPoint[]>()
  let sequence = 0
  let running = false
  const subscribers = new Set<(notice: Notice) => void>()
  const notify = (notice: Notice) => {
    for (const listener of subscribers) listener(notice)
  }
  const item = (id: string) => data.packages.find((p) => p.id === id)
  const changed = () => {
    data.scannedAt = Date.now()
    notify('catalog')
  }

  function apply(req: Request) {
    if (req.manager !== 'scoop') return service(req.manager).apply(req)
    if ('id' in req) {
      const p = item(req.id)
      if (!p) throw Error(t('软件包已移除', 'Package removed'))
      const i = p.installed
      if (req.kind === 'install') {
        p.installed = {
          version: p.latest ?? '',
          updated: Date.now(),
          held: false,
          global: false,
          location: `${data.environment.root}\\apps\\${p.name}\\current`,
          previous: [],
          broken: false,
        }
      }
      if (req.kind === 'uninstall') {
        p.installed = null
        p.updatable = false
      }
      if (i) {
        if (req.kind === 'hold') i.held = true
        if (req.kind === 'unhold') i.held = false
        if (req.kind === 'cleanup') i.previous = []
        if (req.kind === 'reset' && req.version) {
          i.previous = [i.version, ...i.previous.filter((v) => v !== req.version)]
          i.version = req.version
          p.updatable = i.version !== p.latest
          i.updated = Date.now()
        }
        if (req.kind === 'update' && p.latest && !i.held) {
          i.previous = [i.version, ...i.previous.filter((v) => v !== p.latest)]
          i.version = p.latest
          i.updated = Date.now()
          p.updatable = false
        }
      }
      if (
        ['download', 'update', 'install'].includes(req.kind) &&
        p.latest &&
        !data.cache.some((f) => f.app === p.name && f.version === p.latest)
      ) {
        data.cache.unshift({
          app: p.name,
          file: `${p.name}#${p.latest}#b14aa13.zip`,
          size: 48 * 1048576,
          version: p.latest,
          modified: Date.now(),
        })
      }
    } else if (req.kind === 'clearCache') {
      const names = new Set(req.files.map((file) => file.file))
      data.cache = data.cache.filter((f) => !names.has(f.file))
    } else if (req.kind === 'removeBucket') {
      data.buckets = data.buckets.filter((b) => b.name !== req.name)
      data.packages = data.packages.filter((p) => p.bucket !== req.name || p.installed)
      for (const p of data.packages.filter((p) => p.bucket === req.name)) {
        p.latest = null
        p.updatable = false
      }
    } else if (req.kind === 'addBucket') {
      if (data.buckets.some((b) => b.name.toLowerCase() === req.name.toLowerCase()))
        throw Error(t('已添加该软件源', 'Bucket already exists'))
      const original = demoCatalog().packages.filter((p) => p.bucket === req.name)
      for (const p of original) {
        const existing = item(p.id)
        if (existing) {
          existing.latest = p.latest
          existing.updatable = !!existing.installed && existing.installed.version !== p.latest
        } else data.packages.push({ ...p, installed: null, updatable: false })
      }
      data.buckets.push({
        name: req.name,
        source: req.url ?? `https://github.com/ScoopInstaller/${req.name}.git`,
        path: `${data.environment.root}\\buckets\\${req.name}`,
        count: original.length,
        updated: Date.now(),
      })
    } else if (req.kind === 'sync') {
      for (const b of data.buckets) b.updated = Date.now()
    }
  }

  async function run() {
    if (running) return
    running = true
    for (;;) {
      const next = jobs.findLast((task) => task.phase === 'queued')
      if (!next) break
      const req = next.request
      next.started = Date.now()
      next.phase = 'running'
      next.logs = [
        t('预览模式 · 不会修改本机', 'Preview · No changes to your system'),
        `> ${command(req) || 'cache'}`,
      ]
      const eligible =
        owner(req).features?.includes('prefetch') &&
        'id' in req &&
        ['install', 'update', 'download'].includes(req.kind)
      const viaProxy = !!(
        eligible &&
        settings.ghproxyEnabled &&
        /(?:powertoys|git$|hexyl|githubdesktop|ripgrep)/i.test(req.id)
      )
      if (viaProxy)
        next.logs.push(
          t('GHProxy · 模拟校验，不发送网络请求', 'GHProxy · Simulated verification, no requests sent'),
        )
      notify('tasks')
      await pause(260)
      const cancelled = () => !active(next)
      if (cancelled()) continue
      if (eligible && (settings.backend !== 'native' || viaProxy)) {
        next.phase = 'downloading'
        const isCurl = settings.backend === 'native'
        const download: Transfer = {
          id: 1,
          file: `${req.id.split('/').at(-1)}-x64.zip`,
          transport: isCurl ? 'curl' : settings.mode === 'ipc' ? 'MDM IPC' : 'MDM CLI',
          viaProxy,
          started: Date.now(),
          elapsed: 0,
          state: 'downloading',
          peak: null,
          progress: null,
        }
        const samples: SpeedPoint[] = []
        readings.set(next.id, samples)
        next.downloads = [download]
        notify('tasks')
        const chunks = [1, 3, 4, 5, 4, 2, 3, 5, 6, 4, 5, 6]
        const total = chunks.reduce((sum, v) => sum + v, 0) * 1048576
        let downloaded = 0
        for (const chunk of chunks) {
          await pause(125)
          if (cancelled()) break
          const elapsed = Date.now() - download.started
          const speed = Math.round((chunk * 1048576 * 1000) / Math.max(1, elapsed - download.elapsed))
          const connections = isCurl ? null : settings.connections
          downloaded += chunk * 1048576
          download.progress = { downloaded, total: isCurl ? null : total, speed, connections }
          download.peak = Math.max(download.peak ?? 0, speed)
          download.elapsed = elapsed
          samples.push({ elapsed, speed, downloaded, connections })
          next.progress = download.progress
          notify('tasks')
        }
        if (cancelled()) continue
        next.progress = download.progress = { downloaded, total, speed: null, connections: null }
        download.state = 'verifying'
        next.phase = 'running'
        notify('tasks')
        await pause(125)
        if (cancelled()) continue
        download.state = 'verified'
        next.logs.push(t('校验完成', 'Verification complete'))
        notify('tasks')
      }
      await pause(280)
      if (cancelled()) continue
      try {
        apply(req)
        next.logs.push(t('预览操作已完成', 'Preview operation completed'))
        next.phase = 'succeeded'
      } catch (err) {
        next.error = String(err)
        next.phase = 'failed'
      }
      next.finished = Date.now()
      let completed = 0
      jobs = jobs.filter((job) => {
        if (active(job) || ++completed <= 100) return true
        readings.delete(job.id)
        return false
      })
      changed()
      notify('tasks')
    }
    running = false
  }
  return {
    mode,
    sources: async (manager) =>
      manager === 'winget'
        ? [
            { name: 'winget', url: 'https://cdn.winget.microsoft.com/cache' },
            { name: 'demo-mirror', url: 'https://mirror.example.org/winget' },
          ]
        : [],
    testSource: async () => null,
    inventory: (manager, check) => service(manager).api.inventory(manager, check),
    search: (manager, term, key) => service(manager).api.search(manager, term, key),
    testGhproxy: async () => null,
    settings: async () => ({ ...settings }),
    configure: async (value: Settings) => {
      if (jobs.some((j) => active(j) && value.disabledManagers.includes(owner(j.request).id)))
        throw Error('Pending tasks')
      settings = { ...value }
      try {
        localStorage.setItem('pilot-preview-settings', JSON.stringify(settings))
      } catch {}
      return false
    },
    catalog: async () => structuredClone(data),
    tasks: async () => structuredClone(jobs),
    downloadSamples: async (taskId, downloadId) =>
      structuredClone((downloadId === 1 && readings.get(taskId)) || []),
    refresh: async () => {
      await pause(300)
      changed()
    },
    enqueue: async (requests) => {
      for (const request of requests) {
        const selected = settings.managerSources[request.manager]
        if (selected?.name !== request.source?.name || selected?.url !== request.source?.url)
          throw Error('Package source changed')
      }
      if (requests.some((r) => settings.disabledManagers.includes(owner(r).id)))
        throw Error('Package manager disabled')
      const ids: number[] = []
      for (const request of requests) {
        const id = ++sequence
        jobs.unshift({
          id,
          request,
          phase: 'queued',
          created: Date.now(),
          started: null,
          finished: null,
          progress: null,
          error: null,
          logs: [],
        })
        ids.push(id)
      }
      notify('tasks')
      void run()
      return ids
    },
    cancel: async (id) => {
      const job = jobs.find((j) => j.id === id)
      if (job && active(job)) {
        job.phase = 'cancelled'
        job.finished = Date.now()
        if (job.progress) job.progress.speed = null
        const download = job.downloads?.[0]
        if (download && ['downloading', 'verifying'].includes(download.state)) {
          if (download.state === 'downloading') download.elapsed = job.finished - download.started
          download.state = 'cancelled'
        }
        notify('tasks')
      }
    },
    clearHistory: async () => {
      for (const job of jobs) if (!active(job)) readings.delete(job.id)
      jobs = jobs.filter(active)
      notify('tasks')
    },
    open: async (target) => {
      const url =
        target.kind === 'homepage'
          ? item(target.id)?.homepage
          : address[target.kind === 'managerGuide' ? target.manager : target.kind]
      if (url) window.open(url, '_blank', 'noopener,noreferrer')
      else throw Error(t('预览模式无法访问本机目录', 'Folders are unavailable in preview'))
    },
    details: async (manager, id, key) => {
      if (manager !== 'scoop') return service(manager).api.details(manager, id, key)
      const p = item(id)
      return JSON.stringify(
        {
          version: p?.latest,
          description: p?.description,
          homepage: p?.homepage,
          license: p?.license,
          depends: p?.depends,
          notes: p?.notes,
        },
        null,
        2,
      )
    },
    exportList: async () => {
      const list = {
        buckets: data.buckets.map((b) => ({ Name: b.name, Source: b.source })),
        apps: data.packages
          .filter((p) => p.installed)
          .map((p) => ({
            Name: p.name,
            Version: p.installed?.version,
            Source: p.bucket,
            Info: [
              p.arch,
              p.installed?.held ? 'Held package' : '',
              p.installed?.global ? 'Global install' : '',
            ]
              .filter(Boolean)
              .join(', '),
          })),
      }
      const a = document.createElement('a')
      a.href = URL.createObjectURL(
        new Blob([JSON.stringify(list, null, 2)], { type: 'application/json' }),
      )
      a.download = 'preview-scoopfile.json'
      a.click()
      setTimeout(() => URL.revokeObjectURL(a.href), 1000)
      return true
    },
    choosePath: async () => null,
    subscribe: async (listener) => {
      subscribers.add(listener)
      return () => {
        subscribers.delete(listener)
      }
    },
  }
}
