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
  Download,
  Ellipsis,
  ExternalLink,
  FileJson,
  FolderOpen,
  Globe,
  History,
  Info,
  Layers,
  Lightbulb,
  Link2,
  LockKeyhole,
  LockKeyholeOpen,
  Star,
  Trash2,
  X,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { archLabel, bytes, command, shortDate, statusName } from '../lib/catalog.ts'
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
  if (item.size) details.push([t('缓存大小', 'Cache size'), bytes(item.size)])
  const modified = i?.updated ?? item.modified
  if (modified) details.push([t('上次变更', 'Modified'), shortDate(modified)])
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
              <Button
                key={d}
                onClick={() => go('packages', { view: 'catalog', query: d.split('/').pop() })}
              >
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
