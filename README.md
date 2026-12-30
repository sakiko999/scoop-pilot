# Scoop Pilot

一个 Windows 软件包管理界面。已安装的软件、搜索结果和可用更新都汇总在同一套列表中，支持同时管理 [Scoop](https://scoop.sh/) 与 [WinGet](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/)。可以跨管理器选择软件、核对命令、批量执行并跟踪进度。支持简体中文和英语、x64 和 ARM64，可选 GHProxy 加速 GitHub 下载。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="Scoop Pilot 软件包列表、更新状态、缓存占用和本机配置">
</picture>

[浅色界面](docs/images/light.png) · [深色界面](docs/images/dark.png) · [聚合搜索](docs/images/discovery.png) · [批量确认](docs/images/mixed.png) · [GHProxy 设置](docs/images/ghproxy.png) · [界面参考 Argus](https://github.com/Ray-lea/Argus)

## 开始使用

从[最新正式版](https://github.com/sakiko999/scoop-pilot/releases/latest)下载适合设备的便携包，解压到普通用户可写的目录，运行 `scoop-pilot.exe`。程序未做代码签名，可用 [SHA256SUMS.txt](https://github.com/sakiko999/scoop-pilot/releases/latest/download/SHA256SUMS.txt) 核对下载文件。

| Windows 设备 | 下载 |
| --- | --- |
| Intel 或 AMD 的 64 位电脑 | [scoop-pilot-x64.zip](https://github.com/sakiko999/scoop-pilot/releases/latest/download/scoop-pilot-x64.zip) |
| 搭载 ARM64 处理器的电脑 | [scoop-pilot-arm64.zip](https://github.com/sakiko999/scoop-pilot/releases/latest/download/scoop-pilot-arm64.zip) |

已安装 Scoop 的用户也可以在 PowerShell 中直接安装，Scoop 会根据系统架构选择便携包并校验哈希。

```powershell
scoop install https://github.com/sakiko999/scoop-pilot/releases/latest/download/scoop-pilot.json
```

- Windows 10/11 需要 [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。两个软件包管理器可单独使用，也可以同时使用。Scoop 功能需要 [Scoop](https://github.com/ScoopInstaller/Install) 和 PowerShell，优先使用 `pwsh.exe`，也支持 Windows PowerShell 5.1。WinGet 功能需要 [应用安装程序](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/#install-winget)。
- 启动后在后台读取软件清单，窗口会记住上次退出时的尺寸和最大化状态。重写版兼容旧版的语言、主题、下载参数和窗口尺寸。
- 按 `Ctrl+F` 搜索，`Ctrl+1` 至 `Ctrl+8` 切换页面，`F5` 刷新，`F1` 查看快捷键。使用 `--opaque-window` 禁用窗口材质，`--demo` 打开交互预览。通过 `--diagnostics` 启动时会向标准错误输出启动进度，适合排查窗口加载问题。

## 统一管理软件

- **软件包** 显示已安装记录。选择「全部管理器」可切换筛选范围，也可以按状态、管理器或软件源分组。每行保留来源。同一个软件如果由两边分别管理，会显示为两条记录，各自保留版本、收藏和操作范围。
- **发现** 输入时只筛选已载入的数据。按 Enter 或点箭头才会把关键词发给所选范围内支持在线搜索的管理器。已安装的条目和在线结果按管理器及软件包 ID 合并。WinGet 社区源每次最多返回 200 条。
- **更新** 支持 Ctrl、Shift、复选框及全选。锁定、安装不完整、架构不兼容、权限不足或版本不明确的项目不会加入批量更新。批量确认框列出软件名称、ID、管理器、版本与协议提示。点击「查看执行命令」可以逐条核对。部分管理器仍在加载或查询失败时，「更新就绪项」仅包含已确认可以更新的软件。可在「任务」中按管理器或 ID 查找日志、取消或重试单项。任务逐一执行，中止任务可能留下部分文件，已完成的操作不会自动回滚。
- **软件源** 汇总本地仓库和在线源。可以一起同步，也可以只同步选中来源所属的管理器。Scoop 执行 `scoop update`，WinGet 执行 `winget source update --name winget`。只有 Scoop 支持添加和移除仓库。
- **设置 → 包管理器** 查看检测结果、路径和版本，按需启用或停用管理器。停用会停止对该管理器的查询和操作，保留已安装的软件。启动、手动刷新及可选的定时刷新可能联网。各管理器独立加载，失败时其余结果仍可使用。按 F5 还会刷新未改动的已提交搜索。

| 搜索内容 | 范围 |
| --- | --- |
| `git` | 在所有已启用管理器的当前列表中查找 Git |
| `manager:winget is:update` | 仅显示 WinGet 可更新项 |
| `manager:scoop bucket:main arch:x64` | 限定管理器、软件源和架构 |
| `is:held` 或 `is:starred` | 已锁定或已收藏的软件 |
| `source:winget GitHub` | 按 Enter 只向该在线源发送 `GitHub` |

## WinGet 注意事项

目前支持 `winget` 社区源，其他安装方式安装但能与该源匹配的软件也可能出现在列表中。Microsoft Store 和自定义源尚未接入。依赖 WinGet 提供的可升级状态，在线搜索显示新版本本身不会触发升级。无法确定 ID 的记录会跳过，多条记录对应同一 ID 时禁用写入。旧版 WinGet 截断 ID 时会尝试读取临时[导出文件](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/export)，用完即删除。

点击「查看详情与许可」核对发布者、版本和许可。确认安装或更新时会同意相应软件包和来源的协议，部分程序需要管理员授权。通过右键菜单添加 [WinGet 阻止型锁定](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/pinning) 或移除已有规则。软件自身的更新器仍可能更新。若未检测到 WinGet，请先确认 `winget --version` 可运行，检查应用执行别名，然后按 F5。

## Scoop

- 首次启动会检测 `SCOOP`、`SCOOP_GLOBAL`、`SCOOP_CACHE`、Scoop 配置和默认安装目录。自定义根目录可以在设置中指定。通常用普通用户运行，只有修改全局安装时需要管理员权限。
- 先在「软件源」中同步，再到「更新」核对版本。Scoop 刷新读取本地文件，清单、缓存和旧版本切换只作用于对应的 Scoop 安装。
- 点击软件包查看清单、依赖、版本、安装说明和可用操作。
- 清理旧版本会移除可回退的版本。删除缓存前可逐项核对文件和大小。
- 用「设置」中的「导出 Scoopfile」备份软件与可识别的软件源。换机后使用「导入 Scoopfile」补装，核对清单中的旧版本与软件源当前提供的版本，再选择安装项。只使用本地已有的软件源，自动跳过已安装、全局、锁定、架构或来源不符的项目。每个文件最多 2 MB、2,000 个软件包。
- 软件源中的清单可能包含有执行权限的脚本。请只添加可信的软件源，安装前可先查看原始清单。导入导出均不处理本机代理等配置。

## GitHub 下载加速

GHProxy 默认关闭。打开「设置 → GitHub 下载加速」，核对预填的[第三方服务](https://gh-proxy.com/docs/quick-start) `https://gh-proxy.org/` 或输入信任的自建地址。请只填写前缀，例如 `https://mirror.example.org/gh/`。仅本机回环地址允许 HTTP。代理服务可以看到你的 IP 和请求的文件地址。

- 「测试连接」通过当前输入的前缀下载本项目的 [174 字节校验文件](https://github.com/sakiko999/scoop-pilot/releases/download/v0.1.0/SHA256SUMS.txt)，校验 SHA-256 并显示耗时。测试不会保存或启用地址。连通性和大文件速度可能随网络环境改变。
- 开启时会保存当前地址。之后更换前缀请点击「保存地址」。关闭开关后会保留地址。加速用于后续任务，不修改系统代理、Git 远程地址、软件源或原始清单。
- 支持公开的 GitHub Release、归档和原始文件，包括 `raw.githubusercontent.com` 与 `codeload.github.com`。只处理带 SHA-256 或 SHA-512 的静态下载，不转发含账号、签名查询参数或令牌的地址。Git 克隆、软件源同步、依赖项和安装脚本自行发起的下载仍由原工具处理。
- Scoop 预下载使用所选的 MDM，或在使用 Scoop 原生下载及自动模式未检测到 MDM 时调用系统 curl。验证通过后按原始 URL 写入缓存。WinGet 通过 `winget show` 查找安装器 URL 和 SHA-256，用系统 curl 预下载至本次任务的临时目录。WinGet 会自行选择安装器并[再次校验](https://github.com/microsoft/winget-cli/blob/master/src/AppInstallerCLICore/Workflows/DownloadFlow.cpp)，必要时重新下载。
- 地址不适用、传输失败或哈希不匹配时，程序会跳过或丢弃代理文件并尝试原下载方式。可在「任务」查看 GHProxy 命中、校验和回退记录。用户主动取消会终止任务。

## Scoop 下载引擎

默认优先尝试 [Mister Download Manager](https://github.com/anefzaoui/misterdownloadmanager) 预下载，无法使用时交给 Scoop。可在设置中指定仅使用 Scoop 或仅使用 MDM 预下载。MDM 需要单独安装，可选 CLI 或已运行且启用自动化接口的桌面端。连接数、代理、DNS 和适配器选项用于 CLI。

若选择 IPC，请启动 MDM 桌面版。MDM 的 `--headless` 服务器模式会忽略指定的临时保存目录，适合无窗口运行的方式是使用默认的 CLI。启动桌面版之后执行 `misterdownloadmanager-cli api on`，关闭接口用 `misterdownloadmanager-cli api off`。这会允许本机持有会话令牌的客户端查看和管理下载。Scoop Pilot 不会替你开启该接口，只向本机回环地址发送请求。支持 Scoop 安装的便携版、程序旁的 `data`、默认用户配置目录和自定义的绝对路径 `MDM_DATA_DIR`。如果指定了自定义目录，只连接该实例。可在启动 MDM 后按 F5 重新检测。

引擎按当前架构读取 URL 和哈希，验证临时文件后写入 Scoop 缓存。安装脚本、依赖、解压、链接和持久化目录仍由 Scoop 管理。速度图展示 MDM 最近 60 秒报告的速度，其他曲线按本地文件修改时间统计近 30 天的分布。悬停可查看指标含义。

## 开发与验证

使用 Node.js 24 和稳定版 Rust。Windows 桌面构建还需要 Visual Studio 的 C++ 桌面开发工具与 Windows SDK，参见 [Tauri 环境准备](https://v2.tauri.app/start/prerequisites/)。

```sh
npm ci
npm run desktop
```

`npm run package` 在 `target/release/` 生成便携程序。在 macOS、Linux 或普通浏览器中仅可使用示例数据。运行 `npm run dev` 可在浏览器调试界面，或运行 `npm run build:preview` 后直接打开 `artifacts/Scoop-Pilot-preview.html`。预览中安装、更新和删除等操作均为模拟，截图也使用预览数据。

```sh
cargo fmt --all --check
cargo clippy --locked -p scoop-engine --all-targets -- -D warnings
cargo test --locked -p scoop-engine
npm run check
npm test
npm run build:preview
npx playwright install chromium --only-shell
npm run test:ui
```

- `crates/scoop-engine` 负责 Scoop 清单与已安装版本索引、WinGet 交互、命令校验、任务队列、GHProxy、MDM 与缓存。可用 `cargo run --locked --example inspect -- <Scoop根目录>` 只读检查目录。
- `src-tauri` 负责桌面窗口、托盘、系统对话框和限定用途的命令接口。
- `src` 包含 React 界面、虚拟列表、查询逻辑和隔离的预览数据。`src/lib/managers` 负责注册管理器、统一数据模型和操作，详见[扩展包管理器](docs/package-managers.md)。
- Windows CI 在临时目录放置固定版本的 Scoop 和按 [Extras 清单](https://github.com/ScoopInstaller/Extras/blob/c9849b1d2d9e2f4ef8ad956615e5df51e74b874f/bucket/misterdownloadmanager.json) 校验的便携版 MDM，用回环地址提供带哈希的测试包，通过 WebView2 驱动编译后的窗口，验证 CLI 预下载、缓存复用、安装、锁定、运行中 MDM 的 IPC 升级流程、清理和卸载。测试实例使用独立数据目录并关闭远程控制。桌面流程使用 PowerShell 7，独立的真实 Scoop 队列测试通过 Windows PowerShell 5.1 验证原生下载、失败重试和本地版本切换。浏览器回归测试独立运行。
- WinGet 集成测试限定在临时 GitHub 托管的 Windows x64 和 ARM64 运行器上。测试使用社区源便携包 `sharkdp.hexyl`，先检查是否已安装，再通过 WebView2 验证查询、许可、锁定、解锁、升级、卸载和重新安装。最后一次批量卸载只勾选 Scoop 测试包和 WinGet 测试包，核对两条命令和各自结果。回环服务只转发指定项目的 GitHub 安装包，验证哈希正确时的复用和错误时的回退。CI 不依赖公共 GHProxy 服务。
- 发布时可以推送与应用版本一致的 `vX.Y.Z` 标签，或在 `main` 提交对应的 `docs/releases/vX.Y.Z.md`，提交标题须为 `release: vX.Y.Z`。后一种方式会在全部测试通过后为该提交创建标签。工作流对同一轮测试产出的两个 ZIP 计算 SHA-256，运行 `node scripts/manifest.mjs` 从模板生成 `scoop-pilot.json`，随版本一起发布。

## 许可

[MIT](LICENSE) · [第三方声明](THIRD-PARTY-NOTICES.md)
