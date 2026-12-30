import { CloudSync, Copy, Database, FolderOpen, PackageSearch, Plus, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { Button, Empty, Modal, Tool } from '../components/Base.tsx'
import { Nav } from '../components/Chrome.tsx'
import { active, shortDate } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'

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

export function Buckets() {
  const { t, query, go, catalog, submit, client, open, copy, jobs } = usePilot()
  const [adding, add] = useState(false)
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [selected, select] = useState('')
  const list = catalog.buckets.filter((b) =>
    [b.name, b.source].join(' ').toLowerCase().includes(query.trim().toLowerCase()),
  )
  const item = list.find((b) => b.name === selected) ?? list[0]
  const installed = catalog.packages.filter((p) => p.installed)
  const exists = (s: string) => catalog.buckets.some((b) => b.name.toLowerCase() === s.toLowerCase())
  const valid =
    /^[a-z0-9_][\w.+-]{0,149}$/i.test(name.trim()) &&
    !name.trim().endsWith('.') &&
    repositoryValid(url.trim()) &&
    !exists(name.trim())
  const syncing = jobs.some((j) => j.request.kind === 'sync' && active(j))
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
      submit([{ kind: 'addBucket', name: name.trim(), url: url.trim() || null }])
    }
  }
  return (
    <>
      <Nav>
        <Button
          icon={CloudSync}
          busy={syncing}
          disabled={!catalog.environment.scoop}
          onClick={() => submit([{ kind: 'sync' }])}
        >
          {t('同步软件源', 'Sync buckets')}
        </Button>
        <Button icon={Plus} kind="primary" disabled={!catalog.environment.scoop} onClick={showAdd}>
          {t('添加软件源', 'Add bucket')}
        </Button>
      </Nav>
      <section className="surface workspace bucket-workspace">
        <div className="bucket-list">
          <div className="page-head">
            <h2>
              {list.length} {t('个软件源', 'buckets')}
            </h2>
            <small>
              · {list.reduce((n, b) => n + b.count, 0).toLocaleString()} {t('个清单', 'manifests')}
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
                {list.map((b, n) => (
                  <button
                    key={b.name}
                    type="button"
                    className={`bucket-grid bucket-entry${item === b ? ' selected' : ''}`}
                    onClick={() => select(b.name)}
                    onDoubleClick={() => go('discover', { bucket: b.name })}
                  >
                    <span>
                      <span
                        className={`info-icon ${['cyan', 'purple', 'amber', 'green', 'pink'][n % 5]}`}
                      >
                        <Database size={17} />
                      </span>
                      <span>
                        <b>{b.name}</b>
                        <small title={b.source ?? b.path}>{b.source ?? b.path}</small>
                      </span>
                    </span>
                    <span>{b.count.toLocaleString()}</span>
                    <span>{installed.filter((p) => p.bucket === b.name).length}</span>
                    <span>{shortDate(b.updated)}</span>
                  </button>
                ))}
              </div>
            </>
          ) : (
            <Empty
              icon={Database}
              title={query ? t('没有匹配的软件源', 'No matches') : t('尚未添加软件源', 'No buckets yet')}
              action={!query && <Button onClick={showAdd}>{t('添加软件源', 'Add a bucket')}</Button>}
            />
          )}
        </div>
        {item && (
          <aside className="inspector bucket-detail">
            <div className="inspector-head">
              <Database size={25} />
              <h2>{item.name}</h2>
              <span className="flex-gap" />
              <Tool
                icon={Trash2}
                kind="quiet"
                label={t('移除软件源', 'Remove bucket')}
                onClick={() => submit([{ kind: 'removeBucket', name: item.name }])}
              />
            </div>
            <div className="primary-actions">
              <Button
                icon={PackageSearch}
                kind="primary"
                onClick={() => go('discover', { bucket: item.name })}
              >
                {t('浏览软件包', 'Browse packages')}
              </Button>
              {!client.mode.demo && (
                <Tool
                  icon={FolderOpen}
                  label={t('打开目录', 'Open directory')}
                  onClick={() => open({ kind: 'bucket', name: item.name })}
                />
              )}
            </div>
            {(
              [
                [t('仓库地址', 'Repository'), item.source],
                [t('本地目录', 'Local folder'), item.path],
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
                {t('来自此源的已安装软件', 'Installed from this bucket')}
              </div>
              <div className="dependencies">
                {installed
                  .filter((p) => p.bucket === item.name)
                  .map((p) => (
                    <Button key={p.id} onClick={() => go('packages', { packageId: p.id })}>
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
          title={t('添加软件源', 'Add bucket')}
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
