import {
  ArrowLeft,
  ArrowUpCircle,
  Check,
  CloudSync,
  Columns3,
  Compass,
  Ellipsis,
  FileDown,
  FileUp,
  Filter,
  FolderTree,
  HelpCircle,
  Layers,
  LayoutList,
  List,
  PackageCheck,
  PanelRight,
  Star,
  X,
} from 'lucide-react'
import {
  archLabel,
  type Filters,
  type Group,
  noFilters,
  order,
  type Row,
  statusName,
} from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import { owner } from '../lib/managers/index.ts'
import { type ManagedPackage, sourceLabel } from '../lib/managers/model.ts'
import { Button, Menu, MenuItem, Select, Tool } from './Base.tsx'
import { Toolbar } from './Chrome.tsx'

function ScopePicker({ count, excluded }: { count: number; excluded: number }) {
  const { t, view, setView, library, filters, setFilters } = usePilot()
  const browse = view === 'catalog'
  const updates = view === 'updates'
  return (
    <div className="list-title">
      <h2>
        <Menu
          kind="quiet"
          label={t('软件包范围', 'Package scope')}
          className="package-scope"
          text={
            <>
              {updates
                ? t('可更新', 'Updates')
                : browse
                  ? t('全部软件包', 'All packages')
                  : t('已安装', 'Installed')}
              <span>{count.toLocaleString()}</span>
            </>
          }
        >
          {(close) => (
            <>
              <MenuItem
                icon={PackageCheck}
                checked={view === 'installed'}
                hotkey="Ctrl+1"
                onClick={() => {
                  close()
                  setView('installed')
                }}
              >
                {t('已安装', 'Installed')}
              </MenuItem>
              <MenuItem
                icon={Compass}
                checked={browse}
                hotkey="Ctrl+2"
                onClick={() => {
                  close()
                  setView('catalog')
                }}
              >
                {t('全部软件包', 'All packages')}
              </MenuItem>
              <MenuItem
                icon={ArrowUpCircle}
                checked={updates}
                hotkey="Ctrl+3"
                onClick={() => {
                  close()
                  setView('updates')
                }}
              >
                {t('可更新', 'Updates')}
              </MenuItem>
            </>
          )}
        </Menu>
      </h2>
      <Select
        label={t('包管理器', 'Package manager')}
        value={filters.manager}
        onChange={(manager) => setFilters({ ...filters, manager, bucket: '' })}
        options={[
          ['', t('全部管理器', 'All managers')],
          ...library.connected.map(({ manager }): [string, string] => [manager.id, manager.name]),
        ]}
      />

      <Button
        className="update-filter"
        kind="quiet"
        title={
          updates
            ? t('返回已安装 (Ctrl+1)', 'Back to installed (Ctrl+1)')
            : t('只看可更新的软件包 (Ctrl+3)', 'Show updates only (Ctrl+3)')
        }
        icon={updates ? ArrowLeft : ArrowUpCircle}
        onClick={() => setView(updates ? 'installed' : 'updates')}
      >
        {updates ? t('返回已安装', 'Installed') : t('可更新', 'Updates')}
      </Button>
      {Object.entries(filters).some(([key, value]) => key !== 'manager' && key !== 'pinned' && value) ? (
        <Button kind="quiet" className="filter-clear" icon={X} onClick={() => setFilters(noFilters)}>
          {filters.bucket.split(':')[1] || t('清除筛选', 'Clear filters')}
        </Button>
      ) : excluded > 0 ? (
        <span className="sub-count">{t(`已跳过 ${excluded} 项`, `${excluded} skipped`)}</span>
      ) : null}
    </div>
  )
}

function PackageFilters({ index }: { index: Row[] }) {
  const { t, filters, setFilters, library } = usePilot()
  const hasFilters = Object.entries(filters).some(
    ([key, value]) => key !== 'manager' && key !== 'pinned' && value,
  )
  return (
    <>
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
    </>
  )
}

export function PackageToolbar({
  index,
  count,
  currentUpdates,
  partial,
  group,
  changeGroup,
  selecting,
  showPanelToggle,
  extended,
  toggleColumns,
}: {
  index: Row[]
  count: number
  currentUpdates: ManagedPackage[]
  partial: boolean
  group: Group
  changeGroup: (value: Group) => void
  selecting: boolean
  showPanelToggle: boolean
  extended: boolean
  toggleColumns: () => void
}) {
  const {
    t,
    view,
    query,
    filters,
    prefs,
    configure,
    scope,
    catalog,
    library,
    submit,
    help,
    importList,
    exportList,
  } = usePilot()
  const browse = view === 'catalog'
  const updates = view === 'updates'
  const excluded = updates ? count - currentUpdates.length : 0
  const filteredLabel = query || Object.values(filters).some(Boolean)
  const sync = library.sync.filter((request) =>
    scope.some((connection) => connection.manager === owner(request)),
  )
  return (
    <Toolbar
      start={<ScopePicker count={updates ? currentUpdates.length : count} excluded={excluded} />}
      action={
        <>
          <Menu label={t('更多选项', 'More options')} icon={Ellipsis}>
            {(close) => (
              <>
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
                <MenuItem
                  icon={Columns3}
                  checked={extended}
                  onClick={() => {
                    close()
                    toggleColumns()
                  }}
                >
                  {t('显示缓存和日期列', 'Show cache and date columns')}
                </MenuItem>
                <hr />
                {view === 'installed' && (
                  <MenuItem
                    icon={CloudSync}
                    disabled={!sync.length}
                    onClick={() => {
                      close()
                      submit(sync)
                    }}
                  >
                    {t('同步软件源', 'Sync sources')}
                  </MenuItem>
                )}
                <MenuItem
                  icon={FileUp}
                  disabled={!library.provider('scoopfile')?.ready}
                  onClick={() => {
                    close()
                    importList()
                  }}
                >
                  {t('导入 Scoopfile', 'Import Scoopfile')}
                </MenuItem>
                <MenuItem
                  icon={FileDown}
                  disabled={!library.provider('scoopfile') || !catalog.packages.some((p) => p.installed)}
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
          {!selecting && !browse && currentUpdates.length > 0 && (
            <Button
              className="update-all"
              icon={ArrowUpCircle}
              kind="primary"
              onClick={() =>
                submit(
                  currentUpdates.flatMap((item) => item.actions.update ?? []),
                  currentUpdates,
                )
              }
            >
              {partial
                ? t('更新就绪项', 'Update ready')
                : filteredLabel
                  ? t('更新筛选结果', 'Update filtered')
                  : t('全部更新', 'Update all')}{' '}
              ({currentUpdates.length})
            </Button>
          )}
        </>
      }
    >
      {(updates || browse) && !!sync.length && (
        <Tool
          icon={CloudSync}
          label={t('同步软件源', 'Sync sources')}
          className="sync-sources"
          onClick={() => submit(sync)}
        />
      )}
      <Menu label={t('分组方式', 'Group by')} icon={Layers}>
        {(close) => (
          <>
            {(
              [
                ['status', LayoutList, t('按状态分组', 'Group by status')],
                ['manager', Layers, t('按包管理器分组', 'Group by manager')],
                ['bucket', FolderTree, t('按软件源分组', 'Group by source')],
                ['none', List, t('平铺列表', 'Flat list')],
              ] as const
            ).map(([key, icon, label]) => (
              <MenuItem
                key={key}
                icon={icon}
                checked={group === key}
                onClick={() => {
                  close()
                  changeGroup(key)
                }}
              >
                {label}
              </MenuItem>
            ))}
          </>
        )}
      </Menu>
      <PackageFilters index={index} />
      {showPanelToggle && (
        <Tool
          label={t('详细信息面板', 'Details panel')}
          icon={PanelRight}
          selected={prefs.inspector}
          onClick={() => void configure({ inspector: !prefs.inspector })}
        />
      )}{' '}
    </Toolbar>
  )
}
