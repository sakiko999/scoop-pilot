import {
  ArrowDown,
  ArrowUp,
  ArrowUpCircle,
  CheckCircle2,
  CloudSync,
  Download,
  ExternalLink,
  LoaderCircle,
  LockKeyhole,
  PackageSearch,
  RefreshCw,
  Search,
  TriangleAlert,
} from 'lucide-react'
import type { KeyboardEvent } from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Button, CheckBox, Empty, Segment, Tool } from '../components/Base.tsx'
import { Nav } from '../components/Chrome.tsx'
import { PackageIcon } from '../components/Icon.tsx'
import { VirtualList } from '../components/VirtualList.tsx'
import { WinGetPanel } from '../components/WinGetPanel.tsx'
import { active } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import type { WinGetCatalog, WinGetSearch } from '../lib/types.ts'
import type { WinGetSort, WinGetView } from '../lib/winget.ts'
import { appIcon, rowAction, wingetRows } from '../lib/winget.ts'

export type WinGetSnapshot = { exe: string; task: number; data: WinGetCatalog }
type WinGetProps = {
  search?: { term: string }
  refreshId: number
  cached?: WinGetSnapshot
  remember: (snapshot: WinGetSnapshot) => void
}

export function WinGet({ search, refreshId, cached, remember }: WinGetProps) {
  const { t, catalog, prefs, client, jobs, query, setQuery, refresh, open, submit } = usePilot()
  const [view, changeView] = useState<WinGetView>('installed')
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState('')
  const [online, results] = useState<{ term: string; data?: WinGetSearch; error?: string } | null>(null)
  const [chosen, choose] = useState<string | null>(null)
  const [marked, mark] = useState<Set<string>>(new Set())
  const [sort, sortBy] = useState<{ key: WinGetSort; reverse: boolean }>({
    key: 'state',
    reverse: false,
  })
  const [narrow, setNarrow] = useState(window.innerWidth < 780)
  const [focus, focusRow] = useState(-1)
  const generation = useRef(0)
  const exe = catalog.environment.winget
  const jobsForWinGet = jobs.filter(
    (job) => job.request.kind.startsWith('winget') || job.request.kind === 'installMdm',
  )
  const running = jobsForWinGet.filter(active)
  const pending = running.length > 0
  const settled = jobsForWinGet.find((job) => !active(job))?.id ?? 0
  // Show the last successful list immediately on tab switches, read-only
  // until WinGet has refreshed it. Never reuse it across an intervening task.
  const [inventory, setInventory] = useState<WinGetCatalog | null>(() =>
    cached && cached.exe === exe && !pending && cached.task === settled ? cached.data : null,
  )
  const busyIds = new Set(running.map((job) => ('id' in job.request ? job.request.id : '')))
  const clear = useCallback(() => {
    choose(null)
    mark(new Set())
    focusRow(-1)
  }, [])
  useEffect(() => {
    const resize = () => setNarrow(window.innerWidth < 780)
    window.addEventListener('resize', resize)
    return () => window.removeEventListener('resize', resize)
  }, [])
  // biome-ignore lint/correctness/useExhaustiveDependencies: F5 and a completed task invalidate the local WinGet snapshot.
  useEffect(() => {
    if (!exe || pending) {
      setLoading(false)
      return
    }
    let current = true
    setLoading(true)
    setError('')
    void client
      .wingetList()
      .then((next) => {
        if (!current) return
        setInventory(next)
        remember({ exe, task: settled, data: next })
      })
      .catch((err) => {
        if (current) setError(String(err))
      })
      .finally(() => {
        if (current) setLoading(false)
      })
    return () => {
      current = false
    }
  }, [exe, client, pending, settled, refreshId, remember])
  const find = useCallback(
    async (value: string) => {
      const term = value.trim()
      if (!exe || !term) return
      const ticket = ++generation.current
      clear()
      changeView('search')
      if (term.startsWith('-') || term.length > 160) {
        results({
          term,
          error: t(
            '请输入不以连字符开头的名称或 ID，最多 160 个字符。',
            'Enter a name or ID up to 160 characters without a leading dash.',
          ),
        })
        return
      }
      results({ term })
      try {
        const data = await client.wingetSearch(term)
        if (ticket === generation.current) results({ term, data })
      } catch (err) {
        if (ticket === generation.current) results({ term, error: String(err) })
      }
    },
    [exe, client, clear, t],
  )
  const submitted = useRef<typeof search>(undefined)
  useEffect(() => {
    if (exe && search && submitted.current !== search) {
      submitted.current = search
      void find(search.term)
    }
  }, [search, exe, find])
  const previousQuery = useRef(query)
  useEffect(() => {
    if (query !== previousQuery.current) clear()
    previousQuery.current = query
  }, [clear, query])
  const queryOnline = view === 'search'
  const displayed = queryOnline && online?.term === query.trim() ? online : null
  // F5 and a completed source update may repeat the last submitted search.
  // Never send partially edited input or queries from a different tab.
  const synced = jobsForWinGet.find(
    (job) => job.request.kind === 'wingetSync' && job.phase === 'succeeded',
  )?.id
  const lastRefresh = useRef({ refreshId, synced })
  const submittedTerm = displayed?.term
  useEffect(() => {
    const previous = lastRefresh.current
    lastRefresh.current = { refreshId, synced }
    if (submittedTerm && (refreshId !== previous.refreshId || (synced && synced !== previous.synced)))
      void find(submittedTerm)
  }, [refreshId, synced, submittedTerm, find])
  const searching = !!displayed && !displayed.data && !displayed.error
  const rows = useMemo(
    () =>
      wingetRows(
        inventory?.packages ?? [],
        displayed?.data?.packages ?? [],
        view,
        queryOnline ? '' : query,
        sort.key,
        sort.reverse,
      ),
    [inventory, displayed, view, queryOnline, query, sort],
  )
  const setView = (next: WinGetView) => {
    if (next === 'search' && query.trim()) {
      void find(query)
      return
    }
    if (next === 'search') document.getElementById('search')?.focus()
    setQuery('')
    changeView(next)
    clear()
  }
  const item = rows.find((row) => row.id === chosen)
  const pick = (i: number) => {
    choose(rows[i]?.id ?? null)
    focusRow(i)
  }
  const checkedAction = queryOnline ? 'wingetInstall' : 'wingetUpgrade'
  const batch = rows.filter((row) => rowAction(row) === checkedAction && !busyIds.has(row.id))
  const eligible = new Set(batch)
  const checked = batch.filter((row) => marked.has(row.id))
  const all = checked.length > 0 && checked.length === batch.length
  const selectAll = () => mark(new Set(all ? [] : batch.map((row) => row.id)))
  const check = (id: string) =>
    mark((prev) => {
      const next = new Set(prev)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  const disabled = !inventory || loading || !!error
  const upgraded = inventory?.packages.filter((p) => !p.pin && !p.multiple && p.available).length ?? 0
  const ignored = queryOnline ? displayed?.data?.ignored : inventory?.ignored
  const keyboard = (e: KeyboardEvent<HTMLElement>) => {
    if (e.nativeEvent.isComposing || e.target !== e.currentTarget || !rows.length) return
    const i = Math.max(
      rows.findIndex((row) => row.id === chosen),
      0,
    )
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      pick(!item ? 0 : Math.max(0, Math.min(rows.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1))))
    } else if (e.key === 'Home') pick(0)
    else if (e.key === 'End') pick(rows.length - 1)
    else if (e.key === 'Escape') clear()
    else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a' && !disabled) selectAll()
    else if (e.key === ' ' && item && !disabled && eligible.has(item)) check(item.id)
    else if (e.key === 'Enter') pick(i)
    else if (e.key === 'Delete' && item?.current && !item.multiple && !busyIds.has(item.id) && !disabled)
      submit([{ kind: 'wingetUninstall', id: item.id }])
    else return
    e.preventDefault()
  }
  const order = (key: WinGetSort, label: string) => (
    <button
      type="button"
      onClick={() => {
        focusRow(-1)
        sortBy({ key, reverse: key === sort.key && !sort.reverse })
      }}
      className={sort.key === key ? 'sorting' : ''}
    >
      {label}
      {key === sort.key && (sort.reverse ? <ArrowDown size={13} /> : <ArrowUp size={13} />)}
    </button>
  )
  const sync = () => submit([{ kind: 'wingetSync' }])
  const more = !!displayed?.data?.limited
  return (
    <>
      <Nav>
        <Tool
          icon={CloudSync}
          label={t('更新 WinGet 源', 'Update WinGet source')}
          disabled={!exe || pending || loading}
          onClick={sync}
        />
        <Tool
          icon={ExternalLink}
          label={t('WinGet 官方文档', 'WinGet documentation')}
          onClick={() => open({ kind: 'winget' })}
        />
      </Nav>
      {!exe ? (
        <section className="workspace surface onboarding">
          <div className="welcome">
            <div className="welcome-icon">
              <PackageIcon name="microsoft-windows-icon" size={32} />
            </div>
            <h1>{t('连接到 WinGet', 'Connect to WinGet')}</h1>
            <p>
              {t(
                '未检测到 winget.exe。安装或更新 Microsoft 应用安装程序，确认应用执行别名已开启，再刷新此页。',
                'WinGet was not detected. Install or update Microsoft App Installer, enable its app execution alias, then refresh.',
              )}
            </p>
            <div className="button-row">
              <Button kind="primary" icon={ExternalLink} onClick={() => open({ kind: 'winget' })}>
                {t('查看安装说明', 'Setup guide')}
              </Button>
              <Button icon={RefreshCw} onClick={refresh}>
                {t('重新检测', 'Detect again')}
              </Button>
            </div>
          </div>
        </section>
      ) : (
        <main className="workspace surface wing-workspace">
          <div className="package-list wing-list">
            <div className="wing-tabs">
              <Segment label={t('WinGet 软件范围', 'WinGet view')}>
                <Button selected={view === 'installed'} onClick={() => setView('installed')}>
                  {t('已安装', 'Installed')} {inventory?.packages.length ?? ''}
                </Button>
                <Button selected={view === 'upgrades'} onClick={() => setView('upgrades')}>
                  {t('可升级', 'Upgrades')} {inventory ? upgraded : ''}
                </Button>
                <Button selected={queryOnline} icon={Search} onClick={() => setView('search')}>
                  {t('在线搜索', 'Search online')}
                </Button>
              </Segment>
              <span className="flex-gap" />
              {(loading || searching) && (
                <LoaderCircle className="spin" size={15} aria-label={t('读取中', 'Loading')} />
              )}
              {!!batch.length && (!queryOnline || !!checked.length) && (
                <Button
                  icon={queryOnline ? Download : ArrowUpCircle}
                  disabled={disabled}
                  className="wing-batch"
                  kind={checked.length ? 'primary' : 'quiet'}
                  onClick={() => {
                    submit(
                      (checked.length ? checked : batch).map((row) => ({
                        kind: checkedAction,
                        id: row.id,
                      })),
                    )
                  }}
                >
                  {queryOnline
                    ? t('安装所选', 'Install selected')
                    : checked.length
                      ? t('升级所选', 'Upgrade selected')
                      : query.trim()
                        ? t('升级匹配项', 'Upgrade matches')
                        : t('全部升级', 'Upgrade all')}{' '}
                  ({checked.length || batch.length})
                </Button>
              )}
            </div>
            {error || inventory?.warning || ignored || more ? (
              <div className="wing-notice">
                <TriangleAlert size={15} />
                <span>
                  {error ||
                    inventory?.warning ||
                    (more
                      ? t(
                          '仅显示前 200 个结果，可输入更完整的 ID 缩小范围。',
                          'Showing up to 200 results. Enter a more specific ID.',
                        )
                      : t(
                          `已跳过 ${ignored} 条无法识别的记录。`,
                          `Skipped ${ignored} unrecognized entries.`,
                        ))}
                </span>
                {(error || inventory?.warning) && (
                  <Button kind="quiet" onClick={refresh} icon={RefreshCw}>
                    {t('重试', 'Retry')}
                  </Button>
                )}
              </div>
            ) : null}
            {rows.length ? (
              <>
                <div className="wing-grid header-grid">
                  <CheckBox
                    disabled={!batch.length || disabled}
                    label={t('全选可操作的软件', 'Select eligible packages')}
                    checked={all}
                    mixed={!!checked.length && !all}
                    toggle={selectAll}
                  />
                  <div className="wing-cols">
                    {order('name', t('名称', 'Name'))}
                    {order('id', t('软件 ID', 'Package ID'))}
                    {order('current', t('当前版本', 'Installed'))}
                    {order('latest', t('可用版本', 'Available'))}
                    {order('state', t('状态', 'Status'))}
                  </div>
                </div>
                <VirtualList
                  items={rows}
                  reset={`${view}-${query}-${sort.key}-${sort.reverse}`}
                  focusIndex={focus}
                  rowKey={(row) => row.id}
                  height={prefs.compact ? 40 : 48}
                  label={t('WinGet 软件列表', 'WinGet package list')}
                  onKeyDown={keyboard}
                  render={(row, i) => {
                    const selected = row.id === item?.id
                    const waiting = busyIds.has(row.id)
                    const selectedAction = marked.has(row.id) && eligible.has(row)
                    return (
                      <div
                        className={`wing-grid package-row${selected ? ' selected' : ''}${selectedAction ? ' marked' : ''}`}
                      >
                        <CheckBox
                          label={`${t('选择', 'Select')} ${row.id}`}
                          checked={selectedAction}
                          disabled={disabled || !eligible.has(row)}
                          toggle={() => check(row.id)}
                        />
                        <button
                          type="button"
                          className="wing-cols"
                          aria-pressed={selected}
                          aria-label={row.id}
                          onClick={(e) => {
                            if (e.ctrlKey || e.metaKey) {
                              if (!disabled && eligible.has(row)) check(row.id)
                              return
                            }
                            if (selected) clear()
                            else pick(i)
                            e.currentTarget
                              .closest<HTMLElement>('.virtual-list')
                              ?.focus({ preventScroll: true })
                          }}
                        >
                          <span className="wing-name">
                            <PackageIcon name={appIcon(row.id)} size={21} />
                            <span>
                              <b title={row.name}>{row.name}</b>
                              <small>{row.id}</small>
                            </span>
                          </span>
                          <span title={row.id}>{row.id}</span>
                          <span title={row.current ?? ''}>{row.current ?? '—'}</span>
                          <span className={row.update ? 'accent' : ''} title={row.latest ?? ''}>
                            {row.latest ?? '—'}
                          </span>
                          <span
                            className={`wing-state ${row.update ? 'accent' : row.multiple ? 'warning' : ''}`}
                          >
                            {waiting ? (
                              <>
                                <LoaderCircle className="spin" size={13} />
                                {t('处理中', 'Pending')}
                              </>
                            ) : row.multiple ? (
                              <>
                                <TriangleAlert size={14} />
                                {t('多版本', 'Multiple')}
                              </>
                            ) : row.pin ? (
                              <>
                                <LockKeyhole size={13} />
                                {t('已锁定', 'Pinned')}
                              </>
                            ) : row.update ? (
                              <>
                                <ArrowUpCircle size={14} />
                                {t('可升级', 'Upgrade')}
                              </>
                            ) : row.current ? (
                              <>
                                <CheckCircle2 size={14} />
                                {t('已安装', 'Installed')}
                              </>
                            ) : (
                              <>
                                <Download size={14} />
                                {t('可安装', 'Available')}
                              </>
                            )}
                          </span>
                        </button>
                      </div>
                    )
                  }}
                />
              </>
            ) : pending && !inventory && !queryOnline ? (
              <Empty
                icon={LoaderCircle}
                title={t('正在执行 WinGet 任务…', 'A WinGet task is in progress…')}
                note={t(
                  '任务结束后自动读取软件列表。',
                  'The list will refresh when the queue finishes.',
                )}
              />
            ) : (loading && !inventory && !queryOnline) || searching ? (
              <Empty
                icon={PackageSearch}
                title={
                  searching
                    ? t('正在搜索 WinGet…', 'Searching WinGet…')
                    : t('正在读取已安装软件…', 'Reading installed apps…')
                }
                note={t('首次检查软件源可能需要一些时间。', 'The first source check can take a moment.')}
              />
            ) : queryOnline ? (
              <Empty
                icon={Search}
                title={
                  displayed?.error
                    ? t('搜索失败', 'Search failed')
                    : displayed
                      ? t('未找到匹配的软件', 'No matching packages')
                      : t('搜索 WinGet 社区源', 'Search the WinGet community source')
                }
                note={
                  displayed?.error ||
                  t(
                    '在顶部输入软件名称或 ID，按 Enter 搜索。',
                    'Enter an app name or ID above and press Enter.',
                  )
                }
                action={
                  <Button
                    icon={Search}
                    onClick={() =>
                      query.trim() ? void find(query) : document.getElementById('search')?.focus()
                    }
                  >
                    {t('在线搜索', 'Search online')}
                  </Button>
                }
              />
            ) : error ? (
              <Empty
                icon={TriangleAlert}
                title={t('无法读取 WinGet', 'WinGet unavailable')}
                action={
                  <Button icon={CloudSync} disabled={pending} onClick={sync}>
                    {t('更新 WinGet 源', 'Update WinGet source')}
                  </Button>
                }
              />
            ) : (
              <Empty
                icon={query ? Search : CheckCircle2}
                title={
                  query
                    ? t('没有匹配的软件', 'No matching apps')
                    : view === 'upgrades'
                      ? t('没有可升级的软件', 'No upgrades available')
                      : t('未找到社区源软件', 'No community packages found')
                }
                action={
                  <Button kind="primary" icon={Search} onClick={() => setView('search')}>
                    {t('在 WinGet 搜索', 'Search WinGet')}
                  </Button>
                }
              />
            )}
          </div>
          {(!narrow || item) && (
            <WinGetPanel
              key={item?.id ?? ''}
              inventory={inventory}
              item={item}
              close={clear}
              disabled={disabled || !!(item && busyIds.has(item.id))}
            />
          )}
        </main>
      )}
    </>
  )
}
