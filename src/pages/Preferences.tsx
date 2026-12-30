import {
  Check,
  CloudDownload,
  CodeXml,
  Download,
  ExternalLink,
  FileDown,
  FileUp,
  FolderOpen,
  HardDrive,
  Keyboard,
  Monitor,
  Moon,
  Palette,
  Settings2,
  Sun,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { useState } from 'react'
import logo from '../../resources/pilot.svg'
import { Button, Segment, Select, Switch, Tool } from '../components/Base.tsx'
import { Nav } from '../components/Chrome.tsx'
import { usePilot } from '../lib/context.ts'
import type { Settings } from '../lib/types.ts'

function Setting({ label, detail, children }: { label: string; detail?: string; children: ReactNode }) {
  return (
    <div className="setting-row">
      <div>
        <h3>{label}</h3>
        {detail && <small>{detail}</small>}
      </div>
      {children}
    </div>
  )
}
function Paths() {
  const { prefs, t, client, configure, catalog, toast, fail } = usePilot()
  const [draft, edit] = useState({
    root: prefs.root ?? '',
    cli: prefs.cli ?? '',
    connections: String(prefs.connections),
    proxy: prefs.proxy ?? '',
    dns: prefs.dns ?? '',
    adapter: prefs.adapter ?? '',
  })
  const update = (field: keyof typeof draft, value: string) => edit((s) => ({ ...s, [field]: value }))
  const save = async () => {
    const changes = {
      root: draft.root.trim() || null,
      cli: draft.cli.trim() || null,
      connections: Number(draft.connections),
      proxy: draft.proxy.trim() || null,
      dns: draft.dns.trim() || null,
      adapter: draft.adapter.trim() || null,
    }
    if (!Number.isInteger(changes.connections) || changes.connections < 1 || changes.connections > 128) {
      toast(t('连接数应为 1 至 128 的整数', 'Enter an integer from 1 to 128'), true)
      return
    }
    if (await configure(changes)) toast(t('已保存设置', 'Settings saved'))
  }
  const browse = async (cli: boolean) => {
    try {
      const path = await client.choosePath(cli)
      if (path) update(cli ? 'cli' : 'root', path)
    } catch (err) {
      fail(err)
    }
  }
  const env = catalog.environment
  const fields: [keyof typeof draft, string, string][] = [
    ['root', t('Scoop 根目录', 'Scoop root'), env.root],
    ['cli', t('自定义 MDM CLI 路径', 'Custom MDM CLI path'), env.mdm ?? 'misterdownloadmanager-cli.exe'],
    ['connections', t('并行连接数', 'Parallel connections'), '1 – 128'],
    ['proxy', t('代理地址（不含密码）', 'Proxy URL (no password)'), 'http://127.0.0.1:7890'],
    ['dns', 'DNS', 'system'],
    ['adapter', t('网络适配器', 'Network adapter'), 'Ethernet'],
  ]
  return (
    <>
      <h2 className="section-heading">
        <HardDrive size={18} />
        {t('路径与下载参数', 'Paths and download options')}
      </h2>
      <div className="surface settings-group">
        {fields.map(([key, label, hint]) => (
          <Setting
            key={key}
            label={label}
            detail={
              key === 'root'
                ? t(
                    '留空自动检测，保存后重新扫描。',
                    'Leave blank to detect automatically. Saving rescans the catalog.',
                  )
                : undefined
            }
          >
            <div className="edit-line">
              <input
                aria-label={label}
                type={key === 'connections' ? 'number' : 'text'}
                min={1}
                max={128}
                value={draft[key]}
                placeholder={hint}
                disabled={client.mode.demo && (key === 'cli' || key === 'root')}
                onChange={(e) => update(key, e.target.value)}
              />
              {!client.mode.demo && (key === 'root' || key === 'cli') && (
                <Tool
                  icon={FolderOpen}
                  label={`${t('浏览', 'Browse')} ${label}`}
                  onClick={() => void browse(key === 'cli')}
                />
              )}
            </div>
          </Setting>
        ))}
        <div className="settings-save">
          <small>
            {client.mode.demo
              ? t('预览模式不会访问本机目录。', 'Preview does not access local folders.')
              : t('连接、代理、DNS 和适配器仅用于 MDM CLI。', 'Network options apply only to MDM CLI.')}
          </small>
          <Button kind="primary" icon={Check} onClick={() => void save()}>
            {t('保存参数', 'Save options')}
          </Button>
        </div>
      </div>
    </>
  )
}

export function Preferences() {
  const { prefs, t, configure, catalog, client, submit, importList, exportList, help, open } = usePilot()
  const env = catalog.environment
  const toggles: [
    keyof Pick<
      Settings,
      'metrics' | 'compact' | 'inspector' | 'opaque' | 'reduceMotion' | 'minimizeToTray' | 'pinned'
    >,
    string,
    string?,
  ][] = [
    ['metrics', t('显示概览', 'Show overview')],
    ['inspector', t('显示详情栏', 'Show details panel')],
    ['compact', t('紧凑行高', 'Compact rows')],
    ['reduceMotion', t('减少动画', 'Reduce motion')],
    ['pinned', t('窗口置顶', 'Always on top')],
    [
      'opaque',
      t('不透明窗口', 'Opaque window'),
      t('关闭 Windows 11 的 Mica 背景效果。', 'Disable Mica on Windows 11.'),
    ],
    [
      'minimizeToTray',
      t('关闭时最小化到托盘', 'Close to system tray'),
      t('可从托盘菜单退出。', 'Quit using the tray menu.'),
    ],
  ]
  return (
    <>
      <Nav>
        <Tool label={t('快捷键', 'Shortcuts')} icon={Keyboard} onClick={help} />
      </Nav>
      <main className="workspace scroller preferences">
        <div className="settings-content">
          <h2 className="section-heading">
            <Palette size={18} />
            {t('外观与窗口', 'Appearance & window')}
          </h2>
          <div className="surface settings-group">
            <Setting label={t('主题', 'Theme')}>
              <Segment label={t('主题', 'Theme')}>
                <Button
                  icon={Monitor}
                  selected={prefs.theme === 'system'}
                  onClick={() => void configure({ theme: 'system' })}
                >
                  {t('跟随系统', 'System')}
                </Button>
                <Button
                  icon={Sun}
                  selected={prefs.theme === 'light'}
                  onClick={() => void configure({ theme: 'light' })}
                >
                  {t('浅色', 'Light')}
                </Button>
                <Button
                  icon={Moon}
                  selected={prefs.theme === 'dark'}
                  onClick={() => void configure({ theme: 'dark' })}
                >
                  {t('深色', 'Dark')}
                </Button>
              </Segment>
            </Setting>
            <Setting label={t('界面语言', 'Language')}>
              <Select
                label={t('界面语言', 'Language')}
                options={[
                  ['zh-CN', '简体中文'],
                  ['en-US', 'English'],
                ]}
                value={prefs.language}
                onChange={(s) => void configure({ language: s as Settings['language'] })}
              />
            </Setting>
            {toggles
              .filter(
                ([field]) =>
                  !client.mode.demo || !['minimizeToTray', 'opaque', 'pinned'].includes(field),
              )
              .map(([field, label, hint]) => (
                <Setting label={label} detail={hint} key={field}>
                  <Switch
                    label={label}
                    value={prefs[field]}
                    onChange={(v) => void configure({ [field]: v })}
                  />
                </Setting>
              ))}
          </div>
          <h2 className="section-heading">
            <Settings2 size={18} />
            {t('软件包管理', 'Package management')}
          </h2>
          <div className="surface settings-group">
            <Setting
              label={t('自动刷新本地列表', 'Refresh local catalog')}
              detail={t(
                '只读取本机文件，不联网同步或安装更新。',
                'Checks local files only. No network access or automatic updates.',
              )}
            >
              <Select
                label={t('刷新间隔', 'Refresh interval')}
                options={[
                  ['0', t('手动', 'Manual')],
                  ...[1, 5, 15, 30, 60].map((n): [string, string] => [
                    String(n),
                    n + t(' 分钟', ' min'),
                  ]),
                ]}
                value={String(prefs.refreshMinutes)}
                onChange={(s) => void configure({ refreshMinutes: Number(s) })}
              />
            </Setting>
            <Setting
              label={t('从清单补装软件', 'Restore missing apps')}
              detail={t(
                '预览清单，选择从本地软件源补装的软件。',
                'Review a list and install missing packages from local buckets.',
              )}
            >
              <Button icon={FileUp} onClick={importList} disabled={!env.scoop || !env.powershell}>
                {t('导入 Scoopfile', 'Import Scoopfile')}
              </Button>
            </Setting>
            <Setting
              label={t('导出软件清单', 'Export package list')}
              detail={t(
                '导出软件源、版本、架构和锁定状态，不包含本机配置。',
                'Export buckets, versions, architecture and holds. Local settings are omitted.',
              )}
            >
              <Button
                icon={FileDown}
                onClick={exportList}
                disabled={!catalog.packages.some((p) => p.installed)}
              >
                {t('导出 Scoopfile', 'Export Scoopfile')}
              </Button>
            </Setting>
          </div>
          <h2 className="section-heading">
            <CloudDownload size={18} />
            {t('下载引擎', 'Download engine')}
          </h2>
          <div className="surface settings-group">
            <Setting
              label={t('下载方式', 'Downloader')}
              detail={t(
                '自动模式优先使用 MDM，无法预下载时交由 Scoop 处理。',
                'Auto prefers MDM and falls back to Scoop when prefetching is unavailable.',
              )}
            >
              <Select
                label={t('下载方式', 'Downloader')}
                value={prefs.backend}
                onChange={(s) => void configure({ backend: s as Settings['backend'] })}
                options={[
                  ['auto', t('自动', 'Auto')],
                  ['scoop', t('Scoop 原生', 'Scoop native')],
                  ['mdm', t('仅 MDM', 'MDM only')],
                ]}
              />
            </Setting>
            {prefs.backend !== 'scoop' && (
              <Setting
                label={t('MDM 连接方式', 'MDM connection')}
                detail={
                  prefs.mode === 'ipc'
                    ? t(
                        '请先运行 MDM，再执行 misterdownloadmanager-cli api on 开启自动化接口。',
                        'Start MDM, then run misterdownloadmanager-cli api on to enable its automation API.',
                      )
                    : t(
                        '通过独立命令行进程下载并校验文件。',
                        'Download and verify with the command-line client.',
                      )
                }
              >
                <Select
                  label="MDM"
                  options={[
                    ['cli', t('命令行 CLI', 'Headless CLI')],
                    ['ipc', t('运行中的桌面版 IPC', 'Desktop app IPC')],
                  ]}
                  value={prefs.mode}
                  onChange={(s) => void configure({ mode: s as Settings['mode'] })}
                />
              </Setting>
            )}
            <Setting
              label="Mister Download Manager"
              detail={`CLI · ${env.mdm ? t('已检测到', 'Detected') : t('未检测到', 'Missing')}     IPC · ${env.ipc ? t('已连接', 'Connected') : t('未连接', 'Offline')}`}
            >
              {!env.mdm && env.winget ? (
                <Button icon={Download} onClick={() => submit([{ kind: 'installMdm' }])}>
                  {t('通过 WinGet 安装', 'Install via WinGet')}
                </Button>
              ) : (
                <Button icon={ExternalLink} onClick={() => open({ kind: 'mdm' })}>
                  {t('项目主页', 'Homepage')}
                </Button>
              )}
            </Setting>
          </div>
          <Paths />
        </div>
      </main>
    </>
  )
}
export function About() {
  const { t, client, open, help } = usePilot()
  return (
    <>
      <Nav />
      <main className="workspace scroller about">
        <div className="about-content">
          <img alt="" src={logo} width={74} />
          <h1>Scoop Pilot</h1>
          <p>{t('Windows 上的 Scoop 软件包管理工具', 'A Scoop package manager for Windows')}</p>
          <small>
            v{client.mode.version} · MIT{' '}
            {client.mode.demo ? ` · ${t('交互预览', 'Interactive preview')}` : ''}
          </small>
          <div className="button-row">
            <Button icon={CodeXml} kind="primary" onClick={() => open({ kind: 'repo' })}>
              GitHub
            </Button>
            <Button icon={Keyboard} onClick={help}>
              {t('快捷键', 'Shortcuts')}
            </Button>
          </div>
          <div className="surface settings-group">
            {(
              [
                ['scoop', 'Scoop', t('安装与软件包管理', 'Installation and package management')],
                [
                  'mdm',
                  'Mister Download Manager',
                  t('可选的多连接下载加速', 'Optional multi-connection downloads'),
                ],
                ['argus', 'Argus', t('界面设计参考', 'Interface design reference')],
              ] as const
            ).map(([kind, title, description]) => (
              <Setting key={kind} label={title} detail={description}>
                <Tool icon={ExternalLink} label={title} kind="quiet" onClick={() => open({ kind })} />
              </Setting>
            ))}
          </div>
          <small>
            {t(
              '软件包数据在本机读取。只有主动同步和下载等操作才会访问网络。',
              'The catalog is read locally. Online operations like syncing and downloads run on request.',
            )}
          </small>
        </div>
      </main>
    </>
  )
}
