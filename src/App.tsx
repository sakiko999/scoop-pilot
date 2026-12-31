import {
  AlertTriangle,
  CheckCircle2,
  CircleAlert,
  Clipboard,
  CodeXml,
  FileWarning,
  Keyboard,
  LoaderCircle,
  RefreshCw,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react'
import logo from '../resources/pilot.svg'
import { Button, Modal, Tool } from './components/Base.tsx'
import { BatchPreview } from './components/BatchPreview.tsx'
import { Footer, Navigation, Titlebar } from './components/Chrome.tsx'
import { ImportList } from './components/ImportList.tsx'
import {
  active,
  command,
  type Filters,
  matchesSource,
  noFilters,
  requestName,
  searchText,
  targetName,
} from './lib/catalog.ts'
import { desktop } from './lib/client.ts'
import type { Pilot } from './lib/context.ts'
import { PilotContext } from './lib/context.ts'
import { managerSummary, operation, owner, requestKey } from './lib/managers/index.ts'
import { conflictingDestination, type ManagedPackage, sharedDirectories } from './lib/managers/model.ts'
import { type Search, useLibrary } from './lib/managers/useLibrary.ts'
import { readScoopfile, type Scoopfile } from './lib/scoopfile.ts'
import type {
  Catalog,
  Client,
  Notice,
  PackageView,
  Page,
  Request,
  Settings,
  Task,
  Translate,
} from './lib/types.ts'
import { pages, shortcuts } from './lib/types.ts'
import { Buckets } from './pages/Buckets.tsx'
import { Cache } from './pages/Cache.tsx'
import { Downloads } from './pages/Downloads.tsx'
import { Packages } from './pages/Packages.tsx'
import { About, Preferences } from './pages/Preferences.tsx'
import { Tasks } from './pages/Tasks.tsx'

type Route = {
  page: Page
  view?: PackageView
  query: string
  filters?: Filters
  packageId?: string
  taskId?: number
  section?: 'github-acceleration' | 'package-managers'
  serial: number
  search?: Search
}
type Dialog =
  | { kind: 'submit'; requests: Request[]; items?: ManagedPackage[] }
  | { kind: 'cancel'; task: Task }
  | { kind: 'details'; title: string; text?: string; error?: string }
  | { kind: 'import'; file: Scoopfile; name: string }
  | { kind: 'help' }
  | { kind: 'warnings' }
type Initial = { client: Client; catalog: Catalog; settings: Settings; tasks: Task[] }
type Toast = { message: string; error: boolean; link?: number }
function needsConfirmation(request: Request) {
  const { notice, destructive } = operation(request)
  return !!notice || !!destructive
}

export function App({ initial }: { initial: Initial }) {
  const { client } = initial
  const [catalog, setCatalog] = useState(initial.catalog)
  const [prefs, setPrefs] = useState(initial.settings)
  const [jobs, setJobs] = useState(initial.tasks)
  // Progress and log events need not rebuild the entire package search index.
  const [inventoryJobs, setInventoryJobs] = useState(initial.tasks)
  const [route, navigate] = useState<Route>({ page: 'packages', query: '', serial: 0 })
  const [toast, setToast] = useState<Toast | null>(null)
  const [dialog, show] = useState<Dialog | null>(null)
  const [refreshing, setRefreshing] = useState(false)
  const [refreshId, reload] = useState(0)
  const library = useLibrary(client, catalog, prefs, inventoryJobs, refreshId)
  const searchId = useRef(0)
  const [submitting, setSubmitting] = useState(false)
  const [darkSystem, system] = useState(matchMedia('(prefers-color-scheme: dark)').matches)
  const dark = prefs.theme === 'dark' || (prefs.theme === 'system' && darkSystem)
  const t: Translate = useCallback((zh, en) => (prefs.language === 'zh-CN' ? zh : en), [prefs.language])
  const { page, query, filters = noFilters } = route
  const view = route.search?.term ? 'catalog' : (route.view ?? 'installed')
  const searchable = page === 'packages' && view !== 'updates'
  const scope = useMemo(
    () =>
      library.connected.filter(
        (c) =>
          c.sources.some((source) => matchesSource(c.manager.id, source.name, query, filters)) ||
          (!c.sources.length && matchesSource(c.manager.id, '', query, filters)),
      ),
    [library.connected, query, filters],
  )
  const online = useMemo(
    () => (searchable ? scope.filter((c) => c.ready && c.manager.search) : []),
    [scope, searchable],
  )

  const jobsRef = useRef(jobs)
  const updateRef = useRef({ catalog: 0, tasks: 0 })
  const tell = useCallback((message: string, error = false) => setToast({ message, error }), [])
  const fail = useCallback(
    (error: unknown) => tell(error instanceof Error ? error.message : String(error), true),
    [tell],
  )
  const go: Pilot['go'] = useCallback((page, options = {}) => {
    show(null)
    setToast((prev) => (prev?.link && !prev.error ? null : prev))
    navigate((prev) => ({
      page,
      query: '',
      ...options,
      filters: options.bucket
        ? { ...noFilters, bucket: options.bucket, manager: options.bucket.split(':')[0] }
        : noFilters,
      serial: prev.serial + 1,
    }))
  }, [])
  const setView = useCallback((view: PackageView) => {
    navigate((r) => ({ ...r, view, packageId: undefined, search: undefined }))
  }, [])
  const setQuery = (query: string) => navigate((r) => ({ ...r, query, search: undefined }))
  const searchOnline = () => {
    const serial = ++searchId.current
    navigate((r) => ({ ...r, search: { term: searchText(r.query), serial } }))
  }
  const refresh = useCallback(() => {
    reload((v) => v + 1)
    setRefreshing(true)
    client.refresh().catch((e) => {
      setRefreshing(false)
      fail(e)
    })
  }, [client, fail])
  // Native writes can resolve a frame or two after another setting changes.
  // Merge each patch against the last successful write, in click order.
  const saved = useRef(initial.settings)
  const pendingSave = useRef(Promise.resolve(true))
  const configure: Pilot['configure'] = (changes) => {
    pendingSave.current = pendingSave.current.then(async () => {
      try {
        const next = { ...saved.current, ...changes }
        client.mode.mica = await client.configure(next)
        saved.current = next
        setPrefs(next)
        return true
      } catch (error) {
        fail(error)
        return false
      }
    })
    return pendingSave.current
  }
  useEffect(() => {
    const systemTheme = matchMedia('(prefers-color-scheme: dark)')
    const changed = () => system(systemTheme.matches)
    systemTheme.addEventListener('change', changed)
    return () => systemTheme.removeEventListener('change', changed)
  }, [])
  useEffect(() => {
    const html = document.documentElement
    html.dataset.theme = dark ? 'dark' : 'light'
    html.dataset.mica = String(client.mode.mica && !prefs.opaque)
    html.dataset.motion = prefs.reduceMotion ? 'reduce' : 'auto'
    html.lang = prefs.language
  }, [dark, prefs, client])
  // Keep one subscription for the lifetime of the client. Use the latest
  // display language without interrupting progress events during a switch.
  const onNotice = useEffectEvent(async (type: Notice, current: () => boolean) => {
    if (type === 'busy') {
      tell(
        t(
          '有任务正在执行。请等待完成或在任务页取消。',
          'Tasks are running. Let them finish or cancel in Tasks.',
        ),
      )
      return
    }
    const revision = ++updateRef.current[type]
    if (type === 'catalog') {
      const next = await client.catalog()
      if (current() && revision === updateRef.current.catalog) {
        setCatalog(next)
        setRefreshing(false)
      }
    } else {
      const next = await client.tasks()
      if (!current() || revision !== updateRef.current.tasks) return
      const previous = jobsRef.current
      const pending = new Set(previous.filter(active).map((job) => job.id))
      if (
        previous.length !== next.length ||
        next.some((job, i) => job.id !== previous[i].id || active(job) !== pending.has(job.id))
      )
        setInventoryJobs(next)
      const complete = next.find((job) => !active(job) && pending.has(job.id))
      if (complete && (complete.phase === 'failed' || !next.some(active))) {
        const failed = complete.phase === 'failed'
        const result = failed
          ? t('失败', 'failed')
          : complete.phase === 'cancelled'
            ? t('已取消', 'cancelled')
            : t('已完成', 'completed')
        setToast({
          message: `${owner(complete.request).name} · ${targetName(complete.request, t)} · ${requestName(complete.request, t)} ${result}`,
          error: failed,
          link: complete.id,
        })
      }
      jobsRef.current = next
      setJobs(next)
    }
  })
  useEffect(() => {
    let live = true
    const current = () => live
    const receive = (change: Notice) => {
      if (live) void onNotice(change, current).catch(fail)
    }
    const off = client.subscribe(receive)
    void off.then(() => receive('tasks')).catch(fail)
    return () => {
      live = false
      void off.then((fn) => fn()).catch(fail)
    }
  }, [client, fail])
  useEffect(() => {
    if (!prefs.refreshMinutes) return
    const id = setInterval(() => {
      if (!document.hidden && !jobsRef.current.some(active)) refresh()
    }, prefs.refreshMinutes * 60000)
    return () => clearInterval(id)
  }, [prefs.refreshMinutes, refresh])
  useEffect(() => {
    if (!toast) return
    const id = setTimeout(() => setToast(null), toast.error ? 6500 : 3100)
    return () => clearTimeout(id)
  }, [toast])
  useEffect(() => {
    const handle = (event: KeyboardEvent) => {
      if (document.querySelector('dialog[open],.popup') || event.isComposing) return
      const tag = (event.target as HTMLElement)?.tagName
      const edit = tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA'
      const key = event.key.toLowerCase()
      const ctrl = event.ctrlKey || event.metaKey
      if ((ctrl && key === 'f') || (!edit && !ctrl && key === '/')) {
        event.preventDefault()
        document.getElementById('search')?.focus()
        ;(document.getElementById('search') as HTMLInputElement)?.select()
      } else if (key === 'f5' || (ctrl && key === 'r')) {
        event.preventDefault()
        refresh()
      } else if (key === 'f1') {
        event.preventDefault()
        show({ kind: 'help' })
      } else if (ctrl && /^[123]$/.test(key)) {
        event.preventDefault()
        const target = (['installed', 'catalog', 'updates'] as const)[Number(key) - 1]
        if (page === 'packages') setView(target)
        else go('packages', { view: target })
      } else if (ctrl && /^[4-8j]$/.test(key)) {
        event.preventDefault()
        const target = pages.find((p) => shortcuts[p].toLowerCase() === `ctrl+${key}`)
        if (target) go(target)
      } else if (ctrl && key === 'tab') {
        event.preventDefault()
        go(pages[(pages.indexOf(page) + (event.shiftKey ? -1 : 1) + pages.length) % pages.length])
      }
    }
    window.addEventListener('keydown', handle)
    return () => window.removeEventListener('keydown', handle)
  }, [page, go, refresh, setView])
  const enqueue = async (requests: Request[]) => {
    if (!requests.length || submitting) return
    setSubmitting(true)
    try {
      const ids = await client.enqueue(requests)
      show(null)
      if (page === 'tasks' && ids.length) {
        navigate((current) =>
          current.serial === route.serial
            ? { page: 'tasks', query: '', serial: current.serial + 1, taskId: ids[0] }
            : current,
        )
      }
      setToast({
        message: t(`已加入 ${ids.length} 项任务`, `${ids.length} task(s) queued`),
        error: false,
        link: ids[0],
      })
    } catch (err) {
      show(null)
      fail(err)
    } finally {
      setSubmitting(false)
    }
  }
  const submit: Pilot['submit'] = (requests, items) => {
    if (!requests.length) return
    if (requests.length > 1 || requests.some(needsConfirmation)) {
      const matched =
        requests.length > 1 &&
        items?.length === requests.length &&
        requests.every((req, i) => requestKey(req) === items[i].key)
      if (matched && items) {
        const conflict = conflictingDestination(
          items.filter((item, i) => item.instance || requests[i].kind === 'install'),
        )
        if (conflict) {
          tell(
            t(
              `${conflict} 的安装位置重复，请只选择一个目标。`,
              `Multiple entries for ${conflict} share an installation directory. Choose one target.`,
            ),
            true,
          )
          return
        }
      }
      show({ kind: 'submit', requests, items: matched ? items : undefined })
    } else void enqueue(requests)
  }
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text)
      tell(t('已复制到剪贴板', 'Copied to clipboard'))
    } catch {
      const el = document.createElement('textarea')
      el.value = text
      const root = document.querySelector('dialog[open]') ?? document.body
      root.append(el)
      el.select()
      const ok = document.execCommand('copy')
      el.remove()
      tell(
        ok ? t('已复制到剪贴板', 'Copied to clipboard') : t('无法访问剪贴板', 'Clipboard unavailable'),
        !ok,
      )
    }
  }
  const fileInput = useRef<HTMLInputElement>(null)
  const importFile = async (file: File) => {
    if (file.size > 2 * 1024 * 1024) {
      tell(
        t(
          'Scoopfile 超过 2 MB，请拆分后重试。',
          'Scoopfile is larger than 2 MB. Split the list and retry.',
        ),
        true,
      )
      return
    }
    try {
      const list = readScoopfile(await file.text())
      show({ kind: 'import', name: file.name, file: list })
    } catch {
      tell(
        t(
          '无法读取 Scoopfile。请选择包含 1 至 2000 个软件包的 JSON 文件。',
          'Choose a valid Scoopfile JSON with 1 to 2,000 apps.',
        ),
        true,
      )
    }
  }
  const ctx: Pilot = {
    t,
    page,
    query,
    setQuery,
    searchOnline,
    filters,
    scope,
    online,
    setFilters: (value) =>
      navigate((r) => {
        // A new provider must only receive an explicit submission.
        const previous = r.filters ?? noFilters
        const changed = value.manager !== previous.manager || value.bucket !== previous.bucket
        return {
          ...r,
          filters: value,
          view: changed && r.search?.term ? 'catalog' : r.view,
          search: changed ? undefined : r.search,
        }
      }),
    library,
    catalog,
    jobs,
    view,
    setView,
    client,
    prefs,
    refreshing,
    go,
    configure,
    submit,
    refresh,
    copy,
    open: (target) => void client.open(target).catch(fail),
    toast: tell,
    fail,
    cancel: (task) => {
      if (task.phase === 'queued') void client.cancel(task.id).catch(fail)
      else show({ kind: 'cancel', task })
    },
    details: (item) => {
      const reader = item.manager.details
      if (!reader) return
      const dialog: Dialog = { kind: 'details', title: `${item.id} · ${reader.label(t)}` }
      show(dialog)
      const render = (result: { text?: string; error?: string }) =>
        show((current) => (current === dialog ? { ...dialog, ...result } : current))
      void reader.read(client, item.id, item.instance).then(
        (text) =>
          render(
            text.trim() ? { text } : { error: t('未读取到软件详情', 'No package details returned') },
          ),
        (error) => render({ error: String(error) }),
      )
    },
    help: () => show({ kind: 'help' }),
    importList: () => fileInput.current?.click(),
    exportList: () =>
      void client
        .exportList()
        .then((ok) => {
          if (ok) tell(t('已导出软件清单', 'Scoopfile exported'))
        })
        .catch(fail),
  }
  const close = () => show(null)
  const req = dialog?.kind === 'submit' ? dialog.requests[0] : undefined
  const requests = dialog?.kind === 'submit' ? dialog.requests : []
  const operations = requests.map(operation)
  const destructive = operations.some((o) => o.destructive)
  const explanations = [...new Set(operations.flatMap((o) => o.notice?.(t) ?? []))]
  if (!explanations.length)
    explanations.push(
      t(
        '将按以下顺序逐项执行。可在任务页查看进度和日志。',
        'Actions run one at a time. View progress and logs in Tasks.',
      ),
    )
  const warnings = [
    ...catalog.warnings,
    ...library.connected.flatMap(({ manager, error, inventory }) =>
      [
        error,
        inventory?.warning,
        inventory?.ignored
          ? t(
              `已跳过 ${inventory.ignored} 条无法识别的记录`,
              `Skipped ${inventory.ignored} unrecognized entries`,
            )
          : undefined,
      ]
        .filter(Boolean)
        .map((warning) => `${manager.name} · ${warning}`),
    ),
  ]
  const actions = (ok: () => void, label: string, danger = false) => (
    <>
      <Button onClick={close}>{t('取消', 'Cancel')}</Button>
      <Button kind={danger ? 'danger' : 'primary'} busy={submitting} onClick={ok}>
        {label}
      </Button>
    </>
  )
  return (
    <PilotContext.Provider value={ctx}>
      <div className={`app${prefs.compact ? ' compact' : ''}`}>
        <Titlebar dark={dark} />
        <div className="desktop">
          <Navigation />
          <main className="content">
            {page === 'packages' ? (
              <Packages key={route.serial} initialItem={route.packageId} search={route.search} />
            ) : page === 'tasks' ? (
              <Tasks key={route.serial} initialTask={route.taskId} />
            ) : page === 'downloads' ? (
              <Downloads key={route.serial} initialTask={route.taskId} />
            ) : page === 'buckets' ? (
              <Buckets />
            ) : page === 'cache' ? (
              <Cache />
            ) : page === 'settings' ? (
              <Preferences section={route.section} />
            ) : (
              <About />
            )}
            <Footer warnings={warnings} showWarnings={() => show({ kind: 'warnings' })} />
          </main>
        </div>
      </div>
      <input
        ref={fileInput}
        type="file"
        accept=".json,application/json"
        hidden
        onChange={(e) => {
          const file = e.currentTarget.files?.[0]
          e.currentTarget.value = ''
          if (file) void importFile(file)
        }}
      />
      {dialog?.kind === 'import' && (
        <ImportList
          file={dialog.file}
          name={dialog.name}
          close={close}
          busy={submitting}
          install={(requests) => void enqueue(requests)}
        />
      )}
      {toast && (page !== 'downloads' || !toast.link || toast.error) && (
        <div className={`toast${toast.error ? ' error' : ''}`} role="status">
          {toast.error ? <CircleAlert size={17} /> : <CheckCircle2 size={17} />}
          <span>{toast.message}</span>
          {toast.link && (
            <Button
              kind="quiet"
              onClick={() => {
                go('tasks', { taskId: toast.link })
                setToast(null)
              }}
            >
              {t('查看任务', 'View task')}
            </Button>
          )}
          <Tool label={t('关闭通知', 'Dismiss')} icon={X} kind="quiet" onClick={() => setToast(null)} />
        </div>
      )}
      {dialog?.kind === 'submit' && req && (
        <Modal
          onClose={close}
          wide={!!dialog.items}
          icon={destructive ? AlertTriangle : CheckCircle2}
          title={
            requestName(req, t) + (dialog.requests.length > 1 ? ` · ${dialog.requests.length}` : '')
          }
          actions={actions(() => void enqueue(dialog.requests), t('确认', 'Confirm'), !!destructive)}
        >
          <strong className="confirm-managers">{managerSummary(dialog.requests)}</strong>
          {explanations.map((text) => (
            <p key={text}>{text}</p>
          ))}
          {sharedDirectories(dialog.requests, library.connected).map(({ kind, path, owners }) => {
            const names = owners.join(' / ')
            return (
              <p className="warning shared-directory" key={kind + path}>
                {kind === 'root'
                  ? t(
                      `${names} 共用全局目录，操作可能影响其他管理器中的包。`,
                      `${names} share a package directory. This change may affect another manager’s packages.`,
                    )
                  : t(
                      `${names} 共用命令目录，同名命令可能被覆盖或移除。`,
                      `${names} share a command directory. Matching commands may be overwritten or removed.`,
                    )}
                <code>{path}</code>
              </p>
            )
          })}
          {dialog.items ? (
            <BatchPreview items={dialog.items} requests={dialog.requests} />
          ) : (
            <div className="confirm-list">
              {req.kind === 'clearCache' ? (
                <>
                  <strong>{targetName(req, t)}</strong>
                  {req.files.map((f) => (
                    <code key={f.file}>{f.file}</code>
                  ))}
                </>
              ) : (
                dialog.requests.map((request) => {
                  const target = request.instance
                    ? library.connected.find(
                        (c) =>
                          c.manager.id === request.manager &&
                          c.inventory?.instance?.key === request.instance,
                      )?.inventory
                    : undefined
                  const path =
                    target?.packages.find((p) => p.key === requestKey(request))?.installed?.location ??
                    target?.instance?.root
                  return (
                    <div key={JSON.stringify(request)}>
                      <code>{command(request)}</code>
                      {request.source && (
                        <small className="review-path">
                          {request.source.name} · {request.source.url}
                        </small>
                      )}
                      {request.instance && (
                        <small className="review-path">
                          {path ??
                            t(
                              '安装位置已变更，请重新选择。',
                              'Installation changed. Choose the target again.',
                            )}
                        </small>
                      )}
                    </div>
                  )
                })
              )}
            </div>
          )}
          {client.mode.demo && (
            <small>{t('交互预览不会更改本机文件。', 'Preview leaves the system unchanged.')}</small>
          )}
        </Modal>
      )}
      {dialog?.kind === 'cancel' && (
        <Modal
          title={t('中止任务', 'Stop task')}
          icon={AlertTriangle}
          onClose={close}
          actions={actions(
            () => {
              void client.cancel(dialog.task.id).catch(fail)
              close()
            },
            t('中止', 'Stop'),
            true,
          )}
        >
          <p>{targetName(dialog.task.request, t)}</p>
          <p>
            {t(
              '强制结束执行中的进程可能留下未完成的安装，之后可能需要重新安装。',
              'Stopping a running command can leave an incomplete installation requiring repair.',
            )}
          </p>
        </Modal>
      )}
      {dialog?.kind === 'help' && (
        <Modal title={t('键盘快捷键', 'Keyboard shortcuts')} icon={Keyboard} onClose={close}>
          <div className="shortcuts">
            {[
              [
                'Ctrl+1 / 2 / 3',
                t('已安装 / 全部软件包 / 可更新', 'Installed / All packages / Updates'),
              ],
              [
                'Ctrl+4 – 8',
                t('任务、软件源、缓存、设置、关于', 'Tasks, sources, cache, settings, about'),
              ],
              ['Ctrl+J', t('打开下载面板', 'Open downloads')],
              ['Ctrl+F ↵', t('输入关键词后搜索所有选定来源', 'Search the selected sources')],
              ['Ctrl+Tab', t('下一个页面', 'Next page')],
              ['Ctrl+F   /', t('聚焦搜索', 'Focus search')],
              ['F5', t('刷新当前列表', 'Refresh current list')],
              ['↑   ↓', t('移动选择', 'Move selection')],
              ['Enter', t('显示详情', 'Show details')],
              ['Space', t('勾选当前行', 'Check row')],
              ['Ctrl / Shift', t('点击多选或连续选择', 'Click to toggle or select a range')],
              ['Ctrl+A', t('全选可见行', 'Select visible rows')],
              ['Del', t('卸载所选软件', 'Uninstall selected app')],
              ['Esc', t('关闭或取消选择', 'Dismiss or clear selection')],
            ].map(([key, label]) => (
              <div key={key}>
                <span>{label}</span>
                <kbd>{key}</kbd>
              </div>
            ))}
          </div>
          <p>
            {t('组合搜索示例', 'Example search')} <code>manager:scoop bucket:main is:held</code> ·{' '}
            <code>ecosystem:npm typescript</code>
          </p>
        </Modal>
      )}
      {dialog?.kind === 'details' && (
        <Modal
          wide
          icon={CodeXml}
          title={dialog.title}
          onClose={close}
          actions={
            dialog.text && (
              <Button icon={Clipboard} onClick={() => void copy(dialog.text ?? '')}>
                {t('复制内容', 'Copy details')}
              </Button>
            )
          }
        >
          <pre className="json" aria-busy={!dialog.error && !dialog.text}>
            {dialog.error ?? dialog.text ?? t('正在读取…', 'Loading…')}
          </pre>
        </Modal>
      )}
      {dialog?.kind === 'warnings' && (
        <Modal title={t('扫描提示', 'Scan warnings')} onClose={close} icon={FileWarning}>
          <div className="confirm-list">
            {warnings.map((w) => (
              <code key={w}>{w}</code>
            ))}
          </div>
        </Modal>
      )}
    </PilotContext.Provider>
  )
}

export function Loading({ error, retry }: { error?: string; retry?: () => void }) {
  return (
    <main className="loading" data-tauri-drag-region="">
      {desktop && (
        <div className="caption">
          <Tool
            label="关闭 / Close"
            icon={X}
            kind="quiet"
            className="close-app"
            onClick={() => void desktop?.close()}
          />
        </div>
      )}
      {error ? (
        <>
          <CircleAlert size={36} />
          <h2>Scoop Pilot</h2>
          <p>{error}</p>
          <Button icon={RefreshCw} onClick={retry}>
            重试 / Retry
          </Button>
        </>
      ) : (
        <>
          <img src={logo} width="52" height="52" alt="" draggable={false} />
          <h2>Scoop Pilot</h2>
          <LoaderCircle
            className="spin"
            size={20}
            aria-label="正在读取本机清单 / Reading local manifests"
          />
        </>
      )}
    </main>
  )
}
