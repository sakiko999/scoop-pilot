import {
  ArrowRight,
  ArrowUpCircle,
  Check,
  CircleAlert,
  CircleCheck,
  CloudSync,
  Copy,
  Download,
  Ellipsis,
  FileDown,
  FileUp,
  HelpCircle,
  LoaderCircle,
  Maximize,
  Minus,
  Moon,
  PanelTop,
  Pin,
  PinOff,
  RefreshCw,
  Search,
  ShieldCheck,
  Square,
  Sun,
  X,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { useEffect, useState } from 'react'
import logo from '../../resources/pilot.svg'
import { active, clock, eligible, isPackages } from '../lib/catalog.ts'
import { desktop, native } from '../lib/client.ts'
import { usePilot } from '../lib/context.ts'
import type { Page } from '../lib/types.ts'
import { pages, shortcuts } from '../lib/types.ts'
import { Menu, MenuItem, Tool } from './Base.tsx'

export function Titlebar({ onSearch, dark }: { onSearch: () => void; dark: boolean }) {
  const { prefs, query, page, t, configure, go, client, setQuery } = usePilot()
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
  const local = page === 'winget' || isPackages(page) || ['cache', 'tasks', 'buckets'].includes(page)
  const hint =
    page === 'winget'
      ? t('筛选 WinGet 软件，按 Enter 在线搜索', 'Filter WinGet apps, Enter to search online')
      : page === 'cache'
        ? t('搜索缓存文件或软件包', 'Search files or packages')
        : page === 'tasks'
          ? t('搜索任务、软件包或命令', 'Search tasks, packages or commands')
          : page === 'buckets'
            ? t('搜索软件源或仓库地址', 'Search buckets or repositories')
            : t('搜索软件包、版本或软件源', 'Search packages, versions or buckets')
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
            local ? setQuery(e.target.value) : go('discover', { query: e.target.value })
          }
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return
            if (e.key === 'Escape') {
              setQuery('')
              e.currentTarget.blur()
              e.stopPropagation()
            } else if (e.key === 'Enter') {
              if (page === 'winget' && query.trim()) {
                onSearch()
                return
              }
              e.currentTarget.blur()
              document.querySelector<HTMLElement>('.virtual-list')?.focus()
            }
          }}
        />
        {page === 'winget' && query.trim() && (
          <Tool
            label={t('在线搜索 WinGet', 'Search WinGet online')}
            icon={ArrowRight}
            kind="quiet"
            onClick={onSearch}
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

export function Nav({ children }: { children?: ReactNode }) {
  const {
    page,
    go,
    t,
    catalog,
    prefs,
    configure,
    jobs,
    submit,
    help,
    importList,
    exportList,
    refresh,
    refreshing,
  } = usePilot()
  const labels: Record<Page, string> = {
    packages: t('软件包', 'Packages'),
    discover: t('发现', 'Discover'),
    updates: t('更新', 'Updates'),
    winget: 'WinGet',
    tasks: t('任务', 'Tasks'),
    buckets: t('软件源', 'Buckets'),
    cache: t('缓存', 'Cache'),
    settings: t('设置', 'Settings'),
    about: t('关于', 'About'),
  }
  useEffect(() => {
    document
      .querySelector(`nav [data-page="${page}"]`)
      ?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [page])
  const running = jobs.filter(active).length
  const updates = catalog.packages.filter((p) => eligible(p, catalog)).length
  const syncing = jobs.some((j) => j.request.kind === 'sync' && active(j))
  return (
    <div className="nav-bar">
      <nav aria-label={t('主导航', 'Navigation')}>
        {pages.map((key) => (
          <button
            type="button"
            key={key}
            data-page={key}
            className={`tab${key === page ? ' current' : ''}`}
            aria-current={key === page ? 'page' : undefined}
            onClick={() => go(key)}
            title={`${labels[key]}  Ctrl+${shortcuts.indexOf(key) + 1}`}
          >
            {labels[key]}
            {((key === 'updates' && updates > 0) || (key === 'tasks' && running > 0)) && (
              <span className="nav-number">{key === 'tasks' ? running : updates}</span>
            )}
          </button>
        ))}
      </nav>
      <div className="toolbar">
        {children}
        {page !== 'about' && page !== 'settings' && (
          <>
            {children && <span className="tool-divider" />}
            <Tool
              icon={RefreshCw}
              busy={refreshing}
              label={
                page === 'winget'
                  ? t('刷新 WinGet (F5)', 'Refresh WinGet (F5)')
                  : t('刷新本地列表 (F5)', 'Refresh local catalog (F5)')
              }
              onClick={refresh}
            />
          </>
        )}
        <Menu label={t('更多选项', 'More options')} icon={Ellipsis}>
          {(close) => (
            <>
              {isPackages(page) && (
                <>
                  <MenuItem
                    icon={PanelTop}
                    checked={prefs.metrics}
                    onClick={() => {
                      close()
                      void configure({ metrics: !prefs.metrics })
                    }}
                  >
                    {t('显示概览', 'Show overview')}
                  </MenuItem>
                  <MenuItem
                    icon={Check}
                    checked={prefs.compact}
                    onClick={() => {
                      close()
                      void configure({ compact: !prefs.compact })
                    }}
                  >
                    {t('紧凑行高', 'Compact rows')}
                  </MenuItem>
                  <hr />
                </>
              )}
              <MenuItem
                icon={CloudSync}
                disabled={!catalog.environment.scoop || syncing}
                onClick={() => {
                  close()
                  submit([{ kind: 'sync' }])
                }}
              >
                {t('同步软件源', 'Sync buckets')}
              </MenuItem>
              <MenuItem
                icon={FileUp}
                disabled={!catalog.environment.scoop || !catalog.environment.powershell}
                onClick={() => {
                  close()
                  importList()
                }}
              >
                {t('导入 Scoopfile', 'Import Scoopfile')}
              </MenuItem>
              <MenuItem
                icon={FileDown}
                disabled={!catalog.packages.some((p) => p.installed)}
                onClick={() => {
                  close()
                  exportList()
                }}
              >
                {t('导出 Scoopfile', 'Export Scoopfile')}
              </MenuItem>
              <hr />
              <MenuItem
                icon={HelpCircle}
                hotkey="F1"
                onClick={() => {
                  close()
                  help()
                }}
              >
                {t('键盘快捷键', 'Keyboard shortcuts')}
              </MenuItem>
            </>
          )}
        </Menu>
      </div>
    </div>
  )
}
export function Footer({ showWarnings }: { showWarnings: () => void }) {
  const { catalog, client, t, go, jobs, refreshing, page, prefs } = usePilot()
  const { environment: env, packages, warnings } = catalog
  const pending = jobs.filter(active)
  const running = pending.find((j) => j.phase !== 'queued')
  const installed = packages.filter((p) => p.installed).length
  const updates = packages.filter((p) => eligible(p, catalog)).length
  return (
    <footer className="statusbar">
      <button className="tiny-badge" type="button" onClick={() => go('about')}>
        v{client.mode.version}
      </button>
      {client.mode.demo && <span className="preview-flag">{t('交互预览', 'Preview')}</span>}
      {page === 'winget' ? (
        <>
          <span>WinGet</span>
          <span className="footer-count">{t('社区源', 'Community source')} · winget</span>
          <button
            type="button"
            className="footer-extra"
            onClick={() => go('settings', { section: 'github-acceleration' })}
          >
            GHProxy · {prefs.ghproxyEnabled ? t('已开启', 'On') : t('已关闭', 'Off')}
          </button>
        </>
      ) : (
        <>
          <span className="footer-count">
            {t('已安装', 'Installed')} {installed}
          </span>
          <button type="button" onClick={() => go('updates')} className="footer-count">
            <ArrowUpCircle size={13} />
            {t('可更新', 'Updates')} {updates}
          </button>
          <span className="footer-extra">
            {t('软件源', 'Buckets')} {catalog.buckets.length}
          </span>
        </>
      )}
      {page !== 'winget' && warnings.length > 0 && (
        <button type="button" className="warning" onClick={showWarnings}>
          <CircleAlert size={13} />
          {warnings.length} {t('条扫描提示', 'warnings')}
        </button>
      )}
      {pending.length > 0 && (
        <button type="button" className="accent" onClick={() => go('tasks', { taskId: running?.id })}>
          <Download size={13} />
          {pending.length} {t('项任务', 'tasks')}
        </button>
      )}
      <span className="flex-gap" />
      {page !== 'winget' && (
        <span className="footer-extra">
          {t('扫描耗时', 'Scan')} {catalog.elapsedMs} ms
        </span>
      )}
      {page !== 'winget' && (
        <span className="tiny-badge">
          {refreshing ? (
            <LoaderCircle size={12} className="spin" />
          ) : (
            <i className={`dot${!env.scoop ? ' warning' : ''}`} />
          )}
          {refreshing
            ? t('扫描中', 'Scanning')
            : `${clock(catalog.scannedAt)} ${t('已刷新', 'refreshed')}`}
        </span>
      )}
      <button type="button" className="tiny-badge" onClick={() => go('settings')}>
        {env.admin ? <ShieldCheck size={13} /> : <CircleCheck size={13} />}
        {env.admin ? t('管理员', 'Admin') : t('标准权限', 'Standard user')}
      </button>
    </footer>
  )
}
