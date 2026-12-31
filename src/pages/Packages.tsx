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
import { LibraryNotice } from '../components/LibraryNotice.tsx'
import { Metrics } from '../components/Metrics.tsx'
import { VirtualList } from '../components/VirtualList.tsx'
import type { Filters, Group, Row, Sort, Status } from '../lib/catalog.ts'
import {
  archLabel,
  bytes,
  groupRows,
  noFilters,
  offers,
  order,
  packageRows,
  queryRows,
  searchText,
  shortDate,
  sortRows,
  statusName,
} from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import { owner } from '../lib/managers/index.ts'
import type { Action, ManagedPackage as Package } from '../lib/managers/model.ts'
import { conflictingDestination, identity, mergeMatches, sourceLabel } from '../lib/managers/model.ts'
import { type Search as SubmittedSearch, useSearch } from '../lib/managers/useLibrary.ts'

type Heading = { key: string; entries: Row[]; color: string }
type Entry =
  | Heading
  | Row
  | { parent: Package; version: string; arch: string | null; location?: string | null; index: number }
function savedStars() {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem('pilot-stars') ?? '[]')
    return new Set<string>(
      Array.isArray(stored)
        ? stored
            .filter((key) => typeof key === 'string')
            .map((key) => (key.includes(':') ? key : `scoop:${key.toLowerCase()}`))
        : [],
    )
  } catch {
    return new Set<string>()
  }
}
export function Packages({ initialItem, search }: { search?: SubmittedSearch; initialItem?: string }) {
  const {
    prefs,
    library,
    t,
    go,
    page,
    query,
    configure,
    submit,
    open,
    toast,
    client,
    filters,
    setFilters,
    scope,
    online,
    searchOnline,
  } = usePilot()
  const discover = page === 'discover'
  const updates = page === 'updates'
  const [group, setGroup] = useState<Group>(discover ? 'none' : 'status')
  const [sort, setSort] = useState<Sort>('name')
  const [desc, setDesc] = useState(false)
  const [expanded, expand] = useState(new Set<string>())
  const [closed, setClosed] = useState(new Set<string>())
  const [selected, select] = useState<string | null>(initialItem ?? null)
  const [marked, mark] = useState(new Set<string>())
  const [stars, setStars] = useState(savedStars)
  const [menu, setMenu] = useState<{ item: Package; x: number; y: number } | null>(null)
  const anchor = useRef<string | null>(null)
  const { results, errors, loading } = useSearch(client, library, search, online)
  const index = useMemo(
    () => packageRows(mergeMatches(library.items, results)),
    [library.items, results],
  )
  const matches = useMemo(
    () =>
      queryRows(
        index,
        page,
        query,
        filters,
        stars,
        results.length
          ? new Set(results.flatMap((result) => result.packages.map((p) => p.key)))
          : undefined,
      ),
    [index, page, query, filters, stars, results],
  )
  const combine = discover && group === 'none'
  const { visible: filtered, related } = useMemo(
    () => offers(matches, selected, combine),
    [matches, selected, combine],
  )
  const sorted = useMemo(() => sortRows(filtered, sort, desc, query), [filtered, sort, desc, query])
  const groups = useMemo(() => groupRows(sorted, group), [sorted, group])
  const entries = useMemo(() => {
    const result: Entry[] = []
    const series = ['cyan', 'purple', 'amber', 'green', 'pink']
    groups.forEach((g, n) => {
      if (g.key)
        result.push({ ...g, color: group === 'status' ? `state-${g.key}` : series[n % series.length] })
      if (!closed.has(g.key))
        for (const row of g.entries) {
          result.push(row)
          if (expanded.has(row.item.key))
            row.item.installations?.forEach((record, index) => {
              result.push({ ...record, parent: row.item, index })
            })
        }
    })
    return result
  }, [groups, closed, group, expanded])
  const shown = useMemo(() => entries.filter((e): e is Row => 'item' in e).map((e) => e.item), [entries])
  const reset = JSON.stringify([filters, query, sort, desc, group])
  const chosen = shown.find((p) => p.key === selected)
  const pos = entries.findIndex((entry) => 'item' in entry && entry.item.key === chosen?.key)
  const checked = shown.filter((item) => marked.has(item.key))
  const { pending } = library
  const currentUpdates = sorted.flatMap(({ item }) =>
    item.actions.update && !pending.has(item.key) ? [item] : [],
  )
  const excluded = updates ? filtered.length - currentUpdates.length : 0
  const sync = library.sync.filter((request) => scope.some((c) => c.manager === owner(request)))
  const checkable = scope.filter(
    (c) =>
      c.ready &&
      c.manager.features?.includes('checkUpdates') &&
      c.inventory?.packages.some((p) => !p.local && p.status !== 'multiple'),
  )
  const unchecked = checkable.some((c) => !c.inventory?.updatesChecked)
  const incomplete = scope.some(
    (c) => c.error || !c.ready || c.inventory?.warning || c.inventory?.ignored,
  )
  const scanning = scope.some((c) => c.pending)
  const maxCache = filtered.reduce((max, r) => Math.max(max, r.size), 1)
  const hasFilters = Object.values(filters).some(Boolean)
  const filteredLabel = query || hasFilters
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
        chosen?.actions.uninstall &&
        (!checked.length || (checked.length === 1 && marked.has(chosen.key))) &&
        !pending.has(chosen.key)
      ) {
        e.preventDefault()
        submit([chosen.actions.uninstall])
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
    mark(checked.length === shown.length ? new Set() : new Set(shown.map((p) => p.key)))
  }
  function toggle(id: string) {
    const next = new Set(marked)
    if (!next.delete(id)) next.add(id)
    mark(next)
    anchor.current = id
  }
  function choose(item: Package, e: MouseEvent) {
    const id = item.key
    if (e.shiftKey && anchor.current) {
      const start = shown.findIndex((p) => p.key === anchor.current)
      const end = shown.indexOf(item)
      if (start >= 0)
        mark(new Set(shown.slice(Math.min(start, end), Math.max(start, end) + 1).map((p) => p.key)))
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(marked)
      if (!next.size && chosen) next.add(chosen.key)
      if (!next.delete(id)) next.add(id)
      mark(next)
      anchor.current = id
    } else {
      select(id === selected && marked.has(id) ? null : id)
      if (!item.installations?.length) toggle(id)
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
      select(shown[i].key)
      anchor.current = shown[i].key
    } else if (e.key === 'Enter' && e.target === e.currentTarget) {
      select(chosen?.key ?? shown[0].key)
      if (!prefs.inspector) void configure({ inspector: true })
    } else if (e.key === ' ' && chosen && e.target === e.currentTarget) {
      e.preventDefault()
      toggle(chosen.key)
    }
  }
  const columns: [Sort, string][] = [
    ['name', t('名称', 'Name')],
    ['installed', t('当前版本', 'Installed')],
    ['latest', t('最新版本', 'Latest')],
    ['bucket', t('来源', 'Source')],
    ['size', t('缓存', 'Cache')],
    ['updated', t('变更日期', 'Modified')],
    ['status', t('状态', 'Status')],
  ]
  const actions: Partial<Record<Action, Package[]>> = {}
  for (const p of checked) {
    if (pending.has(p.key)) continue
    for (const action of ['update', 'unhold', 'hold', 'install', 'uninstall'] as const) {
      if (!p.actions[action]) continue
      const candidates = actions[action] ?? []
      candidates.push(p)
      actions[action] = candidates
    }
  }
  const batch = (kind: Action) => {
    const list = actions[kind] ?? []
    const conflict = kind === 'install' && conflictingDestination(list)
    if (conflict) {
      toast(
        t(
          `${conflict} 的安装位置重复，请在同一包管理器中只选一个来源。`,
          `Choose a single source per manager for ${conflict}.`,
        ),
        true,
      )
      return
    }
    submit(
      list.flatMap((p) => p.actions[kind] ?? []),
      list,
    )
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
          {(group === 'bucket' || group === 'manager') && (
            <span className="group-meta">
              {rows.filter((p) => p.item.installed).length} {t('已安装', 'installed')}
            </span>
          )}
        </button>
      )
    }
    if ('parent' in entry)
      return (
        <div className="installation-record">
          <span>
            {t('安装记录', 'Installation')} {entry.index + 1}
          </span>
          <b>{entry.version}</b>
          <span title={entry.location ?? undefined}>
            {entry.location ?? entry.arch ?? t('架构未知', 'Unknown architecture')}
          </span>
        </div>
      )
    const { item, status, size, updated } = entry
    const variants = combine && item.instance ? (related.get(identity(item))?.length ?? 1) : 1
    const { installed: i, key: id } = item
    const checked = marked.has(id)
    const job = pending.get(id)
    return (
      <div
        className={`package-row table-grid${selected === id ? ' selected' : ''}${checked ? ' marked' : ''}`}
      >
        {item.installations?.length ? (
          <button
            type="button"
            className="expand-records"
            aria-expanded={expanded.has(id)}
            aria-label={t(`查看 ${item.id} 的安装记录`, `Show installations for ${item.id}`)}
            onClick={() => {
              const next = new Set(expanded)
              if (!next.delete(id)) next.add(id)
              expand(next)
            }}
          >
            {expanded.has(id) ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
          </button>
        ) : (
          <CheckBox
            checked={checked}
            label={`${t('选择 ', 'Select ')}${item.name} · ${sourceLabel(item)}${i?.global ? t(' (全局)', ' (global)') : ''}`}
            toggle={() => toggle(id)}
          />
        )}
        <button
          type="button"
          className="row-hit"
          onContextMenu={(e) => {
            e.preventDefault()
            select(id)
            setMenu({ x: e.clientX, y: e.clientY, item })
          }}
          aria-label={item.id.replace(/@global$/, ' (global)')}
          title={`${sourceLabel(item)} · ${item.id}`}
          aria-pressed={selected === id}
          tabIndex={-1}
          onClick={(e) => {
            choose(item, e)
            if (variants > 1 && !prefs.inspector) void configure({ inspector: true })
          }}
          onDoubleClick={() => {
            select(id)
            if (!prefs.inspector) void configure({ inspector: true })
          }}
        >
          <span className="app-name">
            <PackageIcon name={item.icon} />
            <b title={item.name}>{item.name}</b>
            {stars.has(id) && <Star className="star" size={13} fill="currentColor" />}
            {item.installations?.length ? <small>×{item.installations.length}</small> : null}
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
          <span className="col-bucket" title={sourceLabel(item)}>
            <span className="manager-tag" data-manager={item.manager.id}>
              {item.manager.name}
            </span>
            {variants > 1 && <span className="alternative-count">+{variants - 1}</span>}
            {item.source && item.source.toLowerCase() !== item.manager.id && (
              <span className="source-name">{item.source}</span>
            )}
          </span>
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
                  ? t('已安装', 'Installed')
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
  const missing = !library.connected.length
  const currentMenu = menu && shown.find((p) => p.key === menu.item.key)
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
            label={t('按包管理器分组', 'Group by manager')}
            icon={Layers}
            selected={group === 'manager'}
            onClick={() => changeGroup('manager')}
          />
          <Tool
            label={t('按软件源分组', 'Group by source')}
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
                  [
                    'bucket',
                    t('软件源', 'Source'),
                    library.sources
                      .filter((b) => !filters.manager || filters.manager === b.manager.id)
                      .map((b) => [
                        `${b.manager.id}:${b.name}`,
                        sourceLabel({ manager: b.manager, source: b.name }),
                      ]),
                  ],
                  [
                    'arch',
                    t('架构', 'Architecture'),
                    [...new Set(index.flatMap((row) => row.item.arch ?? []))].map((a) => [
                      a,
                      archLabel(a),
                    ]),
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
            <h1>{t('连接包管理器', 'Connect a package manager')}</h1>
            <p>
              {t(
                '启用任一已安装的包管理器，或按照官方指南安装后按 F5 刷新。',
                'Enable an installed manager or follow an installation guide, then press F5.',
              )}
            </p>
            <div className="button-row">
              <Button kind="primary" onClick={() => go('settings', { section: 'package-managers' })}>
                {t('打开设置', 'Open settings')}
              </Button>
              {library.connections
                .filter((c) => !c.path)
                .map(({ manager }) => (
                  <Button
                    key={manager.id}
                    onClick={() => open({ kind: 'managerGuide', manager: manager.id })}
                  >
                    {manager.name} {t('安装指南', 'guide')}
                  </Button>
                ))}
            </div>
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
                    label={t('取消多选', 'Clear checked rows')}
                    kind="quiet"
                    icon={X}
                    onClick={() => mark(new Set())}
                  />
                </>
              ) : (
                <>
                  <h2>
                    {(updates ? currentUpdates.length : filtered.length).toLocaleString()}{' '}
                    {updates ? t('项可更新', 'updates') : t('个软件包', 'packages')}
                  </h2>
                  <Select
                    label={t('包管理器', 'Package manager')}
                    value={filters.manager}
                    onChange={(manager) => setFilters({ ...filters, manager, bucket: '' })}
                    options={[
                      ['', t('全部管理器', 'All managers')],
                      ...library.connected.map(({ manager }): [string, string] => [
                        manager.id,
                        manager.name,
                      ]),
                    ]}
                  />
                  {Object.entries(filters).some(([key, value]) => key !== 'manager' && value) ? (
                    <Button
                      kind="quiet"
                      className="filter-clear"
                      icon={X}
                      onClick={() => setFilters(noFilters)}
                    >
                      {filters.bucket.split(':')[1] || t('清除筛选', 'Clear filters')}
                    </Button>
                  ) : excluded > 0 ? (
                    <span className="sub-count">
                      {t(`已跳过 ${excluded} 项`, `${excluded} skipped`)}
                    </span>
                  ) : null}
                  <span className="flex-gap" />
                  {updates || discover ? (
                    <Button
                      icon={CloudSync}
                      kind="quiet"
                      disabled={!sync.length}
                      className="sync-sources"
                      onClick={() => submit(sync)}
                    >
                      {t('同步软件源', 'Sync sources')}
                    </Button>
                  ) : null}
                  {!discover && currentUpdates.length > 0 && (
                    <Button
                      className="update-all"
                      icon={ArrowUpCircle}
                      kind="quiet"
                      onClick={() =>
                        submit(
                          currentUpdates.flatMap((item) => item.actions.update ?? []),
                          currentUpdates,
                        )
                      }
                    >
                      {scanning || incomplete
                        ? t('更新就绪项', 'Update ready')
                        : filteredLabel
                          ? t('更新筛选结果', 'Update filtered')
                          : t('全部更新', 'Update all')}{' '}
                      ({currentUpdates.length})
                    </Button>
                  )}
                </>
              )}
            </div>
            <LibraryNotice
              scope={scope}
              online={online}
              results={results}
              errors={errors}
              loading={loading}
              submitted={!!search?.term}
              term={searchText(query)}
            />
            {updates && !!checkable.length && (
              <div className="library-notice registry-notice">
                <Search size={14} />
                <span title={checkable.map((c) => c.manager.name).join(', ')}>
                  {unchecked
                    ? t(
                        '检查全局工具更新会将包名发送到对应的软件源。',
                        'Checking global tools sends package names to their registries.',
                      )
                    : t('已检查全局工具的可用更新。', 'Checked global tools for available updates.')}
                </span>
                <Button
                  kind="quiet"
                  disabled={checkable.some((c) => c.busy || c.pending)}
                  onClick={() => library.checkUpdates(checkable)}
                >
                  {t('检查更新', 'Check for updates')}
                </Button>
              </div>
            )}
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
                  rowKey={(entry) =>
                    'item' in entry
                      ? entry.item.key
                      : 'parent' in entry
                        ? `record:${entry.parent.key}:${entry.index}`
                        : `group:${entry.key}`
                  }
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
                  loading || scanning
                    ? t('正在查询软件包…', 'Checking packages…')
                    : filteredLabel
                      ? t('没有匹配的软件包', 'No matching packages')
                      : incomplete
                        ? t('部分列表不可用', 'Some results are unavailable')
                        : updates
                          ? unchecked
                            ? t('尚未检查全局工具', 'Global tools have not been checked')
                            : t('所有软件包均为最新', 'Everything is up to date')
                          : discover
                            ? t('输入名称或 ID 搜索软件', 'Search by app name or ID')
                            : t('还未安装软件包', 'No packages installed')
                }
                note={
                  updates && !filteredLabel && !incomplete && !scanning
                    ? t('同步软件源可检查最新版本。', 'Sync sources to check for new releases.')
                    : undefined
                }
                action={
                  filteredLabel ? (
                    <div className="button-row">
                      <Button onClick={() => go(page)}>{t('清除条件', 'Reset')}</Button>
                      {online.length > 0 && searchText(query) && !search?.term && (
                        <Button kind="primary" onClick={searchOnline}>
                          {t('在线搜索', 'Search online')}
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
                related={chosen.instance ? (related.get(identity(chosen)) ?? []) : []}
                selectTarget={(key) => {
                  if (key !== chosen.key && marked.has(chosen.key)) toggle(chosen.key)
                  select(key)
                }}
                star={stars.has(chosen.key)}
                toggleStar={() => toggleStar(chosen.key)}
                onClose={() => select(null)}
              />
            ) : (
              <LocalInfo />
            ))}
        </section>
      )}
      {menu && currentMenu && (
        <Popup anchor={menu} onClose={() => setMenu(null)}>
          <div className="popup-summary">
            <PackageIcon name={menu.item.icon} />
            {menu.item.name}
          </div>
          <MenuItem
            icon={Star}
            checked={stars.has(menu.item.key)}
            onClick={() => {
              toggleStar(menu.item.key)
              setMenu(null)
            }}
          >
            {t('收藏', 'Favorite')}
          </MenuItem>
          <PackageMenu item={currentMenu} close={() => setMenu(null)} />
        </Popup>
      )}
    </>
  )
}
