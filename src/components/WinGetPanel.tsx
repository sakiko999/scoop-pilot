import {
  ArrowUpCircle,
  Copy,
  Download,
  ExternalLink,
  FileText,
  Globe,
  Info,
  LoaderCircle,
  LockKeyhole,
  LockKeyholeOpen,
  Monitor,
  RefreshCw,
  SquareTerminal,
  Trash2,
  X,
} from 'lucide-react'
import { useRef, useState } from 'react'
import { clock, command } from '../lib/catalog.ts'
import { usePilot } from '../lib/context.ts'
import type { Request, WinGetCatalog } from '../lib/types.ts'
import type { WinGetRow } from '../lib/winget.ts'
import { appIcon, rowAction } from '../lib/winget.ts'
import { Button, Modal, Tool } from './Base.tsx'
import { PackageIcon } from './Icon.tsx'

export function WinGetPanel({
  inventory,
  item,
  close,
  disabled,
}: {
  inventory: WinGetCatalog | null
  item?: WinGetRow
  close: () => void
  disabled: boolean
}) {
  const { t, catalog, copy, submit, open, client, prefs, go } = usePilot()
  const [details, show] = useState<{ text?: string; error?: string } | null>(null)
  const generation = useRef(0)
  const action = item && rowAction(item)
  const req: Request | null =
    item && action
      ? { kind: action, id: item.id }
      : item?.current && !item.multiple
        ? { kind: item.pin ? 'wingetUnpin' : 'wingetUninstall', id: item.id }
        : null
  const inspect = async (id: string) => {
    const current = ++generation.current
    show({})
    try {
      const text = await client.wingetShow(id)
      if (generation.current === current)
        show(text.trim() ? { text } : { error: t('未读取到软件详情。', 'No package details returned.') })
    } catch (e) {
      if (generation.current === current) show({ error: String(e) })
    }
  }
  const id = item?.id
  return (
    <aside className="inspector wing-panel" aria-label={t('WinGet 详情', 'WinGet details')}>
      {item ? (
        <>
          <div className="inspector-head">
            <PackageIcon name={appIcon(item.id)} size={36} />
            <div className="wing-title">
              <h2 title={item.name}>{item.name}</h2>
              <small>{item.id}</small>
            </div>
            <Tool
              icon={Copy}
              label={t('复制软件 ID', 'Copy package ID')}
              kind="quiet"
              onClick={() => copy(item.id)}
            />
            <Tool icon={X} label={t('关闭详情', 'Close details')} kind="quiet" onClick={close} />
          </div>
          {item.multiple ? (
            <p className="inline-alert">
              {t(
                '同一 ID 对应多条记录，请在终端确认要操作的版本。',
                'Multiple entries have this ID. Choose a specific version in a terminal.',
              )}
            </p>
          ) : (
            <div className="button-row wing-actions">
              {action && (
                <Button
                  kind="primary"
                  disabled={disabled}
                  icon={item.update ? ArrowUpCircle : Download}
                  onClick={() => submit([{ kind: action, id: item.id }])}
                >
                  {item.update ? t('升级', 'Upgrade') : t('安装', 'Install')}
                </Button>
              )}
              {item.current && inventory?.supportsPins && (
                <Tool
                  icon={item.pin ? LockKeyholeOpen : LockKeyhole}
                  label={item.pin ? t('解除锁定', 'Unpin') : t('锁定版本', 'Pin version')}
                  disabled={disabled}
                  onClick={() => submit([{ kind: item.pin ? 'wingetUnpin' : 'wingetPin', id: item.id }])}
                />
              )}
              {item.current && (
                <Button
                  icon={Trash2}
                  disabled={disabled}
                  onClick={() => submit([{ kind: 'wingetUninstall', id: item.id }])}
                >
                  {t('卸载', 'Uninstall')}
                </Button>
              )}
            </div>
          )}
          <div className="details-block">
            <h3 className="minor-title">
              <Info size={16} />
              {t('软件包信息', 'Package info')}
            </h3>
            <dl>
              <div>
                <dt>{t('当前版本', 'Installed')}</dt>
                <dd>{item.current ?? t('未安装', 'Not installed')}</dd>
              </div>
              <div>
                <dt>{t('可用版本', 'Available')}</dt>
                <dd className={item.update ? 'accent' : ''}>{item.latest ?? '—'}</dd>
              </div>
              {item.pin && (
                <div>
                  <dt>{t('锁定规则', 'Pin rule')}</dt>
                  <dd>{item.pin}</dd>
                </div>
              )}
              <div>
                <dt>{t('软件源', 'Source')}</dt>
                <dd>winget</dd>
              </div>
            </dl>
            <Button
              icon={FileText}
              kind="quiet"
              className="accent"
              onClick={() => void inspect(item.id)}
            >
              {t('查看详情与许可', 'Details and license')}
            </Button>
          </div>
          {req && (
            <div className="details-block">
              <h3 className="minor-title">
                <SquareTerminal size={16} />
                {t('预览命令', 'Command preview')}
              </h3>
              <button
                className="command wing-command"
                type="button"
                onClick={() => copy(command(req))}
                title={t('复制命令', 'Copy command')}
              >
                <span>{command(req)}</span>
                <Copy size={15} />
              </button>
            </div>
          )}
        </>
      ) : (
        <>
          <div className="inspector-head">
            <PackageIcon name="microsoft-windows-icon" size={32} />
            <div className="wing-title">
              <h2>WinGet</h2>
              <small>{inventory?.version ?? t('Windows 程序包管理器', 'Windows Package Manager')}</small>
            </div>
            <Tool
              kind="quiet"
              label={t('WinGet 使用说明', 'WinGet documentation')}
              icon={ExternalLink}
              onClick={() => open({ kind: 'winget' })}
            />
          </div>
          <div className="tip-box">
            <div>
              <Info size={15} />
              {t('操作提示', 'Quick tips')}
            </div>
            <p>
              {t(
                '输入软件名称或 ID 筛选列表，按 Enter 搜索 WinGet 社区源。',
                'Type a name or ID to filter, then press Enter to search the WinGet community source.',
              )}
            </p>
            <p>
              {t(
                '选中软件可查看详情和许可。只有 WinGet 允许升级的项目可批量升级。',
                'Select an app for details and licensing. Only eligible upgrades can be selected in bulk.',
              )}
            </p>
          </div>
          <div className="details-block">
            <h3 className="minor-title">
              <Monitor size={16} />
              {t('本机配置', 'This device')}
            </h3>
            <dl>
              <div>
                <dt>{t('软件源', 'Source')}</dt>
                <dd>winget</dd>
              </div>
              <div>
                <dt>{t('已安装', 'Installed')}</dt>
                <dd>{inventory?.packages.length ?? '—'}</dd>
              </div>
              <div>
                <dt>{t('可升级', 'Upgrades')}</dt>
                <dd>{inventory ? inventory.packages.filter((p) => p.available).length : '—'}</dd>
              </div>
              <div>
                <dt>{t('上次检查', 'Last checked')}</dt>
                <dd>{inventory ? clock(inventory.checkedAt) : '—'}</dd>
              </div>
            </dl>
            <button
              type="button"
              className="command wing-command"
              onClick={() => copy(catalog.environment.winget ?? 'winget')}
              title={t('复制路径', 'Copy path')}
            >
              <span>{catalog.environment.winget}</span>
              <Copy size={15} />
            </button>
          </div>
        </>
      )}
      <div className="details-block">
        <h3 className="minor-title">
          <Globe size={16} />
          {t('GitHub 下载加速', 'GitHub downloads')}
        </h3>
        <button
          className="wing-mirror"
          type="button"
          onClick={() => go('settings', { section: 'github-acceleration' })}
        >
          <span>GHProxy</span>
          <span className="accent">
            {prefs.ghproxyEnabled ? t('已开启', 'Enabled') : t('设置', 'Configure')}
          </span>
        </button>
        {prefs.ghproxyEnabled && <small>{prefs.ghproxyUrl}</small>}
      </div>
      {details && id && (
        <Modal
          title={id}
          icon={FileText}
          wide
          onClose={() => {
            generation.current++
            show(null)
          }}
          actions={
            details.text ? (
              <Button icon={Copy} onClick={() => copy(details.text ?? '')}>
                {t('复制详情', 'Copy details')}
              </Button>
            ) : undefined
          }
        >
          {details.error ? (
            <>
              <p>{details.error}</p>
              <Button icon={RefreshCw} onClick={() => void inspect(id)}>
                {t('重试', 'Retry')}
              </Button>
            </>
          ) : details.text ? (
            <pre className="json wing-info">{details.text}</pre>
          ) : (
            <p>
              <LoaderCircle size={17} className="spin" />{' '}
              {t('正在读取 WinGet 详情…', 'Reading WinGet details…')}
            </p>
          )}
        </Modal>
      )}
    </aside>
  )
}
