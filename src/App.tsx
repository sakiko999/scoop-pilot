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
import { useCallback, useEffect, useEffectEvent, useRef, useState } from 'react'
import logo from '../resources/pilot.svg'
import { Button, Modal, Tool } from './components/Base.tsx'
import { Footer, Titlebar } from './components/Chrome.tsx'
import { ImportList } from './components/ImportList.tsx'
import { active, command, isPackages, requestName, targetName } from './lib/catalog.ts'
import { desktop } from './lib/client.ts'
import type { Pilot } from './lib/context.ts'
import { PilotContext } from './lib/context.ts'
import { readScoopfile, type Scoopfile } from './lib/scoopfile.ts'
import type { Catalog, Client, Notice, Page, Request, Settings, Task, Translate } from './lib/types.ts'
import { pages, shortcuts } from './lib/types.ts'
import { Buckets } from './pages/Buckets.tsx'
import { Cache } from './pages/Cache.tsx'
import { Packages } from './pages/Packages.tsx'
import { About, Preferences } from './pages/Preferences.tsx'
import { Tasks } from './pages/Tasks.tsx'
import { WinGet, type WinGetSnapshot } from './pages/WinGet.tsx'

type Route = {
  page: Page
  query: string
  bucket?: string
  packageId?: string
  taskId?: number
  section?: 'github-acceleration'
  serial: number
  search?: { term: string }
}
type Dialog =
  | { kind: 'submit'; requests: Request[] }
  | { kind: 'cancel'; task: Task }
  | { kind: 'manifest'; id: string; text: string }
  | { kind: 'import'; file: Scoopfile; name: string }
  | { kind: 'help' }
  | { kind: 'warnings' }
type Initial = { client: Client; catalog: Catalog; settings: Settings; tasks: Task[] }
type Toast = { message: string; error: boolean; link?: number }
const needsConfirmation = (req: Request) =>
  ['uninstall', 'cleanup', 'removeBucket', 'clearCache', 'addBucket', 'installMdm'].includes(req.kind) ||
  (req.kind === 'reset' && !!req.version) ||
  ['wingetInstall', 'wingetUpgrade', 'wingetUninstall', 'wingetPin', 'wingetUnpin'].includes(req.kind)

function description(req: Request, t: Translate) {
  switch (req.kind) {
    case 'uninstall':
      return t(
        '将移除程序和快捷方式，保留 Scoop 管理的持久化数据。',
        'Remove the app and shortcuts. Scoop persist data will be kept.',
      )
    case 'cleanup':
      return t(
        '删除非当前版本的文件。清理后无法再切换到这些版本。',
        'Remove all other installed versions. They will no longer be available for rollback.',
      )
    case 'clearCache':
      return t(
        '仅删除下列缓存文件，不影响已安装的软件。此操作无法撤销。',
        'Only the listed downloads will be removed. Installed apps are unaffected. This cannot be undone.',
      )
    case 'addBucket':
      return t(
        '此软件源中的安装脚本可以在本机执行。请确认仓库来自可信来源。',
        'Manifests can execute installation scripts. Add only repositories you trust.',
      )
    case 'removeBucket':
      return t(
        '已安装的软件会保留。重新添加此源之前，相关软件可能无法获得更新。',
        'Installed apps remain. Updates may be unavailable until this bucket is added again.',
      )
    case 'wingetPin':
      return t(
        '将在 WinGet 中锁定当前版本，阻止单独和批量升级。软件自身的自动更新仍可能生效。',
        'This blocking pin prevents individual and bulk upgrades through WinGet. Apps may still update themselves.',
      )
    case 'wingetUnpin':
      return t(
        '将移除此软件在 WinGet 中的锁定规则，包括已有的版本范围。解除后不会立即升级。',
        'This removes the WinGet pin, including any version constraint. The app will stay at its current version.',
      )
    case 'wingetUninstall':
      return t(
        'WinGet 将运行此程序的卸载器。请先保存工作，卸载器可能同时移除程序数据。',
        'WinGet will run the uninstaller. Save your work first. Application data may be removed.',
      )
    case 'wingetInstall':
    case 'wingetUpgrade':
      return t(
        '将使用 WinGet 社区源并接受下列软件包和来源的协议。请先在软件详情中核对发布者和许可。安装时可能需要管理员授权。',
        'This uses the WinGet community source and accepts the listed packages’ and source agreements. Check the publisher and license in Details. Windows may ask for administrator approval.',
      )
    case 'installMdm':
      return t(
        '将使用 WinGet 安装并接受其软件包和来源协议。请先阅读相关协议。',
        'This uses WinGet and accepts the package and source agreements. Review them before confirming.',
      )
    case 'reset':
      return t(
        'Scoop 将切换当前版本并重新创建命令链接。',
        'Scoop will switch the current version and rebuild shims.',
      )
    default:
      return t(
        '将按以下顺序逐项执行。可在任务页查看进度和日志。',
        'The following actions will run one at a time. View progress and logs in Tasks.',
      )
  }
}

export function App({ initial }: { initial: Initial }) {
  const { client } = initial
  const [catalog, setCatalog] = useState(initial.catalog)
  const [prefs, setPrefs] = useState(initial.settings)
  const [jobs, setJobs] = useState(initial.tasks)
  const [route, navigate] = useState<Route>({ page: 'packages', query: '', serial: 0 })
  const [toast, setToast] = useState<Toast | null>(null)
  const [dialog, show] = useState<Dialog | null>(null)
  const [refreshing, setRefreshing] = useState(false)
  const [wingetRefresh, refreshWinGet] = useState(0)
  const [wingetCache, cacheWinGet] = useState<WinGetSnapshot>()
  const [submitting, setSubmitting] = useState(false)
  const [darkSystem, system] = useState(matchMedia('(prefers-color-scheme: dark)').matches)
  const dark = prefs.theme === 'dark' || (prefs.theme === 'system' && darkSystem)
  const t: Translate = useCallback((zh, en) => (prefs.language === 'zh-CN' ? zh : en), [prefs.language])
  const { page, query } = route
  const jobsRef = useRef(jobs)
  const [speeds, setSpeeds] = useState(() => Array<number>(60).fill(0))
  const live = jobs.some((task) => active(task) && !!task.progress?.speed) || speeds.some(Boolean)
  useEffect(() => {
    if (!live) return
    const timer = setInterval(() => {
      const speed = jobsRef.current
        .filter(active)
        .reduce((total, task) => total + (task.progress?.speed ?? 0), 0)
      setSpeeds((values) => [...values.slice(1), speed])
    }, 1000)
    return () => clearInterval(timer)
  }, [live])
  const updateRef = useRef({ catalog: 0, tasks: 0 })
  const tell = useCallback((message: string, error = false) => setToast({ message, error }), [])
  const fail = useCallback(
    (error: unknown) => tell(error instanceof Error ? error.message : String(error), true),
    [tell],
  )
  const go: Pilot['go'] = useCallback((page, options = {}) => {
    show(null)
    navigate((prev) => ({
      page,
      query: '',
      ...options,
      serial: prev.serial + 1,
      search: page === 'winget' && options.query ? { term: options.query } : undefined,
    }))
  }, [])
  const setQuery = (query: string) => navigate((r) => ({ ...r, query }))
  const refresh = useCallback(() => {
    if (page === 'winget') refreshWinGet((v) => v + 1)
    setRefreshing(true)
    client.refresh().catch((e) => {
      setRefreshing(false)
      fail(e)
    })
  }, [client, fail, page])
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
      const complete = next.find(
        (j) => !active(j) && jobsRef.current.some((old) => j.id === old.id && active(old)),
      )
      if (complete && (complete.phase === 'failed' || !next.some(active))) {
        const failed = complete.phase === 'failed'
        const result = failed
          ? t('失败', 'failed')
          : complete.phase === 'cancelled'
            ? t('已取消', 'cancelled')
            : t('已完成', 'completed')
        setToast({
          message:
            targetName(complete.request, t) +
            ' · ' +
            requestName(complete.request.kind, t) +
            ' ' +
            result,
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
      if (page !== 'winget' && !document.hidden && !jobsRef.current.some(active)) refresh()
    }, prefs.refreshMinutes * 60000)
    return () => clearInterval(id)
  }, [prefs.refreshMinutes, refresh, page])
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
      } else if (ctrl && /^[1-9]$/.test(key)) {
        event.preventDefault()
        go(shortcuts[Number(key) - 1])
      } else if (ctrl && key === 'tab') {
        event.preventDefault()
        go(pages[(pages.indexOf(page) + (event.shiftKey ? -1 : 1) + pages.length) % pages.length])
      }
    }
    window.addEventListener('keydown', handle)
    return () => window.removeEventListener('keydown', handle)
  }, [page, go, refresh])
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
  const submit = (requests: Request[]) => {
    if (!requests.length) return
    if (requests.length > 1 || requests.some(needsConfirmation)) show({ kind: 'submit', requests })
    else void enqueue(requests)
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
    catalog,
    jobs,
    speeds,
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
    manifest: (id) =>
      void client
        .manifest(id)
        .then((text) => show({ kind: 'manifest', id, text }))
        .catch(fail),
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
  const destructive =
    req && ['removeBucket', 'cleanup', 'uninstall', 'clearCache', 'wingetUninstall'].includes(req.kind)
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
        <Titlebar
          dark={dark}
          onSearch={() => navigate((r) => ({ ...r, search: { term: r.query.trim() } }))}
        />
        {isPackages(page) ? (
          <Packages key={route.serial} initialBucket={route.bucket} initialItem={route.packageId} />
        ) : page === 'winget' ? (
          <WinGet
            key={route.serial}
            search={route.search}
            refreshId={wingetRefresh}
            cached={wingetCache}
            remember={cacheWinGet}
          />
        ) : page === 'tasks' ? (
          <Tasks key={route.serial} initialTask={route.taskId} />
        ) : page === 'buckets' ? (
          <Buckets />
        ) : page === 'cache' ? (
          <Cache />
        ) : page === 'settings' ? (
          <Preferences section={route.section} />
        ) : (
          <About />
        )}
        <Footer showWarnings={() => show({ kind: 'warnings' })} />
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
      {toast && (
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
          icon={destructive ? AlertTriangle : CheckCircle2}
          title={
            req.kind === 'reset' && req.version
              ? t('切换版本', 'Switch version')
              : requestName(req.kind, t) +
                (dialog.requests.length > 1 ? ` · ${dialog.requests.length}` : '')
          }
          actions={actions(() => void enqueue(dialog.requests), t('确认', 'Confirm'), !!destructive)}
        >
          <p>{description(req, t)}</p>
          <div className="confirm-list">
            {req.kind === 'clearCache' ? (
              <>
                <strong>{targetName(req, t)}</strong>
                {req.files.map((f) => (
                  <code key={f.file}>{f.file}</code>
                ))}
              </>
            ) : (
              dialog.requests.map((request) => (
                <code key={JSON.stringify(request)}>{command(request)}</code>
              ))
            )}
          </div>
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
              ['Ctrl+1 – 8', t('切换页面', 'Switch pages')],
              ['Ctrl+9', 'WinGet'],
              ['Ctrl+F ↵', t('在 WinGet 页在线搜索', 'Search online on WinGet')],
              ['Ctrl+Tab', t('下一个页面', 'Next page')],
              ['Ctrl+F   /', t('聚焦搜索', 'Focus search')],
              ['F5', t('刷新当前列表', 'Refresh current list')],
              ['↑   ↓', t('移动选择', 'Move selection')],
              ['Enter', t('显示详情', 'Show details')],
              ['Space', t('勾选当前行', 'Check row')],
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
            {t('组合搜索示例', 'Example search')} <code>bucket:main arch:64bit is:held</code>
          </p>
        </Modal>
      )}
      {dialog?.kind === 'manifest' && (
        <Modal
          wide
          icon={CodeXml}
          title={`${dialog.id} · JSON`}
          onClose={close}
          actions={
            <Button icon={Clipboard} onClick={() => void copy(dialog.text)}>
              {t('复制清单', 'Copy manifest')}
            </Button>
          }
        >
          <pre className="json">{dialog.text}</pre>
        </Modal>
      )}
      {dialog?.kind === 'warnings' && (
        <Modal title={t('扫描提示', 'Scan warnings')} onClose={close} icon={FileWarning}>
          <div className="confirm-list">
            {catalog.warnings.map((w) => (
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
