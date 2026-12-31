import {
  ChevronDown,
  ChevronRight,
  CloudSync,
  Copy,
  Database,
  FolderOpen,
  PackageSearch,
  Plus,
  Trash2,
} from 'lucide-react'
import { useState } from 'react'
import { Button, Empty, Modal, Tool } from '../components/Base.tsx'
import { Toolbar } from '../components/Chrome.tsx'
import { shortDate } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import type { Source } from '../lib/managers/model.ts'

function repositoryValid(value: string) {
  if (!value) return true
  try {
    const parsed = new URL(value)
    return (
      parsed.protocol === 'https:' &&
      !parsed.search &&
      !parsed.hash &&
      !parsed.username &&
      !parsed.password &&
      !/[\s"';$&|<>]/.test(value)
    )
  } catch {
    return false
  }
}

const sourceKey = (b: Source) => `${b.manager.id}:${b.name}`
export function Buckets() {
  const { t, query, go, catalog, submit, client, open, copy, library } = usePilot()
  const [adding, add] = useState(false)
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [selected, select] = useState('')
  const list = library.sources.filter((b) =>
    [b.name, b.source, b.manager.name].join(' ').toLowerCase().includes(query.trim().toLowerCase()),
  )
  const [closed, setClosed] = useState(new Set<string>())
  const groups = new Map<Source['manager'], Source[]>()
  for (const source of list) {
    const sources = groups.get(source.manager) ?? []
    sources.push(source)
    groups.set(source.manager, sources)
  }
  const visible = list.filter((b) => !closed.has(b.manager.id))
  const item = visible.find((b) => sourceKey(b) === selected) ?? visible[0]
  const installed = library.installed
  const exists = (s: string) => catalog.buckets.some((b) => b.name.toLowerCase() === s.toLowerCase())
  const valid =
    /^[a-z0-9_][\w.+-]{0,149}$/i.test(name.trim()) &&
    !name.trim().endsWith('.') &&
    repositoryValid(url.trim()) &&
    !exists(name.trim())
  const bucketProvider = library.provider('buckets')
  const canAdd = bucketProvider?.ready
  const sync = library.sync.find(
    (request) => request.manager === item?.manager.id && request.kind === item.manager.sync?.kind,
  )
  const suggested = ['main', 'extras', 'versions', 'java', 'games', 'nerd-fonts', 'nonportable'].filter(
    (b) => !exists(b),
  )
  const close = () => add(false)
  const showAdd = () => {
    setName('')
    setUrl('')
    add(true)
  }
  const finish = () => {
    if (valid) {
      close()
      bucketProvider &&
        submit([
          {
            manager: bucketProvider.manager.id,
            kind: 'addBucket',
            name: name.trim(),
            url: url.trim() || null,
          },
        ])
    }
  }
  return (
    <>
      <Toolbar>
        <Button icon={CloudSync} disabled={!library.sync.length} onClick={() => submit(library.sync)}>
          {t('同步软件源', 'Sync sources')}
        </Button>
        <Button icon={Plus} kind="primary" disabled={!canAdd} onClick={showAdd}>
          {t('添加软件源', 'Add bucket')}
        </Button>
      </Toolbar>
      <section className="surface workspace bucket-workspace">
        <div className="bucket-list">
          <div className="page-head">
            <h2>
              {list.length} {t('个软件源', 'sources')}
            </h2>
            <small>
              · {list.reduce((n, b) => n + (b.count ?? 0), 0).toLocaleString()}{' '}
              {t('个本地清单', 'local manifests')}
            </small>
          </div>
          {list.length ? (
            <>
              <div className="bucket-grid grid-label">
                <span>{t('名称', 'Name')}</span>
                <span>{t('清单', 'Manifests')}</span>
                <span>{t('已安装', 'Installed')}</span>
                <span>{t('最后变更', 'Last change')}</span>
              </div>
              <div className="scroller">
                {Array.from(groups, ([manager, entries]) => {
                  const collapsed = closed.has(manager.id)
                  return (
                    <section key={manager.id} className="source-group" data-manager={manager.id}>
                      <button
                        className="group-row cyan"
                        aria-expanded={!collapsed}
                        type="button"
                        onClick={() => {
                          const next = new Set(closed)
                          if (!next.delete(manager.id)) next.add(manager.id)
                          setClosed(next)
                        }}
                      >
                        {collapsed ? <ChevronRight size={14} /> : <ChevronDown size={14} />}
                        <strong>{manager.name}</strong>
                        <small>{entries.length}</small>
                        <span className="group-rule" />
                      </button>
                      {!collapsed &&
                        entries.map((b, n) => (
                          <button
                            key={sourceKey(b)}
                            type="button"
                            className={`bucket-grid bucket-entry${item === b ? ' selected' : ''}`}
                            onClick={() => select(sourceKey(b))}
                            onDoubleClick={() =>
                              go('packages', { view: 'catalog', bucket: sourceKey(b) })
                            }
                          >
                            <span>
                              <span
                                className={`info-icon ${['cyan', 'purple', 'amber', 'green', 'pink'][n % 5]}`}
                              >
                                <Database size={17} />
                              </span>
                              <span>
                                <b>
                                  {b.name}{' '}
                                  <span className="manager-tag" data-manager={b.manager.id}>
                                    {b.manager.name}
                                  </span>
                                </b>
                                <small title={b.source ?? b.path}>{b.source ?? b.path}</small>
                              </span>
                            </span>
                            <span>{b.count?.toLocaleString() ?? t('在线', 'Online')}</span>
                            <span>
                              {
                                installed.filter((p) => p.manager === b.manager && p.source === b.name)
                                  .length
                              }
                            </span>
                            <span>{shortDate(b.updated ?? 0)}</span>
                          </button>
                        ))}
                    </section>
                  )
                })}
              </div>
            </>
          ) : (
            <Empty
              icon={Database}
              title={query ? t('没有匹配的软件源', 'No matches') : t('尚未添加软件源', 'No buckets yet')}
              action={
                canAdd && !query && <Button onClick={showAdd}>{t('添加软件源', 'Add a bucket')}</Button>
              }
            />
          )}
        </div>
        {item && (
          <aside className="inspector bucket-detail">
            <div className="inspector-head">
              <Database size={25} />
              <h2>{item.name}</h2>
              <span className="flex-gap" />
              {item.remove && (
                <Tool
                  disabled={!canAdd}
                  icon={Trash2}
                  kind="quiet"
                  label={t('移除软件源', 'Remove bucket')}
                  onClick={() => item.remove && submit([item.remove])}
                />
              )}
            </div>
            <div className="primary-actions">
              <Button
                icon={PackageSearch}
                kind="primary"
                onClick={() => go('packages', { view: 'catalog', bucket: sourceKey(item) })}
              >
                {t('浏览软件包', 'Browse packages')}
              </Button>
              {sync && (
                <Tool
                  label={t(`同步 ${item.manager.name} 软件源`, `Sync ${item.manager.name} sources`)}
                  icon={CloudSync}
                  onClick={() => submit([sync])}
                />
              )}
              {item.path && !client.mode.demo && (
                <Tool
                  icon={FolderOpen}
                  label={t('打开目录', 'Open directory')}
                  onClick={() => open({ kind: 'bucket', name: item.name })}
                />
              )}
            </div>
            {(
              [
                [t('包管理器', 'Package manager'), item.manager.name],
                [t('软件源', 'Source'), item.source],
                ...(item.path ? [[t('本地目录', 'Local folder'), item.path]] : []),
              ] as [string, string | null][]
            ).map(([title, value]) => (
              <div key={title} className="details-block">
                <div className="minor-title">{title}</div>
                {value ? (
                  <button type="button" className="path-line" onClick={() => copy(value)}>
                    <span>{value}</span>
                    <Copy size={14} />
                  </button>
                ) : (
                  '—'
                )}
              </div>
            ))}
            <div className="details-block">
              <div className="minor-title">
                {t('来自此源的已安装软件', 'Installed from this source')}
              </div>
              <div className="dependencies">
                {installed
                  .filter((p) => p.manager === item.manager && p.source === item.name)
                  .map((p) => (
                    <Button key={p.key} onClick={() => go('packages', { packageId: p.key })}>
                      {p.name}
                    </Button>
                  ))}
              </div>
            </div>
          </aside>
        )}
      </section>
      {adding && (
        <Modal
          onClose={close}
          icon={Database}
          title={t('添加 Scoop 软件源', 'Add Scoop bucket')}
          actions={
            <>
              <Button onClick={close}>{t('取消', 'Cancel')}</Button>
              <Button kind="primary" disabled={!valid} onClick={finish}>
                {t('下一步', 'Continue')}
              </Button>
            </>
          }
        >
          {suggested.length > 0 && (
            <div className="dependencies">
              {suggested.map((value) => (
                <Button
                  key={value}
                  selected={name === value}
                  onClick={() => {
                    setName(value)
                    setUrl('')
                  }}
                >
                  {value}
                </Button>
              ))}
            </div>
          )}
          <label className="field">
            {t('名称', 'Name')}
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="extras"
              maxLength={150}
            />
          </label>
          <label className="field">
            {t('Git 仓库地址（官方已知软件源可留空）', 'Git URL (optional for known buckets)')}
            <input
              value={url}
              placeholder="https://github.com/owner/bucket.git"
              onChange={(e) => setUrl(e.target.value)}
            />
          </label>
          {exists(name.trim()) && (
            <small className="destructive">{t('该软件源已存在', 'This bucket already exists')}</small>
          )}
          {!repositoryValid(url.trim()) && (
            <small className="destructive">
              {t('请输入不带凭据的 HTTPS 仓库地址', 'Use an HTTPS repository URL without credentials')}
            </small>
          )}
        </Modal>
      )}
    </>
  )
}
