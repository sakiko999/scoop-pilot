import type { LucideIcon } from 'lucide-react'
import {
  ArchiveRestore,
  ArrowDownToLine,
  ArrowUp,
  CircleAlert,
  Clipboard,
  CloudDownload,
  CodeXml,
  Copy,
  Database,
  Download,
  Ellipsis,
  ExternalLink,
  FileJson,
  FolderOpen,
  Globe,
  HardDrive,
  History,
  Info,
  Layers,
  Lightbulb,
  Link2,
  LockKeyhole,
  LockKeyholeOpen,
  Monitor,
  PackageCheck,
  SquareTerminal,
  Star,
  Trash2,
  X,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { useState } from 'react'
import {
  active,
  archLabel,
  bytes,
  command,
  conflictingInstall,
  eligible,
  shortDate,
  statusName,
  statusOf,
} from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import type { Package, Request } from '../lib/types.ts'
import { Button, Menu, MenuItem, Tool } from './Base.tsx'
import { PackageIcon } from './Icon.tsx'

export function InfoLine({
  icon: Icon,
  label,
  children,
  color = 'cyan',
  onClick,
}: {
  icon: LucideIcon
  label: string
  children: ReactNode
  color?: string
  onClick?: () => void
}) {
  const content = (
    <>
      <span className={`info-icon ${color}`}>
        <Icon size={18} />
      </span>
      <div>
        <span className="info-label">{label}</span>
        <div className="info-value">{children}</div>
      </div>
    </>
  )
  return onClick ? (
    <button type="button" className="info-line clickable" onClick={onClick}>
      {content}
    </button>
  ) : (
    <div className="info-line">{content}</div>
  )
}

export function LocalInfo() {
  const { t, catalog, copy, open, go, client, prefs } = usePilot()
  const [hint, setHint] = useState(() => {
    try {
      return localStorage.getItem('pilot-hints') !== 'hidden'
    } catch {
      return true
    }
  })
  const { environment: env, cache } = catalog
  const mdmAvailable = prefs.mode === 'cli' ? !!env.mdm : env.ipc
  const usingMdm = prefs.backend === 'mdm' || (prefs.backend === 'auto' && mdmAvailable)
  const enginePath = prefs.mode === 'cli' ? env.mdm : 'IPC'
  return (
    <aside className="inspector local-info">
      <div className="inspector-head">
        <Monitor size={30} />
        <h2>{t('本机配置', 'Local environment')}</h2>
        <span className="flex-gap" />
        <Tool
          kind="quiet"
          icon={Copy}
          label={t('复制环境信息', 'Copy environment info')}
          onClick={() =>
            copy(`Scoop ${env.scoopVersion ?? ''}\n${env.root}\n${env.arch}\n${env.powershell ?? ''}`)
          }
        />
        <Tool
          kind="quiet"
          icon={FolderOpen}
          disabled={client.mode.demo || !env.scoop}
          label={t('打开 Scoop 目录', 'Open Scoop directory')}
          onClick={() => open({ kind: 'root' })}
        />
      </div>
      {hint && (
        <div className="tip-box">
          <div>
            <Lightbulb size={15} />
            {t('操作提示', 'Quick tips')}
            <span className="flex-gap" />
            <Tool
              label={t('关闭提示', 'Dismiss')}
              kind="quiet"
              icon={X}
              onClick={() => {
                setHint(false)
                try {
                  localStorage.setItem('pilot-hints', 'hidden')
                } catch {}
              }}
            />
          </div>
          <p>
            {t(
              '单击软件包查看详情，再次单击取消选择。',
              'Select a package for details. Select it again to return here.',
            )}
          </p>
          <p>
            {t(
              '按住 Ctrl 或 Shift 选择多项，右键查看更多操作。',
              'Use Ctrl or Shift to select several. Right-click for more actions.',
            )}
          </p>
        </div>
      )}
      <InfoLine icon={PackageCheck} label="Scoop" onClick={() => go('settings')}>
        {env.scoop
          ? `Scoop ${env.scoopVersion ? `v${env.scoopVersion}` : ''} · ${archLabel(env.arch)}`
          : t('未检测到 Scoop', 'Scoop not found')}
        <small title={env.root}>{env.root}</small>
      </InfoLine>
      <InfoLine icon={SquareTerminal} color="purple" label={t('命令环境', 'Shell')}>
        {env.powershell?.split(/[\\/]/).pop() ?? '—'}
        <small title={env.powershell ?? undefined}>{env.powershell}</small>
      </InfoLine>
      <InfoLine
        icon={Database}
        color="amber"
        label={t('软件源', 'Buckets')}
        onClick={() => go('buckets')}
      >
        {catalog.buckets.map((b) => b.name).join(' · ') || '—'}
        <small>
          {catalog.buckets.reduce((n, b) => n + b.count, 0).toLocaleString()}{' '}
          {t('个可用清单', 'manifests')}
        </small>
      </InfoLine>
      <InfoLine
        icon={HardDrive}
        color="green"
        label={t('下载缓存', 'Download cache')}
        onClick={() => go('cache')}
      >
        {bytes(
          cache.reduce((sum, f) => sum + f.size, 0),
          2,
        )}
        <small title={env.cache}>{env.cache}</small>
      </InfoLine>
      <InfoLine
        icon={CloudDownload}
        color="pink"
        label={t('下载引擎', 'Downloader')}
        onClick={() => go('settings')}
      >
        {usingMdm ? 'Mister Download Manager' : 'Scoop'}
        <small title={usingMdm && mdmAvailable ? (enginePath ?? undefined) : undefined}>
          {usingMdm
            ? mdmAvailable
              ? enginePath
              : t('当前连接方式不可用', 'Selected integration unavailable')
            : prefs.backend === 'auto'
              ? t('未检测到 MDM，已使用 Scoop', 'MDM unavailable, using Scoop')
              : t('使用 Scoop 内置下载器', 'Using the built-in Scoop downloader')}
        </small>
      </InfoLine>
    </aside>
  )
}

function defaultRequest(item: Package): Request {
  if (!item.installed) return { kind: 'install', id: item.id }
  if (item.installed.held) return { kind: 'unhold', id: item.id }
  if (item.updatable) return { kind: 'update', id: item.id }
  return { kind: 'reset', id: item.id, version: null }
}
export function PackageMenu({ item, close }: { item: Package; close: () => void }) {
  const { t, submit, open, copy, manifest, catalog, client, jobs } = usePilot()
  const { installed: i, id } = item
  const blocked =
    (!!i?.global && !catalog.environment.admin) ||
    jobs.some((j) => active(j) && 'id' in j.request && j.request.id === id)
  const run = (req: Request) => {
    close()
    submit([req])
  }
  return (
    <>
      {!i && (
        <MenuItem
          icon={Download}
          disabled={blocked || !item.supported || !!conflictingInstall([item], catalog)}
          onClick={() => run({ kind: 'install', id })}
        >
          {t('安装', 'Install')}
        </MenuItem>
      )}
      {eligible(item, catalog) && (
        <MenuItem icon={ArrowUp} disabled={blocked} onClick={() => run({ kind: 'update', id })}>
          {t('更新', 'Update')}
        </MenuItem>
      )}
      {i && (
        <MenuItem
          icon={i.held ? LockKeyholeOpen : LockKeyhole}
          disabled={blocked}
          onClick={() => run({ kind: i.held ? 'unhold' : 'hold', id })}
        >
          {i.held ? t('解除锁定', 'Unhold') : t('锁定版本', 'Hold version')}
        </MenuItem>
      )}
      {item.latest && item.supported && (
        <MenuItem
          icon={ArrowDownToLine}
          disabled={blocked}
          onClick={() => run({ kind: 'download', id })}
        >
          {t('仅下载到缓存', 'Download to cache')}
        </MenuItem>
      )}
      {i && (
        <>
          <MenuItem
            icon={Link2}
            disabled={
              blocked ||
              (!i.global && catalog.packages.some((p) => p.name === item.name && p.installed?.global))
            }
            onClick={() => run({ kind: 'reset', id, version: null })}
          >
            {t('重建链接', 'Reset links')}
          </MenuItem>
          {i.previous.length > 0 && (
            <MenuItem
              icon={ArchiveRestore}
              disabled={blocked}
              onClick={() => run({ kind: 'cleanup', id })}
            >
              {t('清理旧版本', 'Clean old versions')}
            </MenuItem>
          )}
        </>
      )}
      <hr />
      {i && !client.mode.demo && (
        <MenuItem
          icon={FolderOpen}
          onClick={() => {
            close()
            open({ kind: 'app', id })
          }}
        >
          {t('打开安装目录', 'Open install folder')}
        </MenuItem>
      )}
      <MenuItem
        icon={FileJson}
        onClick={() => {
          close()
          manifest(id)
        }}
      >
        {t('查看清单', 'View manifest')}
      </MenuItem>
      <MenuItem
        icon={Clipboard}
        onClick={() => {
          close()
          copy(command(defaultRequest(item)))
        }}
      >
        {t('复制命令', 'Copy command')}
      </MenuItem>
      {i && (
        <>
          <hr />
          <MenuItem
            danger
            icon={Trash2}
            disabled={blocked}
            hotkey="Del"
            onClick={() => run({ kind: 'uninstall', id })}
          >
            {t('卸载', 'Uninstall')}
          </MenuItem>
        </>
      )}
    </>
  )
}

export function Inspector({
  item,
  star,
  toggleStar,
  onClose,
}: {
  item: Package
  star: boolean
  toggleStar: () => void
  onClose: () => void
}) {
  const { t, catalog, jobs, open, copy, go, submit, client, manifest } = usePilot()
  const { installed: i, id } = item
  const req = defaultRequest(item)
  const task = jobs.find((j) => active(j) && 'id' in j.request && j.request.id === id)
  const noRight = !!i?.global && !catalog.environment.admin
  const conflict = !i && !!conflictingInstall([item], catalog)
  const canUpdate = eligible(item, catalog)
  const blocked = noRight || (!i && !item.supported) || !!task || conflict
  const primary: Request = canUpdate || !i || i.held ? req : { kind: 'hold', id }
  const details: [string, string][] = [
    [t('软件源', 'Bucket'), item.bucket],
    [t('架构', 'Architecture'), archLabel(item.arch)],
    [t('许可证', 'License'), item.license ?? '—'],
  ]
  if (i)
    details.push(
      [t('安装范围', 'Scope'), i.global ? t('全局', 'Global') : t('当前用户', 'Current user')],
      [t('上次变更', 'Modified'), shortDate(i.updated)],
    )
  const version = i?.version ?? item.latest
  return (
    <aside className="inspector package-inspector" key={id}>
      <div className="inspector-head package-head">
        <PackageIcon name={item.name} size={35} />
        <div className="detail-title">
          <h2 title={item.name}>{item.name}</h2>
          <small>
            {version} · {statusName(statusOf(item), t)}
          </small>
        </div>
        <span className="flex-gap" />
        <Tool
          label={star ? t('取消收藏', 'Remove favorite') : t('收藏', 'Add favorite')}
          icon={Star}
          className={star ? 'favorite' : ''}
          kind="quiet"
          onClick={toggleStar}
        />
        <Tool label={t('取消选择', 'Clear selection')} icon={X} kind="quiet" onClick={onClose} />
      </div>
      <p className="description">
        {item.description || t('暂无软件描述。', 'No description available.')}
      </p>
      <div className="primary-actions">
        {task ? (
          <Button icon={CloudDownload} kind="primary" onClick={() => go('tasks', { taskId: task.id })}>
            {t('查看任务', 'View task')}
          </Button>
        ) : (
          <Button
            kind="primary"
            icon={!i ? Download : canUpdate ? ArrowUp : i.held ? LockKeyholeOpen : LockKeyhole}
            disabled={blocked}
            onClick={() => submit([primary])}
          >
            {!i
              ? t('安装', 'Install')
              : canUpdate
                ? t('更新至 ', 'Update to ') + item.latest
                : i.held
                  ? t('解除锁定', 'Unhold')
                  : t('锁定版本', 'Hold version')}
          </Button>
        )}
        {i && (
          <Tool
            label={t('卸载', 'Uninstall')}
            icon={Trash2}
            disabled={!!task || noRight}
            onClick={() => submit([{ kind: 'uninstall', id }])}
          />
        )}
        <Menu icon={Ellipsis} label={t('软件包操作', 'Package actions')}>
          {(close) => <PackageMenu close={close} item={item} />}
        </Menu>
      </div>
      {(noRight || conflict || !item.supported || !item.latest || i?.broken) && (
        <div className="inline-alert">
          <CircleAlert size={16} />
          {noRight
            ? t('管理全局软件包需要管理员权限。', 'Administrator privileges required.')
            : conflict
              ? t('已从其他软件源安装同名软件。', 'Already installed from another bucket.')
              : !item.supported
                ? t('当前架构不受支持。', 'Architecture not supported.')
                : !item.latest
                  ? t('本地软件源不包含此清单。', 'Missing from local buckets.')
                  : t('安装元数据不完整。', 'Incomplete installation metadata.')}
        </div>
      )}
      <div className="details-block">
        <div className="minor-title">
          <Info size={15} />
          {t('软件包信息', 'Package information')}
        </div>
        <dl>
          {details.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
        {item.homepage && (
          <button type="button" className="inline-link" onClick={() => open({ kind: 'homepage', id })}>
            <Globe size={14} />
            <span>{new URL(item.homepage).hostname}</span>
            <ExternalLink size={12} />
          </button>
        )}
      </div>
      {item.depends.length > 0 && (
        <div className="details-block">
          <div className="minor-title">
            <Layers size={15} />
            {t('依赖项', 'Dependencies')}
            <small>{item.depends.length}</small>
          </div>
          <div className="dependencies">
            {item.depends.map((d) => (
              <Button key={d} onClick={() => go('discover', { query: d.split('/').pop() })}>
                {d}
              </Button>
            ))}
          </div>
        </div>
      )}
      {i && i.previous.length > 0 && (
        <div className="details-block">
          <div className="minor-title">
            <History size={15} />
            {t('本地旧版本', 'Previous versions')}
          </div>
          {i.previous.map((v) => (
            <div key={v} className="version-entry">
              <span>{v}</span>
              <Button
                kind="quiet"
                disabled={blocked}
                onClick={() => submit([{ kind: 'reset', id, version: v }])}
              >
                {t('切换', 'Switch')}
              </Button>
            </div>
          ))}
        </div>
      )}
      <div className="details-block">
        <div className="minor-title">
          <CodeXml size={15} />
          {t('清单与路径', 'Manifest & paths')}
        </div>
        <button type="button" className="inline-link" onClick={() => manifest(id)}>
          <FileJson size={14} />
          {t('查看清单', 'View manifest')}
        </button>
        {i && (
          <button
            type="button"
            className="path-line"
            title={i.location}
            onClick={() => (client.mode.demo ? copy(i.location) : open({ kind: 'app', id }))}
          >
            <FolderOpen size={14} />
            <span>{i.location}</span>
          </button>
        )}
        <button
          type="button"
          className="command"
          title={t('复制命令', 'Copy command')}
          onClick={() => copy(command(primary))}
        >
          <span>{command(primary)}</span>
          <Copy size={14} />
        </button>
      </div>
      {item.notes.length > 0 && (
        <div className="details-block">
          <div className="minor-title">
            <Lightbulb size={15} />
            {t('安装说明', 'Notes')}
          </div>
          <pre>{item.notes.join('\n')}</pre>
        </div>
      )}
    </aside>
  )
}
