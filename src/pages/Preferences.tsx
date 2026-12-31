import {
  Activity,
  Check,
  CloudDownload,
  CodeXml,
  Copy,
  Download,
  ExternalLink,
  FileDown,
  FileUp,
  FolderOpen,
  Globe,
  HardDrive,
  Keyboard,
  Monitor,
  Moon,
  Palette,
  Settings2,
  Sun,
} from 'lucide-react'
import type { ReactNode } from 'react'
import { useLayoutEffect, useRef, useState } from 'react'
import logo from '../../resources/pilot.svg'
import { Button, Segment, Select, Switch, Tool } from '../components/Base.tsx'
import { Toolbar } from '../components/Chrome.tsx'
import { InstallationPaths } from '../components/InstallationPaths.tsx'
import { SourcePicker } from '../components/SourcePicker.tsx'
import { usePilot } from '../lib/context.ts'
import { proxyPrefix, publicPrefix } from '../lib/ghproxy.ts'
import { managers } from '../lib/managers/index.ts'
import type { Settings } from '../lib/types.ts'

function Setting({
  label,
  detail,
  children,
}: {
  label: string
  detail?: ReactNode
  children: ReactNode
}) {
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

function GitHubAcceleration() {
  const { prefs, t, configure, toast, client } = usePilot()
  const [address, edit] = useState(prefs.ghproxyUrl ?? publicPrefix)
  const [busy, pending] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  const prefix = proxyPrefix(address)
  const changed = prefix !== prefs.ghproxyUrl
  const [checking, setChecking] = useState(false)
  const [probe, setProbe] = useState<{ prefix: string; elapsed?: number | null; error?: string } | null>(
    null,
  )
  const test = async () => {
    if (!prefix || checking) return
    setChecking(true)
    setProbe(null)
    try {
      setProbe({ prefix, elapsed: await client.testGhproxy(prefix) })
    } catch (e) {
      setProbe({ prefix, error: String(e) })
    } finally {
      setChecking(false)
    }
  }
  const save = async (enabled: boolean, disable = false) => {
    if (!disable && !prefix) {
      input.current?.focus()
      return
    }
    pending(true)
    const next = disable ? prefs.ghproxyUrl : prefix
    const ok = await configure({ ghproxyEnabled: enabled, ghproxyUrl: next })
    pending(false)
    if (ok) {
      edit(next ?? publicPrefix)
      toast(
        enabled
          ? t('GHProxy 已启用', 'GHProxy enabled')
          : disable
            ? t('已恢复直连', 'Direct downloads restored')
            : t('已保存加速地址', 'Mirror address saved'),
      )
    }
  }
  return (
    <>
      <h2 className="section-heading" id="github-acceleration">
        <Globe size={18} />
        {t('GitHub 下载加速', 'GitHub download acceleration')}
      </h2>
      <div className="surface settings-group proxy-options">
        <Setting
          label="GHProxy"
          detail={t(
            '仅转发带 SHA-256 或 SHA-512 校验的公开 GitHub 下载。代理可以看到文件地址，失败后回到原下载方式。',
            'Only public GitHub assets with SHA-256 or SHA-512 checksums. The mirror sees file URLs. Failed transfers fall back to the original downloader.',
          )}
        >
          <Switch
            label={t('启用 GHProxy', 'Enable GHProxy')}
            value={prefs.ghproxyEnabled}
            onChange={(v) => void save(v, !v)}
            disabled={busy}
          />
        </Setting>
        <div className="proxy-edit">
          <div className="button-row">
            <label htmlFor="proxy-url">{t('加速地址前缀', 'Mirror prefix')}</label>
            <input
              id="proxy-url"
              ref={input}
              spellCheck={false}
              value={address}
              aria-invalid={!prefix}
              placeholder="https://proxy.example.org/gh/"
              onChange={(e) => {
                setProbe(null)
                edit(e.target.value)
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && prefix && !busy) void save(prefs.ghproxyEnabled)
              }}
            />
            <Button
              disabled={!prefix || busy}
              busy={checking}
              icon={Activity}
              title={t(
                '通过该地址读取并校验 Scoop Pilot 公开的 174 字节校验文件，不改变设置。',
                'Check a public 174-byte Scoop Pilot checksum file through this URL without changing settings.',
              )}
              onClick={() => void test()}
            >
              {t('测试连接', 'Test URL')}
            </Button>
            <Button
              disabled={!prefix || !changed}
              busy={busy}
              icon={Check}
              onClick={() => void save(prefs.ghproxyEnabled)}
            >
              {t('保存地址', 'Save URL')}
            </Button>
          </div>
          {prefix ? (
            <>
              <small className="proxy-example">
                {prefix === publicPrefix
                  ? t('第三方服务示例', 'Third-party example')
                  : t('请求示例', 'Request example')}{' '}
                <code>
                  {prefix}
                  https://github.com/sakiko999/scoop-pilot/releases/download/v0.1.0/SHA256SUMS.txt
                </code>
              </small>
              {prefs.ghproxyEnabled && changed && (
                <small>
                  {t('当前仍在使用', 'Currently using')} {prefs.ghproxyUrl}
                </small>
              )}
            </>
          ) : (
            <small className="proxy-error" role="alert">
              {t(
                '请输入不含账号、查询参数或片段的 HTTPS 地址。仅本机回环地址可用 HTTP。',
                'Use an HTTPS URL without credentials, a query or a fragment. HTTP is only allowed for loopback.',
              )}
            </small>
          )}
          {probe && probe.prefix === prefix && (
            <small role="status" className={probe.error ? 'proxy-error' : 'proxy-check'}>
              {probe.error
                ? `${t('测试失败', 'Test failed')} · ${probe.error}`
                : probe.elapsed == null
                  ? t(
                      '预览模式不会联网。请在 Windows 版中测试加速地址。',
                      'Preview is offline. Test this URL in the Windows app.',
                    )
                  : `${t('测试文件 SHA-256 校验通过', 'Test file SHA-256 verified')} · ${probe.elapsed} ms`}
            </small>
          )}
          <small>
            {t(
              '支持 Scoop、MDM 和 WinGet，保留原始哈希。可填写自建服务，不会改动 Git 或系统代理。',
              'Works with Scoop, MDM and WinGet. You can use your own mirror. Hashes, Git and system proxy settings stay unchanged.',
            )}
          </small>
        </div>
      </div>
    </>
  )
}
export function Preferences({ section }: { section?: 'github-acceleration' | 'package-managers' }) {
  useLayoutEffect(() => {
    if (section) document.getElementById(section)?.scrollIntoView({ block: 'center' })
  }, [section])
  const {
    prefs,
    t,
    configure,
    catalog,
    client,
    submit,
    importList,
    exportList,
    help,
    open,
    library,
    copy,
    refresh,
    refreshing,
  } = usePilot()
  const env = catalog.environment
  const mdmProvider = library.provider('installMdm')
  const downloaders = library.connections
    .filter((c) => c.manager.features?.includes('prefetch'))
    .map((c) => c.manager.name)
    .join(' / ')
  const [savingManager, setSavingManager] = useState(false)
  const toggles: [
    keyof Pick<
      Settings,
      'compact' | 'inspector' | 'opaque' | 'reduceMotion' | 'minimizeToTray' | 'pinned'
    >,
    string,
    string?,
  ][] = [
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
      <Toolbar>
        <Tool label={t('快捷键', 'Shortcuts')} icon={Keyboard} onClick={help} />
      </Toolbar>
      <section className="workspace scroller preferences">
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
          <h2 className="section-heading" id="package-managers">
            <Monitor size={18} />
            {t('包管理器', 'Package managers')}
          </h2>
          <div className="surface settings-group manager-settings">
            {library.connections.map(
              ({ manager, path, ready, enabled, busy, inventory, error, pending }) => (
                <Setting
                  key={manager.id}
                  label={[
                    manager.name,
                    !enabled
                      ? t('已关闭', 'Off')
                      : !path
                        ? t('未检测到', 'Not detected')
                        : !ready
                          ? t('需要配置', 'Setup required')
                          : pending
                            ? t('正在扫描', 'Scanning')
                            : error
                              ? t('读取失败', 'Read failed')
                              : inventory?.version || t('已连接', 'Connected'),
                  ].join(' · ')}
                  detail={
                    <>
                      {[manager.describe(t), error || path].filter(Boolean).join(' · ')}
                      {inventory?.instance && !error && (
                        <InstallationPaths instance={inventory.instance} />
                      )}
                    </>
                  }
                >
                  <div className="button-row">
                    {!path && (
                      <Button
                        icon={ExternalLink}
                        onClick={() => open({ kind: 'managerGuide', manager: manager.id })}
                      >
                        {t('安装说明', 'Setup guide')}
                      </Button>
                    )}
                    <Switch
                      label={t(`启用 ${manager.name}`, `Enable ${manager.name}`)}
                      value={enabled}
                      disabled={busy || savingManager || refreshing}
                      onChange={async (next) => {
                        setSavingManager(true)
                        const disabledManagers = next
                          ? prefs.disabledManagers.filter((id) => id !== manager.id)
                          : [...prefs.disabledManagers, manager.id]
                        await configure({ disabledManagers })
                        setSavingManager(false)
                      }}
                    />
                  </div>
                </Setting>
              ),
            )}
            {library.connected.map(
              (connection) =>
                connection.manager.defaultSource && (
                  <SourcePicker
                    key={JSON.stringify([connection.manager.id, connection.path, library.refreshId])}
                    connection={connection}
                    fallback={connection.manager.defaultSource}
                  />
                ),
            )}
            <Setting
              label={t('重新检测', 'Detect managers')}
              detail={t(
                '按 F5 刷新已启用的管理器。部分管理器可能需要联网。',
                'Press F5 to refresh enabled managers. Some may access the network.',
              )}
            >
              <div className="button-row">
                <Tool
                  icon={Copy}
                  label={t('复制环境信息', 'Copy environment info')}
                  onClick={() =>
                    copy(
                      library.connections
                        .map(({ manager, path, enabled, ready, error, inventory, pending }) => {
                          const state = !enabled
                            ? t('已关闭', 'Off')
                            : !path
                              ? t('未检测到', 'Not detected')
                              : !ready
                                ? t('需要配置', 'Setup required')
                                : pending
                                  ? t('正在扫描', 'Scanning')
                                  : error ||
                                    [
                                      inventory?.version,
                                      `${inventory?.packages.filter((p) => p.installed).length ?? 0} ${t('个已安装', 'installed')}`,
                                    ]
                                      .filter(Boolean)
                                      .join(' · ')
                          return `${manager.name} · ${state}\n${path || manager.describe(t)}`
                        })
                        .join('\n'),
                    )
                  }
                />
                <Button onClick={refresh} busy={refreshing || library.loading}>
                  {t('立即刷新', 'Refresh now')}
                </Button>
              </div>
            </Setting>
          </div>
          <h2 className="section-heading">
            <Settings2 size={18} />
            {t('软件包管理', 'Package management')}
          </h2>
          <div className="surface settings-group">
            <Setting
              label={t('自动刷新软件包列表', 'Refresh packages')}
              detail={t(
                '定时查询已启用的管理器，可能联网。不会自动安装更新。',
                'Check enabled managers on a schedule. May use the network. Updates are never installed automatically.',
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
              label={t('从 Scoop 清单补装软件', 'Restore Scoop apps')}
              detail={t(
                '预览清单，选择从本地软件源补装的软件。',
                'Review a list and install missing packages from local buckets.',
              )}
            >
              <Button
                icon={FileUp}
                onClick={importList}
                disabled={!library.provider('scoopfile')?.ready}
              >
                {t('导入 Scoopfile', 'Import Scoopfile')}
              </Button>
            </Setting>
            <Setting
              label={t('导出 Scoop 清单', 'Export Scoop apps')}
              detail={t(
                '导出软件源、版本、架构和锁定状态，不包含本机配置。',
                'Export buckets, versions, architecture and holds. Local settings are omitted.',
              )}
            >
              <Button
                icon={FileDown}
                onClick={exportList}
                disabled={!library.provider('scoopfile') || !catalog.packages.some((p) => p.installed)}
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
                `适用于 ${downloaders}。自动模式优先使用 MDM，预下载失败时由包管理器接管。`,
                `Applies to ${downloaders}. Auto prefers MDM and falls back to the package manager if prefetching fails.`,
              )}
            >
              <Select
                label={t('下载方式', 'Downloader')}
                value={prefs.backend}
                onChange={(s) => void configure({ backend: s as Settings['backend'] })}
                options={[
                  ['auto', t('自动', 'Auto')],
                  ['native', t('包管理器原生', 'Manager default')],
                  ['mdm', t('仅 MDM', 'MDM only')],
                ]}
              />
            </Setting>
            {prefs.backend !== 'native' && (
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
              {!env.mdm && mdmProvider?.ready ? (
                <Button
                  icon={Download}
                  onClick={() =>
                    submit([
                      {
                        manager: mdmProvider.manager.id,
                        source: mdmProvider.selection,
                        kind: 'installMdm',
                      },
                    ])
                  }
                >
                  {t(`通过 ${mdmProvider.manager.name} 安装`, `Install via ${mdmProvider.manager.name}`)}
                </Button>
              ) : (
                <Button icon={ExternalLink} onClick={() => open({ kind: 'mdm' })}>
                  {t('项目主页', 'Homepage')}
                </Button>
              )}
            </Setting>
          </div>
          <GitHubAcceleration />
          <Paths />
        </div>
      </section>
    </>
  )
}
export function About() {
  const { t, client, open, help } = usePilot()
  return (
    <>
      <Toolbar />
      <section className="workspace scroller about">
        <div className="about-content">
          <img alt="" src={logo} width={74} />
          <h1>Scoop Pilot</h1>
          <p>
            {t(
              '统一管理 Windows 应用和全局命令行工具',
              'Manage Windows apps and global command-line tools together',
            )}
          </p>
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
            {managers.map((manager) => (
              <Setting key={manager.id} label={manager.name} detail={manager.describe(t)}>
                <Tool
                  icon={ExternalLink}
                  label={manager.name}
                  kind="quiet"
                  onClick={() => open({ kind: 'managerGuide', manager: manager.id })}
                />
              </Setting>
            ))}
            {(
              [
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
              '全局工具仅在手动检查时查询更新。在线搜索、查看仓库信息和下载会访问对应的软件源。',
              'Global tools check for updates on request. Online searches, registry details and downloads contact the configured sources.',
            )}
          </small>
        </div>
      </section>
    </>
  )
}
