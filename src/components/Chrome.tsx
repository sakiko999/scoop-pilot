import {
  ArrowRight,
  Boxes,
  CircleAlert,
  CircleCheck,
  Copy,
  Database,
  Download,
  Inbox,
  Info,
  ListTodo,
  LoaderCircle,
  Maximize,
  Minus,
  Moon,
  Pin,
  PinOff,
  RefreshCw,
  Search,
  Settings2,
  ShieldCheck,
  Square,
  Sun,
  X,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { useEffect, useState } from 'react'
import logo from '../../resources/pilot.svg'
import { active, clock, searchText } from '../lib/catalog.ts'
import { desktop, native } from '../lib/client.ts'
import { usePilot } from '../lib/context.ts'
import type { Page } from '../lib/types.ts'
import { pages, shortcuts } from '../lib/types.ts'
import { Tool } from './Base.tsx'

export function Titlebar({ dark }: { dark: boolean }) {
  const {
    prefs,
    query,
    page,
    t,
    configure,
    go,
    client,
    setQuery,
    searchOnline,
    online: onlineManagers,
    view,
  } = usePilot()
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    if (!desktop) return
    const check = () => void desktop?.isMaximized().then(setMaximized)
    check()
    const unlisten = desktop.onResized(check)
    return () => {
      void unlisten.then((off) => off())
    }
  }, [])
  const online = onlineManagers.length > 0
  const canSubmit = page === 'packages' && (view === 'installed' || online)
  const local = page !== 'settings' && page !== 'about'
  const hint = canSubmit
    ? online
      ? t('搜索软件包，按 Enter 在线搜索', 'Filter packages, Enter to search online')
      : t('搜索软件包，按 Enter 搜索全部软件包', 'Filter packages, Enter to search all packages')
    : page === 'downloads'
      ? t('搜索下载文件、软件包或下载器', 'Search files, packages or downloaders')
      : page === 'packages' && view === 'updates'
        ? t('筛选可更新的软件包', 'Filter updates')
        : page === 'cache'
          ? t('搜索缓存文件或软件包', 'Search files or packages')
          : page === 'tasks'
            ? t('搜索任务、软件包或命令', 'Search tasks, packages or commands')
            : page === 'buckets'
              ? t('搜索软件源或仓库地址', 'Search buckets or repositories')
              : t('搜索软件包、版本或来源', 'Search packages, versions or sources')
  return (
    <header className="titlebar" data-tauri-drag-region="">
      <div className="wordmark" data-tauri-drag-region="">
        <img src={logo} width="24" height="24" draggable={false} alt="" />
        Scoop Pilot
      </div>
      <label className="search-box">
        <Search size={17} />
        <input
          id="search"
          aria-label={hint}
          placeholder={hint}
          value={query}
          spellCheck={false}
          onChange={(e) =>
            local ? setQuery(e.target.value) : go('packages', { query: e.target.value })
          }
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return
            if (e.key === 'Escape') {
              setQuery('')
              e.currentTarget.blur()
              e.stopPropagation()
            } else if (e.key === 'Enter') {
              if (canSubmit && searchText(query)) {
                searchOnline()
                if (!online)
                  requestAnimationFrame(() =>
                    document.querySelector<HTMLElement>('.virtual-list')?.focus(),
                  )
                return
              }
              e.currentTarget.blur()
              document.querySelector<HTMLElement>('.virtual-list')?.focus()
            }
          }}
        />
        {canSubmit && searchText(query) && (
          <Tool
            label={online ? t('在线搜索', 'Search online') : t('搜索全部软件包', 'Search all packages')}
            icon={ArrowRight}
            kind="quiet"
            onClick={searchOnline}
          />
        )}
        {query ? (
          <Tool
            label={t('清空搜索', 'Clear search')}
            icon={X}
            kind="quiet"
            onClick={() => setQuery('')}
          />
        ) : (
          <kbd>Ctrl+F</kbd>
        )}
      </label>
      <div className="caption">
        {client.mode.demo && (
          <Tool
            label={dark ? t('切换浅色', 'Switch to light') : t('切换深色', 'Switch to dark')}
            icon={dark ? Sun : Moon}
            kind="quiet"
            onClick={() => void configure({ theme: dark ? 'light' : 'dark' })}
          />
        )}
        {native ? (
          <>
            {!client.mode.demo && (
              <Tool
                icon={prefs.pinned ? PinOff : Pin}
                selected={prefs.pinned}
                label={prefs.pinned ? t('取消置顶', 'Unpin') : t('窗口置顶', 'Always on top')}
                kind="quiet"
                onClick={() => void configure({ pinned: !prefs.pinned })}
              />
            )}
            <Tool
              label={t('最小化', 'Minimize')}
              icon={Minus}
              kind="quiet"
              onClick={() => void desktop?.minimize()}
            />
            <Tool
              label={maximized ? t('还原', 'Restore') : t('最大化', 'Maximize')}
              icon={maximized ? Copy : Square}
              kind="quiet"
              onClick={() => void desktop?.toggleMaximize()}
            />
            <Tool
              label={t('关闭窗口', 'Close window')}
              icon={X}
              kind="quiet"
              className="close-app"
              onClick={() => void desktop?.close()}
            />
          </>
        ) : (
          <Tool
            label={t('切换全屏', 'Toggle full screen')}
            icon={Maximize}
            kind="quiet"
            onClick={() => {
              if (document.fullscreenElement) void document.exitFullscreen()
              else void document.documentElement.requestFullscreen()
            }}
          />
        )}
      </div>
    </header>
  )
}

const icons = {
  packages: Boxes,
  tasks: ListTodo,
  downloads: Download,
  buckets: Inbox,
  cache: Database,
  settings: Settings2,
  about: Info,
}

function usePageNames() {
  const { t } = usePilot()
  const labels: Record<Page, string> = {
    packages: t('软件包', 'Packages'),
    downloads: t('下载', 'Downloads'),
    tasks: t('任务', 'Tasks'),
    buckets: t('软件源', 'Sources'),
    cache: t('缓存', 'Cache'),
    settings: t('设置', 'Settings'),
    about: t('关于', 'About'),
  }
  return labels
}

export function Navigation() {
  const { t, page, go, jobs } = usePilot()
  const labels = usePageNames()
  useEffect(() => {
    document
      .querySelector(`nav [data-page="${page}"]`)
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [page])
  const running = jobs.filter(active).length
  const downloading = jobs.some((task) => task.phase === 'downloading')
  return (
    <nav aria-label={t('主导航', 'Navigation')}>
      {pages.map((key) => {
        const Icon = icons[key]
        return (
          <button
            type="button"
            key={key}
            data-page={key}
            className={`tab${key === page ? ' current' : ''}`}
            aria-current={key === page ? 'page' : undefined}
            onClick={() => go(key)}
            title={`${labels[key]}  ${shortcuts[key]}`}
            aria-label={labels[key]}
          >
            <Icon size={20} strokeWidth={1.75} />
            <span>{labels[key]}</span>
            {key === 'tasks' && running > 0 && (
              <span className="nav-number" aria-hidden="true">
                {running}
              </span>
            )}
            {key === 'downloads' && downloading && <i className="nav-live" aria-hidden="true" />}
          </button>
        )
      })}
    </nav>
  )
}

export function Toolbar({
  children,
  start,
  action,
}: {
  children?: ReactNode
  start?: ReactNode
  action?: ReactNode
}) {
  const { page, t, library, refresh, refreshing } = usePilot()
  const labels = usePageNames()
  return (
    <div className="page-bar">
      {start ?? <h1>{labels[page]}</h1>}
      <div className="toolbar">
        {children}
        {['packages', 'buckets', 'cache'].includes(page) && (
          <Tool
            icon={RefreshCw}
            busy={refreshing || library.loading}
            label={t('刷新软件包列表 (F5)', 'Refresh package lists (F5)')}
            onClick={refresh}
          />
        )}
        {action}
      </div>
    </div>
  )
}
export function Footer({ showWarnings, warnings }: { showWarnings: () => void; warnings: string[] }) {
  const { catalog, client, t, go, jobs, refreshing, library, prefs } = usePilot()
  const { environment: env } = catalog
  const loading = refreshing || library.loading
  const pending = jobs.filter(active)
  const running = pending.find((j) => j.phase !== 'queued')
  const checkedAt = Math.max(
    catalog.scannedAt,
    ...library.connected.map((c) => c.inventory?.checkedAt ?? 0),
  )
  return (
    <footer className="statusbar">
      <button className="tiny-badge" type="button" onClick={() => go('about')}>
        v{client.mode.version}
      </button>
      {client.mode.demo && <span className="preview-flag">{t('交互预览', 'Preview')}</span>}
      <button
        type="button"
        className="footer-extra"
        onClick={() => go('settings', { section: 'package-managers' })}
      >
        {t('包管理器', 'Managers')} {library.connected.length}
      </button>
      {warnings.length > 0 && (
        <button type="button" className="warning" onClick={showWarnings}>
          <CircleAlert size={13} />
          {warnings.length} {t('条扫描提示', 'warnings')}
        </button>
      )}
      {pending.length > 0 && (
        <button type="button" className="accent" onClick={() => go('tasks', { taskId: running?.id })}>
          <ListTodo size={13} />
          {pending.length} {t('项任务', 'tasks')}
        </button>
      )}
      <span className="flex-gap" />
      <button
        type="button"
        className="footer-extra"
        onClick={() => go('settings', { section: 'github-acceleration' })}
      >
        GHProxy · {prefs.ghproxyEnabled ? t('已开启', 'On') : t('已关闭', 'Off')}
      </button>
      <span className="tiny-badge">
        {loading ? (
          <LoaderCircle size={12} className="spin" />
        ) : (
          <i className={`dot${!library.connected.length || warnings.length ? ' warning' : ''}`} />
        )}
        {loading ? t('扫描中', 'Scanning') : `${clock(checkedAt)} ${t('已刷新', 'refreshed')}`}
      </span>
      <button type="button" className="tiny-badge" onClick={() => go('settings')}>
        {env.admin ? <ShieldCheck size={13} /> : <CircleCheck size={13} />}
        {env.admin ? t('管理员', 'Admin') : t('标准权限', 'Standard user')}
      </button>
    </footer>
  )
}
