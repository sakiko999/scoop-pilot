import {
  ArrowDown,
  ArrowDownToLine,
  ArrowUp,
  ArrowUpCircle,
  ChevronDown,
  ChevronRight,
  CloudSync,
  Compass,
  Filter,
  FolderTree,
  Layers,
  LayoutList,
  List,
  ListChecks,
  LockKeyhole,
  LockKeyholeOpen,
  PackageCheck,
  PanelRight,
  Search,
  Star,
  Trash2,
  X,
} from 'lucide-react'
import type { CSSProperties, KeyboardEvent, MouseEvent } from 'react'
import { useEffect, useMemo, useRef, useState } from 'react'
import {
  Button,
  CheckBox,
  Empty,
  Menu,
  MenuItem,
  Popup,
  Segment,
  Select,
  Tool,
} from '../components/Base.tsx'
import { Nav } from '../components/Chrome.tsx'
import { PackageIcon } from '../components/Icon.tsx'
import { Inspector, LocalInfo, PackageMenu } from '../components/Inspector.tsx'
import { Metrics } from '../components/Metrics.tsx'
import { VirtualList } from '../components/VirtualList.tsx'
import type { Filters, Group, Row, Sort, Status } from '../lib/catalog.ts'
import {
  active,
  archLabel,
  bytes,
  conflictingInstall,
  eligible,
  groupRows,
  noFilters,
  order,
  packageRows,
  queryRows,
  shortDate,
  sortRows,
  statusName,
} from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import type { Package, Request } from '../lib/types.ts'

type Heading = { key: string; entries: Row[]; color: string }
type Entry = Heading | Row
function savedStars() {
  try {
    return new Set<string>(JSON.parse(localStorage.getItem('pilot-stars') ?? '[]'))
  } catch {
    return new Set<string>()
  }
}
export function Packages({
  initialBucket,
  initialItem,
}: {
  initialBucket?: string
  initialItem?: string
}) {
  const { prefs, catalog, t, go, page, query, configure, submit, jobs, open, copy, toast } = usePilot()
  const discover = page === 'discover'
  const updates = page === 'updates'
  const [filters, setFilters] = useState<Filters>({ ...noFilters, bucket: initialBucket ?? '' })
  const [group, setGroup] = useState<Group>(discover ? 'none' : updates ? 'bucket' : 'status')
  const [sort, setSort] = useState<Sort>('name')
  const [desc, setDesc] = useState(false)
  const [closed, setClosed] = useState(new Set<string>())
  const [selected, select] = useState<string | null>(initialItem ?? null)
  const [marked, mark] = useState(new Set<string>())
  const [stars, setStars] = useState(savedStars)
  const [menu, setMenu] = useState<{ item: Package; x: number; y: number } | null>(null)
  const anchor = useRef<string | null>(null)
  const index = useMemo(() => packageRows(catalog), [catalog])
  const filtered = useMemo(
    () => queryRows(index, page, query, filters, stars),
    [index, page, query, filters, stars],
  )
  const sorted = useMemo(() => sortRows(filtered, sort, desc, query), [filtered, sort, desc, query])
  const groups = useMemo(() => groupRows(sorted, group), [sorted, group])
  const entries = useMemo(() => {
    const result: Entry[] = []
    const series = ['cyan', 'purple', 'amber', 'green', 'pink']
    groups.forEach((g, n) => {
      if (g.key)
        result.push({ ...g, color: group === 'status' ? `state-${g.key}` : series[n % series.length] })
      if (!closed.has(g.key)) result.push(...g.entries)
    })
    return result
  }, [groups, closed, group])
  const shown = useMemo(() => entries.filter((e): e is Row => 'item' in e).map((e) => e.item), [entries])
  const reset = JSON.stringify([filters, query, sort, desc, group])
  const chosen = shown.find((p) => p.id === selected)
  const pos = entries.findIndex((entry) => 'item' in entry && entry.item.id === chosen?.id)
  const checked = shown.filter((item) => marked.has(item.id))
  const pending = useMemo(
    () =>
      new Map(
        jobs.filter(active).flatMap((job) => ('id' in job.request ? [[job.request.id, job.id]] : [])),
      ),
    [jobs],
  )
  const currentUpdates = filtered.filter((r) => eligible(r.item, catalog) && !pending.has(r.item.id))
  const excluded = updates ? filtered.filter((r) => !eligible(r.item, catalog)).length : 0
  const syncing = jobs.some((j) => j.request.kind === 'sync' && active(j))
  const maxCache = filtered.reduce((max, r) => Math.max(max, r.size), 1)
  const hasFilters = Object.values(filters).some(Boolean)
  const filteredLabel = query || hasFilters
  const { environment: env } = catalog
  useEffect(() => {
    const clearSelection = () => {
      if (menu) setMenu(null)
      else if (marked.size) mark(new Set())
      else if (selected) select(null)
      else if (hasFilters) setFilters(noFilters)
    }
    const listener = (e: globalThis.KeyboardEvent) => {
      if (
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLSelectElement ||
        document.querySelector('dialog[open],.popup')
      )
        return
      if (e.key === 'Escape') clearSelection()
      if (
        e.key === 'Delete' &&
        chosen?.installed &&
        !marked.size &&
        !pending.has(chosen.id) &&
        (!chosen.installed.global || env.admin)
      ) {
        e.preventDefault()
        submit([{ kind: 'uninstall', id: chosen.id }])
      }
    }
    window.addEventListener('keydown', listener)
    return () => window.removeEventListener('keydown', listener)
  })
  function toggleStar(id: string) {
    const next = new Set(stars)
    if (!next.delete(id)) next.add(id)
    setStars(next)
    try {
      localStorage.setItem('pilot-stars', JSON.stringify([...next]))
    } catch {}
  }
  function changeGroup(value: Group) {
    setGroup(value)
    setClosed(new Set())
  }
  function selectAll() {
    mark(checked.length === shown.length ? new Set() : new Set(shown.map((p) => p.id)))
  }
  function toggle(id: string) {
    const next = new Set(marked)
    if (!next.delete(id)) next.add(id)
    mark(next)
    anchor.current = id
  }
  function choose(item: Package, e: MouseEvent) {
    const id = item.id
    if (e.shiftKey && anchor.current) {
      const start = shown.findIndex((p) => p.id === anchor.current)
      const end = shown.indexOf(item)
      if (start >= 0)
        mark(new Set(shown.slice(Math.min(start, end), Math.max(start, end) + 1).map((p) => p.id)))
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(marked)
      if (!next.size && chosen) next.add(chosen.id)
      if (!next.delete(id)) next.add(id)
      mark(next)
      anchor.current = id
    } else {
      select(id === selected ? null : id)
      anchor.current = id
    }
  }
  function keydown(e: KeyboardEvent<HTMLElement>) {
    if (e.key === 'a' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault()
      selectAll()
      return
    }
    if (!shown.length) return
    const index = chosen ? shown.indexOf(chosen) : -1
    if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) {
      e.preventDefault()
      const i =
        e.key === 'Home'
          ? 0
          : e.key === 'End'
            ? shown.length - 1
            : Math.min(shown.length - 1, Math.max(0, index + (e.key === 'ArrowDown' ? 1 : -1)))
      select(shown[i].id)
      anchor.current = shown[i].id
    } else if (e.key === 'Enter' && e.target === e.currentTarget) {
      select(chosen?.id ?? shown[0].id)
      if (!prefs.inspector) void configure({ inspector: true })
    } else if (e.key === ' ' && chosen && e.target === e.currentTarget) {
      e.preventDefault()
      toggle(chosen.id)
    }
  }
  const columns: [Sort, string][] = [
    ['name', t('名称', 'Name')],
    ['installed', t('当前版本', 'Installed')],
    ['latest', t('最新版本', 'Latest')],
    ['bucket', t('软件源', 'Bucket')],
    ['size', t('缓存', 'Cache')],
    ['updated', t('变更日期', 'Modified')],
    ['status', t('状态', 'Status')],
  ]
  const actions: Partial<Record<Request['kind'], Package[]>> = {}
  const collect = (action: Request['kind'], p: Package) => {
    actions[action] ??= []
    actions[action].push(p)
  }
  for (const p of checked) {
    if (pending.has(p.id) || (p.installed?.global && !env.admin)) continue
    if (p.installed) {
      if (eligible(p, catalog)) collect('update', p)
      if (p.installed.held) collect('unhold', p)
      else collect('hold', p)
      collect('uninstall', p)
    } else if (p.supported) collect('install', p)
  }
  const batch = (kind: 'hold' | 'unhold' | 'install' | 'update' | 'uninstall') => {
    const list = actions[kind]
    if (kind === 'install' && list) {
      const conflict = conflictingInstall(list, catalog)
      if (conflict) {
        toast(
          t(
            `${conflict} 存在同名软件包。请只选择一个软件源，或先卸载已安装的同名软件。`,
            `Choose one source for ${conflict} or uninstall the existing package first.`,
          ),
          true,
        )
        return
      }
    }
    if (list?.length) submit(list.map((p) => ({ kind, id: p.id })))
  }
  const render = (entry: Entry) => {
    if ('entries' in entry) {
      const { key, color, entries: rows } = entry
      const label = group === 'status' ? statusName(key as Status, t) : key
      const collapsed = closed.has(key)
      return (
        <button
          type="button"
          className={`group-row ${color}`}
          aria-expanded={!collapsed}
          onClick={() => {
            const set = new Set(closed)
            if (!set.delete(key)) set.add(key)
            setClosed(set)
          }}
        >
          {collapsed ? <ChevronRight size={14} /> : <ChevronDown size={14} />}
          <i />
          <strong>{label}</strong>
          <small>
            {rows.length} {t('项', 'items')}
          </small>
          <span className="group-rule" />
          {group === 'bucket' && (
            <span className="group-meta">
              {rows.filter((p) => p.item.installed).length} {t('已安装', 'installed')}
            </span>
          )}
        </button>
      )
    }
    const { item, status, size, updated } = entry
    const { installed: i, id } = item
    const checked = marked.has(id)
    const job = pending.get(id)
    return (
      <div
        className={`package-row table-grid${selected === id ? ' selected' : ''}${checked ? ' marked' : ''}`}
      >
        <CheckBox
          checked={checked}
          label={t('选择 ', 'Select ') + item.name}
          toggle={() => toggle(id)}
        />
        <button
          type="button"
          className="row-hit"
          onContextMenu={(e) => {
            e.preventDefault()
            select(id)
            setMenu({ x: e.clientX, y: e.clientY, item })
          }}
          aria-label={`${item.bucket}/${item.name}${i?.global ? ' (global)' : ''}`}
          aria-pressed={selected === id}
          tabIndex={-1}
          onClick={(e) => choose(item, e)}
          onDoubleClick={() => {
            select(id)
            if (!prefs.inspector) void configure({ inspector: true })
          }}
        >
          <span className="app-name">
            <PackageIcon name={item.name} />
            <b title={item.name}>{item.name}</b>
            {stars.has(id) && <Star className="star" size={13} fill="currentColor" />}
            {i?.global && <small>{t('全局', 'Global')}</small>}
          </span>
          <span className="col-installed" title={i?.version}>
            {i?.version || '—'}
          </span>
          <span
            className={`col-latest${item.updatable && !i?.held ? ' accent' : ''}`}
            title={item.latest ?? ''}
          >
            {item.latest ?? '—'}
          </span>
          <span className="col-bucket">{item.bucket}</span>
          <span
            className="col-size"
            style={
              { '--heat': size ? `${Math.min(36, 4 + (32 * size) / maxCache)}%` : '0%' } as CSSProperties
            }
          >
            {size ? bytes(size) : '—'}
          </span>
          <span className="col-updated">{shortDate(updated)}</span>
          <span className={`col-status state-${status}`}>
            {job ? (
              <span className="job-dot">{t('任务中', 'In queue')}</span>
            ) : (
              <>
                {status === 'held' ? <LockKeyhole size={13} /> : <i />}
                {status === 'current'
                  ? t('最新', 'Current')
                  : status === 'update'
                    ? t('可更新', 'Update')
                    : statusName(status, t)}
              </>
            )}
          </span>
        </button>
      </div>
    )
  }
  const missing = !env.scoop || !env.powershell
  return (
    <>
      <Nav>
        <Segment label={t('分组方式', 'Group by')}>
          <Tool
            label={t('按状态分组', 'Group by status')}
            icon={LayoutList}
            selected={group === 'status'}
            onClick={() => changeGroup('status')}
          />
          <Tool
            label={t('按软件源分组', 'Group by bucket')}
            icon={FolderTree}
            selected={group === 'bucket'}
            onClick={() => changeGroup('bucket')}
          />
          <Tool
            label={t('平铺列表', 'Flat list')}
            icon={List}
            selected={group === 'none'}
            onClick={() => changeGroup('none')}
          />
        </Segment>
        <Tool
          label={t('仅收藏', 'Favorites only')}
          icon={Star}
          selected={filters.pinned}
          onClick={() => setFilters({ ...filters, pinned: !filters.pinned })}
        />
        <Menu label={t('筛选', 'Filters')} icon={Filter} selected={hasFilters} wide>
          {(close) => (
            <div className="filter-menu">
              <div className="popup-head">
                {t('筛选软件包', 'Filter packages')}
                <Button
                  kind="quiet"
                  onClick={() => {
                    setFilters(noFilters)
                    close()
                  }}
                >
                  {t('重置', 'Reset')}
                </Button>
              </div>
              {(
                [
                  ['bucket', t('软件源', 'Bucket'), catalog.buckets.map((b) => [b.name, b.name])],
                  [
                    'arch',
                    t('架构', 'Architecture'),
                    [...new Set(index.map((row) => row.item.arch))].map((a) => [a, archLabel(a)]),
                  ],
                  ['state', t('状态', 'Status'), order.map((v) => [v, statusName(v, t)])],
                  [
                    'scope',
                    t('范围', 'Scope'),
                    [
                      ['user', t('当前用户', 'Current user')],
                      ['global', t('全局', 'Global')],
                    ],
                  ],
                ] as [keyof Omit<Filters, 'pinned'>, string, [string, string][]][]
              ).map(([key, label, options]) => (
                <div className="filter-field" key={key}>
                  {label}
                  <Select
                    label={label}
                    value={filters[key]}
                    options={[['', t('全部', 'All')], ...options]}
                    onChange={(value) => setFilters({ ...filters, [key]: value })}
                  />
                </div>
              ))}
            </div>
          )}
        </Menu>
        <Tool
          label={t('详细信息面板', 'Details panel')}
          icon={PanelRight}
          selected={prefs.inspector}
          onClick={() => void configure({ inspector: !prefs.inspector })}
        />
      </Nav>
      {prefs.metrics && !missing && <Metrics />}
      {missing ? (
        <section className="surface workspace onboarding">
          <div className="welcome">
            <div className="welcome-icon">
              <Layers size={34} />
            </div>
            <h1>
              {env.scoop
                ? t('需要 PowerShell', 'PowerShell required')
                : t('连接到 Scoop', 'Connect to Scoop')}
            </h1>
            <p>
              {env.scoop
                ? t('安装 PowerShell 后刷新本地列表。', 'Install PowerShell and refresh the catalog.')
                : t(
                    '未在以下目录找到 Scoop。已有安装可以在设置中指定根目录。',
                    'Scoop was not found here. Choose your existing installation in Settings.',
                  )}
            </p>
            <code>{env.root}</code>
            <div className="button-row">
              <Button kind="primary" onClick={() => go('settings')}>
                {t('打开设置', 'Open settings')}
              </Button>
              {env.winget && (
                <Button onClick={() => go('winget')}>{t('使用 WinGet', 'Use WinGet')}</Button>
              )}
              <Button onClick={() => open({ kind: env.scoop ? 'powershell' : 'scoop' })}>
                {t('查看官方安装指南', 'Installation guide')}
              </Button>
            </div>
            {!env.scoop && (
              <>
                <hr />
                <p>
                  {t(
                    '首次使用？可在普通权限的 PowerShell 中运行官方安装命令。请先确认你信任脚本来源。',
                    'New to Scoop? Inspect the official installer before running it in a standard PowerShell session.',
                  )}
                </p>
                <button className="command" type="button" onClick={() => copy('irm get.scoop.sh | iex')}>
                  <span>irm get.scoop.sh | iex</span>
                  {t('复制', 'Copy')}
                </button>
              </>
            )}
          </div>
        </section>
      ) : (
        <section
          className={`workspace surface package-workspace${prefs.inspector ? ' with-inspector' : ''}`}
        >
          <div className="package-list">
            <div className="list-title">
              {checked.length > 0 ? (
                <>
                  <span className="accent">
                    <ListChecks size={17} />
                    {t(`已选 ${checked.length} 项`, `${checked.length} selected`)}
                  </span>
                  <span className="flex-gap" />
                  {actions.install && (
                    <Button icon={ArrowDownToLine} onClick={() => batch('install')}>
                      {t('安装', 'Install')} {actions.install.length}
                    </Button>
                  )}
                  {actions.update && (
                    <Button icon={ArrowUpCircle} onClick={() => batch('update')}>
                      {t('更新', 'Update')} {actions.update.length}
                    </Button>
                  )}
                  {actions.hold && (
                    <Tool
                      icon={LockKeyhole}
                      label={t('批量锁定', 'Hold selected')}
                      onClick={() => batch('hold')}
                    />
                  )}
                  {actions.unhold && (
                    <Tool
                      icon={LockKeyholeOpen}
                      label={t('批量解锁', 'Unhold selected')}
                      onClick={() => batch('unhold')}
                    />
                  )}
                  {actions.uninstall && (
                    <Tool
                      icon={Trash2}
                      label={t('批量卸载', 'Uninstall selected')}
                      onClick={() => batch('uninstall')}
                    />
                  )}
                  <Tool
                    label={t('取消多选', 'Clear selection')}
                    kind="quiet"
                    icon={X}
                    onClick={() => mark(new Set())}
                  />
                </>
              ) : (
                <>
                  <h2>
                    {filtered.length.toLocaleString()}{' '}
                    {updates ? t('个版本更新', 'updates') : t('个软件包', 'packages')}
                  </h2>
                  {hasFilters ? (
                    <Button
                      kind="quiet"
                      className="filter-clear"
                      icon={X}
                      onClick={() => setFilters(noFilters)}
                    >
                      {filters.bucket || t('清除筛选', 'Clear filters')}
                    </Button>
                  ) : (
                    <span className="sub-count">
                      {excluded
                        ? t(`· ${excluded} 项锁定或需提权`, `· ${excluded} held or restricted`)
                        : `· ${new Set(filtered.map((r) => r.item.bucket)).size} ${t('个软件源', 'buckets')}`}
                    </span>
                  )}
                  <span className="flex-gap" />
                  {updates || discover ? (
                    <Button
                      icon={CloudSync}
                      kind="quiet"
                      busy={syncing}
                      onClick={() => submit([{ kind: 'sync' }])}
                    >
                      {t('同步软件源', 'Sync buckets')}
                    </Button>
                  ) : null}
                  {!discover && currentUpdates.length > 0 && (
                    <Button
                      className="update-all"
                      icon={ArrowUpCircle}
                      kind="quiet"
                      onClick={() =>
                        submit(currentUpdates.map((r) => ({ kind: 'update', id: r.item.id })))
                      }
                    >
                      {filteredLabel
                        ? t('更新筛选结果', 'Update filtered')
                        : t('全部更新', 'Update all')}{' '}
                      ({currentUpdates.length})
                    </Button>
                  )}
                </>
              )}
            </div>
            {filtered.length > 0 ? (
              <>
                <div className="table-grid header-grid">
                  <CheckBox
                    label={t('全选可见软件包', 'Select all visible packages')}
                    checked={checked.length > 0 && checked.length === shown.length}
                    mixed={checked.length > 0 && checked.length < shown.length}
                    toggle={selectAll}
                  />
                  {columns.map(([key, label]) => (
                    <button
                      type="button"
                      className={`col-${key}${key === sort ? ' sorting' : ''}`}
                      key={key}
                      onClick={() => {
                        setSort(key)
                        setDesc(key === sort ? !desc : key === 'size' || key === 'updated')
                      }}
                    >
                      {label}
                      {key === sort && (desc ? <ArrowDown size={12} /> : <ArrowUp size={12} />)}
                    </button>
                  ))}
                </div>
                <VirtualList
                  items={entries}
                  height={prefs.compact ? 28 : 34}
                  render={render}
                  rowKey={(entry) => ('item' in entry ? entry.item.id : `group:${entry.key}`)}
                  reset={reset}
                  focusIndex={pos}
                  onKeyDown={keydown}
                  label={t('软件包列表', 'Package list')}
                />
              </>
            ) : (
              <Empty
                icon={filteredLabel ? Search : updates ? PackageCheck : Compass}
                title={
                  filteredLabel
                    ? t('没有匹配的软件包', 'No matching packages')
                    : updates
                      ? t('所有软件包均为最新', 'Everything is up to date')
                      : discover
                        ? t('还没有本地清单', 'No local manifests')
                        : t('还未安装软件包', 'No packages installed')
                }
                note={
                  updates && !filteredLabel
                    ? t(
                        '更新结果来自本地清单。同步软件源可检查最新版本。',
                        'Sync buckets to check for new releases.',
                      )
                    : undefined
                }
                action={
                  filteredLabel ? (
                    <div className="button-row">
                      <Button onClick={() => go(page)}>{t('清除条件', 'Reset')}</Button>
                      {env.winget && query.trim() && (
                        <Button onClick={() => go('winget', { query: query.trim() })}>
                          {t('在 WinGet 搜索', 'Search WinGet')}
                        </Button>
                      )}
                      {!discover && query && (
                        <Button kind="primary" onClick={() => go('discover', { query })}>
                          {t('在发现中搜索', 'Search Discover')}
                        </Button>
                      )}
                    </div>
                  ) : updates ? undefined : (
                    <Button kind="primary" onClick={() => go(discover ? 'buckets' : 'discover')}>
                      {discover ? t('管理软件源', 'Manage buckets') : t('发现软件', 'Discover packages')}
                    </Button>
                  )
                }
              />
            )}
          </div>
          {prefs.inspector &&
            (chosen ? (
              <Inspector
                item={chosen}
                star={stars.has(chosen.id)}
                toggleStar={() => toggleStar(chosen.id)}
                onClose={() => select(null)}
              />
            ) : (
              <LocalInfo />
            ))}
        </section>
      )}
      {menu && (
        <Popup anchor={menu} onClose={() => setMenu(null)}>
          <div className="popup-summary">
            <PackageIcon name={menu.item.name} />
            {menu.item.name}
          </div>
          <MenuItem
            icon={Star}
            checked={stars.has(menu.item.id)}
            onClick={() => {
              toggleStar(menu.item.id)
              setMenu(null)
            }}
          >
            {t('收藏', 'Favorite')}
          </MenuItem>
          <PackageMenu item={menu.item} close={() => setMenu(null)} />
        </Popup>
      )}
    </>
  )
}
