import { ArrowDown, ArrowUp, FolderOpen, HardDrive, Trash2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Button, CheckBox, Empty, Segment, Tool } from '../components/Base.tsx'
import { Toolbar } from '../components/Chrome.tsx'
import { PackageIcon } from '../components/Icon.tsx'
import { VirtualList } from '../components/VirtualList.tsx'
import { bytes, collator, outdatedCache, shortDate } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import type { CacheFile } from '../lib/types.ts'

export function Cache() {
  const { catalog, query, submit, t, open, client, library, go } = usePilot()
  const [oldOnly, filter] = useState(false)
  const [marked, mark] = useState(new Set<string>())
  const [sort, by] = useState<keyof CacheFile>('size')
  const [desc, reverse] = useState(true)
  const outdated = useMemo(() => new Set(outdatedCache(catalog.cache, catalog)), [catalog])
  const rows = catalog.cache
    .filter(
      (f) => (!oldOnly || outdated.has(f)) && f.file.toLowerCase().includes(query.toLowerCase().trim()),
    )
    .sort((a, b) => {
      const compare =
        sort === 'size' || sort === 'modified' ? a[sort] - b[sort] : collator.compare(a[sort], b[sort])
      return desc ? -compare : compare
    })
  const selected = rows.filter((f) => marked.has(f.file))
  const target = selected.length ? selected : rows
  const total = (files: CacheFile[]) =>
    bytes(
      files.reduce((n, f) => n + f.size, 0),
      2,
    )
  const toggle = (file: string) => {
    const next = new Set(marked)
    if (!next.delete(file)) next.add(file)
    mark(next)
  }
  const deleteLabel = selected.length
    ? t('删除所选', 'Delete selected')
    : query
      ? t('删除搜索结果', 'Delete matches')
      : oldOnly
        ? t('清理旧缓存', 'Clear old files')
        : t('清空缓存', 'Clear cache')
  const cacheProvider = library.provider('cache')
  const remove = (files: CacheFile[]) =>
    cacheProvider && submit([{ manager: cacheProvider.manager.id, kind: 'clearCache', files }])
  const columns: [keyof CacheFile, string][] = [
    ['app', t('软件包', 'Package')],
    ['version', t('版本', 'Version')],
    ['file', t('缓存文件', 'Cached file')],
    ['modified', t('修改时间', 'Modified')],
    ['size', t('大小', 'Size')],
  ]
  if (!cacheProvider)
    return (
      <>
        <Toolbar />
        <section className="surface workspace">
          <Empty
            icon={HardDrive}
            title={t('未连接缓存源', 'No cache source')}
            action={
              <Button onClick={() => go('settings', { section: 'package-managers' })}>
                {t('管理包管理器', 'Manage package managers')}
              </Button>
            }
          />
        </section>
      </>
    )
  return (
    <>
      <Toolbar>
        <Segment label={t('缓存筛选', 'Cache filters')}>
          <Button selected={!oldOnly} onClick={() => filter(false)}>
            {t('全部', 'All')}
          </Button>
          <Button selected={oldOnly} onClick={() => filter(true)}>
            {t('旧版本', 'Old versions')} ({outdated.size})
          </Button>
        </Segment>
        {!client.mode.demo && (
          <Tool
            label={t('打开缓存目录', 'Open cache directory')}
            icon={FolderOpen}
            onClick={() => open({ kind: 'cache' })}
          />
        )}
      </Toolbar>
      <section className="surface workspace cache-workspace">
        <div className="page-head">
          <HardDrive size={20} />
          <h2>
            {cacheProvider.manager.name} · {rows.length} {t('个文件', 'files')}
          </h2>
          <small>· {total(rows)}</small>
          <span className="flex-gap" />
          {selected.length > 0 && (
            <small>
              {t('已选', 'Selected')} {selected.length} · {total(selected)}
            </small>
          )}
          <Button icon={Trash2} disabled={!target.length} onClick={() => remove(target)}>
            {deleteLabel}
          </Button>
        </div>
        {rows.length ? (
          <>
            <div className="cache-grid grid-label">
              <CheckBox
                checked={selected.length === rows.length}
                mixed={selected.length > 0 && selected.length < rows.length}
                label={t('全选文件', 'Select all files')}
                toggle={() =>
                  mark(selected.length === rows.length ? new Set() : new Set(rows.map((f) => f.file)))
                }
              />
              {columns.map(([column, title]) => (
                <button
                  key={column}
                  type="button"
                  onClick={() => {
                    by(column)
                    reverse(sort === column ? !desc : column === 'size' || column === 'modified')
                  }}
                >
                  {title}
                  {sort === column && (desc ? <ArrowDown size={13} /> : <ArrowUp size={13} />)}
                </button>
              ))}
            </div>
            <VirtualList
              items={rows}
              reset={query + sort + desc + oldOnly}
              height={40}
              rowKey={(f) => f.file}
              label={t('缓存文件', 'Cache files')}
              render={(f) => (
                <div className={`cache-grid cache-row${marked.has(f.file) ? ' selected' : ''}`}>
                  <CheckBox
                    checked={marked.has(f.file)}
                    toggle={() => toggle(f.file)}
                    label={t('选择 ', 'Select ') + f.file}
                  />
                  <button className="cache-hit" type="button" onClick={() => toggle(f.file)}>
                    <span className="app-name">
                      <PackageIcon name={f.app} />
                      <b>{f.app}</b>
                    </span>
                    <span>{f.version}</span>
                    <span title={f.file}>{f.file}</span>
                    <span>{shortDate(f.modified)}</span>
                    <span>{bytes(f.size)}</span>
                  </button>
                  <Tool
                    label={t('删除 ', 'Delete ') + f.file}
                    icon={Trash2}
                    kind="quiet"
                    onClick={() => remove([f])}
                  />
                </div>
              )}
            />
          </>
        ) : (
          <Empty
            icon={HardDrive}
            title={
              query
                ? t('没有匹配的文件', 'No matches')
                : oldOnly
                  ? t('没有可清理的旧缓存', 'No old downloads')
                  : t('缓存为空', 'Cache is empty')
            }
          />
        )}
      </section>
    </>
  )
}
