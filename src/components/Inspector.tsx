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
  Settings2,
  Star,
  Trash2,
  X,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { useState } from 'react'
import { archLabel, command, shortDate, statusName } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import {
  type Action,
  type ManagedPackage as Package,
  primaryAction,
  sourceLabel,
} from '../lib/managers/model.ts'

import { Button, Menu, MenuItem, Tool } from './Base.tsx'
import { PackageIcon } from './Icon.tsx'
import { InstallationPaths } from './InstallationPaths.tsx'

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
  const { t, catalog, copy, go, prefs, library } = usePilot()
  const [hint, setHint] = useState(() => {
    try {
      return localStorage.getItem('pilot-hints') !== 'hidden'
    } catch {
      return true
    }
  })
  const env = catalog.environment
  const overview = library.connections.map(
    ({ manager, path, inventory, enabled, error, pending, ready }) => ({
      manager,
      state: !enabled
        ? t('已关闭', 'Off')
        : !path
          ? t('未检测到', 'Not found')
          : !ready
            ? t('环境不完整', 'Setup required')
            : pending
              ? t('正在读取…', 'Scanning…')
              : error
                ? t('读取失败', 'Read failed')
                : [
                    inventory?.version,
                    `${inventory?.packages.filter((p) => p.installed).length ?? 0} ${t('个已安装', 'installed')}`,
                  ]
                    .filter(Boolean)
                    .join(' · '),
      detail: error || path || manager.describe(t),
    }),
  )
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
            copy(
              overview
                .map(({ manager, state, detail }) => `${manager.name} · ${state}\n${detail}`)
                .join('\n'),
            )
          }
        />
        <Tool
          icon={Settings2}
          label={t('管理包管理器', 'Manage package managers')}
          kind="quiet"
          onClick={() => go('settings', { section: 'package-managers' })}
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
              '单击行勾选并查看详情，再次单击取消勾选。',
              'Click a row to select it and see details. Click again to clear it.',
            )}
          </p>
          <p>
            {t(
              '单击多行可批量操作。按住 Shift 选择范围，右键查看更多操作。',
              'Click more rows to build a selection. Shift selects a range. Right-click for more actions.',
            )}
          </p>
        </div>
      )}
      {overview.map(({ manager, state, detail }, index) => (
        <InfoLine
          key={manager.id}
          icon={PackageCheck}
          color={index % 2 ? 'purple' : 'cyan'}
          label={manager.name}
          onClick={() => go('settings', { section: 'package-managers' })}
        >
          {state}
          <small title={detail}>{detail}</small>
        </InfoLine>
      ))}
      <InfoLine
        icon={Database}
        color="amber"
        label={t('软件源', 'Sources')}
        onClick={() => go('buckets')}
      >
        {library.sources.map((b) => b.name).join(' · ') || '—'}
        <small>
          {library.items.filter((p) => p.latest && !p.manager.search).length.toLocaleString()}{' '}
          {t('个本地清单', 'local manifests')}
        </small>
      </InfoLine>
      <InfoLine
        icon={CloudDownload}
        color="green"
        label={t('GitHub 下载加速', 'GitHub downloads')}
        onClick={() => go('settings', { section: 'github-acceleration' })}
      >
        GHProxy · {prefs.ghproxyEnabled ? t('已开启', 'On') : t('已关闭', 'Off')}
        <small>
          {prefs.ghproxyEnabled ? prefs.ghproxyUrl : t('使用原始下载地址', 'Using original URLs')}
        </small>
      </InfoLine>
      <InfoLine icon={HardDrive} color="pink" label={t('系统环境', 'System')}>
        {archLabel(env.arch)} ·{' '}
        {env.admin ? t('管理员', 'Administrator') : t('标准权限', 'Standard user')}
        <small title={env.powershell ?? undefined}>
          {env.powershell ?? t('未找到 PowerShell', 'PowerShell not found')}
        </small>
      </InfoLine>
    </aside>
  )
}

export function PackageMenu({ item, close }: { item: Package; close: () => void }) {
  const { t, submit, open, copy, details, client, library } = usePilot()
  const { installed: i, id, actions } = item
  const blocked = library.pending.has(item.key)
  const primary = primaryAction(item)
  const options: [Action, LucideIcon, string][] = [
    ['install', Download, t('安装', 'Install')],
    ['update', ArrowUp, t('更新', 'Update')],
    ['hold', LockKeyhole, t('锁定版本', 'Hold version')],
    ['unhold', LockKeyholeOpen, t('解除锁定', 'Unhold')],
    ['download', ArrowDownToLine, t('仅下载到缓存', 'Download to cache')],
    ['reset', Link2, t('重建链接', 'Reset links')],
    ['cleanup', ArchiveRestore, t('清理旧版本', 'Clean old versions')],
  ]
  return (
    <>
      {options.map(([action, icon, label]) => {
        const request = actions[action]
        return (
          request && (
            <MenuItem
              key={action}
              icon={icon}
              disabled={blocked}
              onClick={() => {
                close()
                submit([request])
              }}
            >
              {label}
            </MenuItem>
          )
        )
      })}
      {options.some(([action]) => actions[action]) && <hr />}
      {i?.location && !client.mode.demo && (
        <MenuItem
          icon={FolderOpen}
          onClick={() => {
            close()
            open({ kind: 'app', manager: item.manager.id, instance: item.instance?.key, id })
          }}
        >
          {t('打开安装目录', 'Open install folder')}
        </MenuItem>
      )}
      {item.manager.details && (
        <MenuItem
          icon={FileJson}
          onClick={() => {
            close()
            details(item)
          }}
        >
          {item.manager.details.label(t)}
        </MenuItem>
      )}
      <MenuItem
        icon={Copy}
        onClick={() => {
          close()
          copy(id)
        }}
      >
        {t('复制软件包 ID', 'Copy package ID')}
      </MenuItem>
      {primary && (
        <MenuItem
          icon={Clipboard}
          onClick={() => {
            close()
            copy(command(primary))
          }}
        >
          {t('复制命令', 'Copy command')}
        </MenuItem>
      )}
      {actions.uninstall && (
        <>
          <hr />
          <MenuItem
            danger
            icon={Trash2}
            disabled={blocked}
            hotkey="Del"
            onClick={() => {
              close()
              if (actions.uninstall) submit([actions.uninstall])
            }}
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
  related,
  selectTarget,
  star,
  toggleStar,
  onClose,
}: {
  item: Package
  related: Package[]
  selectTarget: (key: string) => void
  star: boolean
  toggleStar: () => void
  onClose: () => void
}) {
  const { t, library, open, copy, go, submit, client, details: showDetails } = usePilot()
  const { installed: i, id, actions } = item
  const primary = primaryAction(item)
  const task = library.pending.get(item.key)
  const canUpdate = !!actions.update
  const details: [string, string][] = [
    [t('来源', 'Source'), sourceLabel(item)],
    [t('软件包 ID', 'Package ID'), id],
  ]
  if (item.arch) details.push([t('架构', 'Architecture'), archLabel(item.arch)])
  if (item.license) details.push([t('许可证', 'License'), item.license])
  if (i?.global !== undefined)
    details.push([
      t('安装范围', 'Scope'),
      item.instance
        ? t('全局工具', 'Global tool')
        : i.global
          ? t('全局', 'Global')
          : t('当前用户', 'Current user'),
    ])
  if (i?.updated) details.push([t('上次变更', 'Modified'), shortDate(i.updated)])
  if (i?.pin) details.push([t('锁定规则', 'Pin'), i.pin])
  const version = i?.version ?? item.latest
  return (
    <aside className="inspector package-inspector" key={item.key}>
      <div className="inspector-head package-head">
        <PackageIcon name={item.icon} size={35} />
        <div className="detail-title">
          <h2 title={item.name}>{item.name}</h2>
          <small>
            {version} · {statusName(item.status, t)}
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
      {item.description ? (
        <p className="description">{item.description}</p>
      ) : (
        <button
          type="button"
          className="description package-id"
          aria-label={t('复制软件包 ID', 'Copy package ID')}
          title={t('复制软件包 ID', 'Copy package ID')}
          onClick={() => copy(id)}
        >
          {id} <Copy size={13} />
        </button>
      )}
      {related.length > 1 && (
        <fieldset className="target-switch" aria-label={t('选择安装位置', 'Choose installation')}>
          {related.map((p) => (
            <button
              type="button"
              key={p.key}
              title={p.instance?.root}
              aria-pressed={p.key === item.key}
              onClick={() => selectTarget(p.key)}
            >
              <b>{p.manager.name}</b>
              <small>{p.installed?.version ?? t('未安装', 'Not installed')}</small>
            </button>
          ))}
        </fieldset>
      )}
      <div className="primary-actions">
        {task ? (
          <Button icon={CloudDownload} kind="primary" onClick={() => go('tasks', { taskId: task })}>
            {t('查看任务', 'View task')}
          </Button>
        ) : primary ? (
          <Button
            kind="primary"
            icon={!i ? Download : canUpdate ? ArrowUp : i.held ? LockKeyholeOpen : LockKeyhole}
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
        ) : item.manager.details ? (
          <Button icon={FileJson} onClick={() => showDetails(item)}>
            {item.manager.details.label(t)}
          </Button>
        ) : null}
        {actions.uninstall && (
          <Tool
            label={t('卸载', 'Uninstall')}
            icon={Trash2}
            disabled={!!task}
            onClick={() => actions.uninstall && submit([actions.uninstall])}
          />
        )}
        <Menu icon={Ellipsis} label={t('软件包操作', 'Package actions')}>
          {(close) => <PackageMenu close={close} item={item} />}
        </Menu>
      </div>
      {item.warning && (
        <div className="inline-alert">
          <CircleAlert size={16} />
          {item.warning(t)}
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
              <dd title={value}>{value}</dd>
            </div>
          ))}
        </dl>
        {item.instance && <InstallationPaths instance={item.instance} location={i?.location} />}
        {item.homepage && (
          <button
            type="button"
            className="inline-link"
            onClick={() =>
              open({ kind: 'homepage', manager: item.manager.id, id, instance: item.instance?.key })
            }
          >
            <Globe size={14} />
            <span>{new URL(item.homepage).hostname}</span>
            <ExternalLink size={12} />
          </button>
        )}
      </div>
      {item.depends && item.depends.length > 0 && (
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
      {i?.previous && i.previous.length > 0 && (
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
                disabled={!!task || !actions.reset}
                onClick={() =>
                  actions.reset?.kind === 'reset' && submit([{ ...actions.reset, version: v }])
                }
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
          {t('详情与命令', 'Details & commands')}
        </div>
        {item.manager.details && (primary || task) && (
          <button type="button" className="inline-link" onClick={() => showDetails(item)}>
            <FileJson size={14} />
            {item.manager.details.label(t)}
          </button>
        )}
        {i?.location && (
          <button
            type="button"
            className="path-line"
            title={i.location}
            onClick={() =>
              client.mode.demo
                ? copy(i.location ?? '')
                : open({ kind: 'app', manager: item.manager.id, instance: item.instance?.key, id })
            }
          >
            <FolderOpen size={14} />
            <span>{i.location}</span>
          </button>
        )}
        {primary && (
          <button
            type="button"
            className="command"
            title={t('复制命令', 'Copy command')}
            onClick={() => copy(command(primary))}
          >
            <span>{command(primary)}</span>
            <Copy size={14} />
          </button>
        )}
      </div>
      {item.notes && item.notes.length > 0 && (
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
