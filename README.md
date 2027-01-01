# Scoop Pilot

用一张表管理 Windows 应用和全局命令行工具。Scoop Pilot 使用 Rust 和 [GPUI](https://github.com/zed-industries/gpui) 绘制原生桌面界面，支持 Scoop、WinGet、npm、pnpm、Bun 和 Cargo，也能列出本机 Windows 应用、卸载软件和复核残留。可以跨管理器搜索、批量更新、查看下载进度和任务日志。提供简体中文和英语界面。

> 本分支提供 GPUI 重写版。在 [Actions](https://github.com/sakiko999/scoop-pilot/actions/workflows/ci.yml?query=branch%3Arewrite%2Fpackage-managers) 中选择成功的运行，下载 `scoop-pilot-x64` 产物即可试用。下方 Releases 链接指向已发布版本，功能和运行要求以对应版本说明为准。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="Scoop Pilot 在同一列表中显示已安装的软件、版本、来源和更新状态">
</picture>

[浅色界面](docs/images/light.png) · [深色界面](docs/images/dark.png) · [聚合搜索](docs/images/discovery.png) · [全局目录切换](docs/images/targets.png) · [可更新筛选](docs/images/tools-updates.png) · [下载面板](docs/images/downloads.png) · [批量确认](docs/images/mixed.png) · [GHProxy 设置](docs/images/ghproxy.png) · [MDM 状态](docs/images/mdm.png) · [隔离区](docs/images/quarantine.png) · [界面参考 Argus](https://github.com/Ray-lea/Argus)

## 开始使用

下载 [Windows x64 便携版](https://github.com/sakiko999/scoop-pilot/releases/latest/download/scoop-pilot-x64.zip)，解压到普通用户可写的目录，运行 `scoop-pilot.exe`。程序未做代码签名，可用 [SHA256SUMS.txt](https://github.com/sakiko999/scoop-pilot/releases/latest/download/SHA256SUMS.txt) 核对下载文件。[查看更新说明](https://github.com/sakiko999/scoop-pilot/releases/latest)

已安装 Scoop 的用户也可以在 PowerShell 中直接安装，Scoop 会自动校验下载包。

```powershell
scoop install https://github.com/sakiko999/scoop-pilot/releases/latest/download/scoop-pilot.json
```

- GPUI 版面向 Windows 10/11 x64，使用 Direct3D 11 渲染，图标随程序内置，无需安装 WebView2。只需安装准备使用的管理器。Scoop 功能需要 [Scoop](https://github.com/ScoopInstaller/Install) 和 PowerShell，优先使用 `pwsh.exe`，也支持 Windows PowerShell 5.1。WinGet 功能需要 [应用安装程序](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/#install-winget)。
- 启动后在后台读取软件清单，窗口会记住上次退出时的尺寸和最大化状态。沿用 `%APPDATA%\scoop-pilot` 中的语言、主题、下载参数和窗口尺寸。收藏、分组和扩展列保存在 `workspace.json`。旧版网页存储中的收藏不会自动导入。
- 按 `Ctrl+F` 搜索，`Ctrl+1`、`Ctrl+2`、`Ctrl+3` 切换已安装、全部软件包和可更新范围，`Ctrl+J` 打开下载面板。`F5` 刷新，`F1` 查看快捷键。使用 `--opaque-window` 禁用窗口材质，`--demo` 打开交互预览。通过 `--diagnostics` 启动时会向标准错误输出启动进度，适合排查窗口加载问题。

### Windows 缩放和文字大小

- 在「设置 → 系统 → 显示」里调节缩放。把窗口拖到缩放比例不同的显示器时，GPUI 按目标屏幕的 DPI 重新绘制。窗口大小以逻辑像素保存。
- 在 Windows 11 的「设置 → 辅助功能 → 文本大小」中调整[文字大小](https://learn.microsoft.com/zh-cn/windows/apps/design/input/text-scaling)并点「应用」。Scoop Pilot 会跟随 100% 到 225% 的设置，已打开的窗口和弹窗也会更新。搜索词和勾选项会保留。
- 空间有限时，软件包的版本和状态移到第二行。点「排序」可更改排序，勾选软件包后可用「…」展开更多批量操作。任务与下载页可以在列表和详情之间切换。

## 统一管理软件

打开「软件包」就能看到已安装的软件。用列表左上角的范围菜单切换「已安装」「全部软件包」「可更新」，或直接点「可更新」。切换时会保留关键词、管理器筛选和排序，并清除多选。

- **搜索**　在已安装或全部软件包范围输入关键词时，只筛选已载入的数据。按 Enter 或点搜索框中的箭头，才会将关键词发给所选范围内支持在线搜索的管理器。结果会合并到同一张表中。WinGet 每次最多返回 200 条，npm、pnpm 和 Cargo 最多各返回 30 条，Bun 按完整包名查询。
- **查看详情**　单击一行查看来源、版本和安装位置，按 Esc 关闭详情。用「全部管理器」筛选，或按状态、管理器、软件源分组。「更多选项」可切换紧凑行高或显示大小和日期列。Windows 应用显示系统登记的估算大小（带 ≈）和安装日期，Scoop 软件包显示缓存大小和更新日期。点击列标题排序。窄窗口会自动收起部分列。
- **批量操作**　勾选复选框，或按住 Ctrl 点击多项，按住 Shift 连续选择。Ctrl+A 只选中当前筛选下已展开的行。「全部更新」和「更新筛选结果」按筛选范围操作，也会包括折叠组。确认前可以核对目标、版本和协议，展开「查看执行命令」逐条检查。锁定、安装不完整、架构不兼容、权限不足或版本不明确的项目不会加入批量更新。部分管理器仍在加载时，「更新就绪项」只包含已确认可以更新的软件。
- **任务**　默认显示等待和执行中的任务。切换至「全部」或「失败」可按管理器或 ID 查找日志、重试单项。任务逐一执行，中止任务可能留下部分文件，已完成的操作不会自动回滚。
- **下载**　按 `Ctrl+J` 或在任务中点击「查看下载详情」，可查看单个文件的进度、速度和校验状态。点击「查看任务日志」能返回对应任务。
- **软件源** 按包管理器分组展示本地仓库和在线源，可以独立折叠。可以一起同步，也可以只同步选中来源所属的管理器。Scoop 执行 `scoop update`，WinGet 对所选索引执行 `winget source update --name <源名称>`。只有 Scoop 支持添加和移除仓库。
- **设置 → 包管理器** 查看检测结果、路径和版本，按需启用或停用管理器。停用会停止对该管理器的查询和操作，保留已安装的软件。启动、手动刷新及可选的定时刷新可能联网。各管理器独立加载，失败时其余结果仍可使用。按 F5 还会刷新未改动的已提交搜索。

| 搜索内容 | 范围 |
| --- | --- |
| `git` | 在所有已启用管理器的当前列表中查找 Git |
| `ecosystem:npm typescript` | 汇总 npm、pnpm 和 Bun 中的 TypeScript |
| `manager:pnpm @biomejs/biome` | 只查询 pnpm 的指定包 |
| `manager:cargo ripgrep` | 只查询 Cargo 的 crate |
| `manager:windows` | 查看从本机 Windows 注册信息读取的应用 |
| `manager:winget is:update` | 仅显示 WinGet 可更新项 |
| `manager:scoop bucket:main arch:x64` | 限定管理器、软件源和架构 |
| `is:held` 或 `is:starred` | 已锁定或已收藏的软件 |
| `source:winget GitHub` | 按 Enter 只向该在线源发送 `GitHub` |

## 卸载与残留清理

在「软件包 → 已安装」中选择一个或多个应用，按 Delete 或点「卸载」。本机 Windows 来源补充了传统桌面程序和当前用户的部分 Microsoft Store 应用。可以在详情中查看发布者、安装位置和来源。右键桌面程序可复制卸载注册表路径。程序会重新核对卸载记录，只直接调用能识别的卸载器、Windows Installer 或系统应用包接口。其他程序可从详情打开 Windows 设置卸载。

1. 确认时可取消「卸载成功后扫描残留」。默认扫描只读，找到结果后可从通知进入「清理」。在「任务 → 全部」中选择卸载任务，可以重新扫描。
2. 按 `Ctrl+6` 打开「清理 → 卸载残留」。对于已在别处卸载的软件，在顶部输入完整软件名，按 Enter 检查同名残留。选择「检查失效卸载项」可查找卸载器已丢失的记录。检查结果可能包含仍需保留的用户数据。
3. 按文件或注册表筛选，点行尾的信息图标查看完整路径、匹配依据和大小。勾选要处理的项目，点击「移入隔离区」并逐项复核。初始不选中任何项目。更换筛选条件会取消勾选。点「保留所选」只移除列表中的结果，原始数据保留。
4. 在「清理 → 隔离区」可以恢复到原位置。目标已存在时保留备份，避免覆盖新文件。只有在隔离区再次确认「永久删除」才会销毁备份。恢复数据不会重新安装已卸载的软件。

扫描涵盖应用数据、可核对的安装目录、配置文件、快捷方式、Scoop 持久化数据和缓存，以及相应的注册表配置、启动值和程序路径。系统组件、驱动和服务不在清理范围。目录联接、符号链接、扫描后改变的文件或注册表项会跳过。普通权限无法处理的机器级项目会单独标注。仍有同名安装时，程序会阻止隔离。

隔离区保存在 `%LOCALAPPDATA%\Scoop Pilot Recovery`，机器级备份保存在 `%ProgramFiles%\Scoop Pilot Recovery`。Scoop 的备份放在对应 `persist` 或 `cache` 下的 `.scoop-pilot-recovery` 子目录。恢复前保留原路径配置和备份目录，避免用外部工具清空这些目录。隔离不会立即释放占用的空间。

## 全局命令行工具

在「设置 → 包管理器」查看每个 CLI 的版本、可执行文件、全局根目录和命令目录。应用会读取各工具生效的配置，不要求它们使用同一路径。每个管理器当前对应一套生效的全局环境。切换 Node.js、prefix 或 Cargo 安装根目录后按 F5。系统 PATH 变化后请重新启动应用。为避免把命令装入临时工作目录，请给 npm 的 `prefix` 和 `CARGO_INSTALL_ROOT` 使用绝对路径。Cargo 的配置项 `install.root` 也可使用 `./tools` 这样的相对路径。

- 在「软件包」输入 `typescript` 并按 Enter，默认平铺视图只显示一组 npm 生态结果。点击后可在详情栏选择 npm、pnpm 或 Bun，查看对应版本和实际路径。安装、更新和卸载前请核对确认框中的管理器、目标和命令。
- 「已安装」和「可更新」按具体安装分别列出。三个工具同时安装同名包时，可以只移除其中一份。检测到共用全局目录或命令目录时，确认框会给出提示。同一生态的两个管理器若共用全局目录，不能在一批任务中重复修改同名包。多个工具提供同名命令时，请注意 PATH 顺序。
- 在「软件包 → 可更新」点击「检查更新」才会按全局工具的包名查询对应仓库。能识别的本地链接、文件来源和 Git 构建会跳过。检查新版本时只提供较新的稳定版本。用户主动搜索和查看仓库详情也会访问网络。
- Cargo 管理 `cargo install` 安装的可执行 crate。搜索结果也可能包含只有库的 crate，Cargo 无法将它们安装为命令。所有全局工具都在独立工作目录中执行，不编辑当前项目的依赖清单。请只安装可信软件，包脚本或构建脚本可能执行代码。

详见[包身份、目录解析与扩展方式](docs/package-managers.md)。

## WinGet 注意事项

默认使用系统中的 `winget` 社区源。在「设置 → 包管理器 → WinGet 索引源」可查看当前名称和地址，从 [WinGet 已配置的源](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/source) 中选择另一个 HTTPS 预索引源。只显示名称可安全作为命令参数、地址不含凭据或查询参数的索引。Microsoft Store、字体源和 REST 源不在此列表中。

- 「测试索引」只请求 `source2.msix` 或 `source.msix` 的响应头，显示可访问的端点耗时。选择候选地址和测试都不会保存设置。请自行核对源的可信度。
- 点击「使用此源」后，清单、搜索、详情、锁定、安装、升级和同步都使用该源。「恢复默认源」重新使用系统的 `winget` 别名。Pilot 不会增删或重置系统软件源。若系统本来就将该别名指向镜像，恢复默认会保留这个映射。
- 索引访问和安装包下载是两个环节，GHProxy 只处理符合条件的 GitHub 文件地址。索引超时时请先测试所选源。

其他方式安装但能与所选源匹配的软件也可能出现在列表中。依赖 WinGet 提供的可升级状态，在线搜索显示新版本本身不会触发升级。无法确定 ID 的记录会跳过，多条记录对应同一 ID 时，默认显示最高版本和总数。展开后可查看每条记录及能识别的架构，存在歧义时禁用写入。旧版 WinGet 截断 ID 时会尝试读取临时[导出文件](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/export)，用完即删除。

点击「查看详情与许可」核对发布者、版本和许可。确认安装或更新时会同意相应软件包和来源的协议，部分程序需要管理员授权。通过右键菜单添加 [WinGet 阻止型锁定](https://learn.microsoft.com/zh-cn/windows/package-manager/winget/pinning) 或移除已有规则。软件自身的更新器仍可能更新。若未检测到 WinGet，请先确认 `winget --version` 可运行，检查应用执行别名，然后按 F5。

## Scoop

- 首次启动会检测 `SCOOP`、`SCOOP_GLOBAL`、`SCOOP_CACHE`、Scoop 配置和默认安装目录。自定义根目录可以在设置中指定。通常用普通用户运行，只有修改全局安装时需要管理员权限。
- 先在「软件源」中同步，再到「软件包 → 可更新」核对版本。Scoop 刷新读取本地文件，清单、缓存和旧版本切换只作用于对应的 Scoop 安装。
- 点击软件包查看清单、依赖、版本、安装说明和可用操作。
- 清理旧版本会移除可回退的版本。直接清理安装包缓存会删除所选文件，不经过卸载残留隔离区。在「清理 → 安装包缓存」勾选文件或全选当前筛选结果后，可在确认窗口逐项核对文件和大小。筛选或刷新后，仅保留目录与文件信息未变且仍在列表中的选择。
- 用「设置」中的「导出 Scoopfile」备份软件与可识别的软件源。换机后使用「导入 Scoopfile」补装，核对清单中的旧版本与软件源当前提供的版本，再选择安装项。只使用本地已有的软件源，自动跳过已安装、全局、锁定、架构或来源不符的项目。每个文件最多 2 MB、2,000 个软件包。
- 软件源中的清单可能包含有执行权限的脚本。请只添加可信的软件源，安装前可先查看原始清单。导入导出均不处理本机代理等配置。

## GitHub 下载加速

GHProxy 默认关闭。打开「设置 → GitHub 下载加速」，核对预填的[第三方服务](https://gh-proxy.com/docs/quick-start) `https://gh-proxy.org/` 或输入信任的自建地址。请只填写前缀，例如 `https://mirror.example.org/gh/`。仅本机回环地址允许 HTTP。代理服务可以看到你的 IP 和请求的文件地址。

- 「测试连接」通过当前输入的前缀下载本项目的 [174 字节校验文件](https://github.com/sakiko999/scoop-pilot/releases/download/v0.1.0/SHA256SUMS.txt)，校验 SHA-256 并显示耗时。测试不会保存或启用地址。连通性和大文件速度可能随网络环境改变。
- 开启时会保存当前地址。之后更换前缀请点击「保存地址」。关闭开关后会保留地址。加速用于后续任务，不修改系统代理、Git 远程地址、软件源或原始清单。
- 支持公开的 GitHub Release、归档和原始文件，包括 `raw.githubusercontent.com` 与 `codeload.github.com`。只处理带 SHA-256 或 SHA-512 的静态下载，不转发含账号、签名查询参数或令牌的地址。Git 克隆、软件源同步、依赖项和安装脚本自行发起的下载仍由原工具处理。
- 命中代理地址时，预下载使用所选的 MDM，未启用 MDM 时使用系统 curl。Scoop 验证通过后按原始 URL 写入缓存。WinGet 通过 `winget show` 查找安装器 URL 和 SHA-256，预下载至本次任务的临时目录。WinGet 会自行选择安装器并[再次校验](https://github.com/microsoft/winget-cli/blob/master/src/AppInstallerCLICore/Workflows/DownloadFlow.cpp)，必要时重新下载。
- 地址不适用、传输失败或哈希不匹配时，程序会跳过或丢弃代理文件并尝试原下载方式。可在「任务」查看 GHProxy 命中、校验和回退记录。用户主动取消会终止任务。

## 预下载与原生下载

Scoop 与 WinGet 共用下载设置。自动模式优先尝试 [Mister Download Manager](https://github.com/anefzaoui/misterdownloadmanager) 预下载，无法确定安装器、下载或校验失败时交回包管理器处理。「包管理器原生」关闭 MDM。「仅 MDM」在预下载失败时停止任务，安装 MDM 自身时用原生方式。可从任务日志查看下载器、代理命中、哈希校验和回退原因。

关闭 GHProxy 时仍可使用 MDM。WinGet 支持具有明确 SHA-256 的公开 HTTPS 安装器，包括厂商 CDN 地址。带凭据、查询参数或片段的 URL 不参与 WinGet 预下载。npm、pnpm、Bun 和 Cargo 继续通过自身的仓库和下载流程获取软件包。

状态栏右侧显示所选 MDM 连接方式和检测结果。点击可直接切换下载方式。窗口较矮时，入口移至标题栏。启用 MDM 时，窗口可见且空闲时约每 15 秒检查一次。也可以按 F5 重新检测。

MDM 需要单独安装，可选 CLI 或已运行且启用自动化接口的桌面端。连接数、代理、DNS 和适配器选项用于 CLI。

若选择 IPC，请启动 MDM 桌面版。MDM 的 `--headless` 服务器模式会忽略指定的临时保存目录，适合无窗口运行的方式是使用默认的 CLI。启动桌面版之后执行 `misterdownloadmanager-cli api on`，关闭接口用 `misterdownloadmanager-cli api off`。这会允许本机持有会话令牌的客户端查看和管理下载。Scoop Pilot 不会替你开启该接口，只向本机回环地址发送请求。支持 Scoop 安装的便携版、程序旁的 `data`、默认用户配置目录和自定义的绝对路径 `MDM_DATA_DIR`。如果指定了自定义目录，只连接该实例。可在启动 MDM 后按 F5 重新检测。

引擎按当前架构读取 URL 和哈希，验证临时文件后写入 Scoop 缓存。安装脚本、依赖、解压、链接和持久化目录仍由 Scoop 管理。

### 查看下载详情

![单个文件的下载进度、速度和连接数，图中为预览数据](docs/images/downloads.png)

- 下载面板只记录由 Scoop Pilot 通过 MDM 或 curl 发起的文件传输。命中已校验缓存的文件无需重下。包管理器自行下载时，可在「任务」查看管理器输出。
- 每个文件、每次重试各有一条记录。可以按包名、文件名、管理器或下载器搜索。速度图显示本次传输最近 60 秒的速度，悬停或用方向键可查单个采样点。未上报的速度和连接数显示为 `—`，总大小未知时不推算百分比或剩余时间。
- 平均速度按已下载字节与传输用时计算，峰值取本次传输的最高读数。校验和安装用时不计入传输用时。「已校验」表示文件通过校验，安装结果以任务日志为准。
- 记录只保留在本次会话内，每个任务最多保留最近 20 次传输。清空已结束的任务记录会同时清除对应的下载记录。

## 开发与验证

使用稳定版 Rust 和 Cargo，Windows 需安装 Visual Studio 的 C++ 桌面开发工具和 Windows SDK。项目根目录的默认程序是 `scoop-pilot`。桌面构建无需 Node.js 或前端开发服务器。

```sh
cargo run --locked -- --demo
cargo build --locked --release --target x86_64-pc-windows-msvc
```

Windows 上直接运行 `target\x86_64-pc-windows-msvc\release\scoop-pilot.exe` 即可连接本机管理器。传入 `--demo` 使用隔离的示例清单。macOS 和 Linux 自动使用预览模式，安装、更新、卸载和传输均为模拟。预览模式下仍可通过系统文件对话框显式导入或导出 Scoopfile。

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --features ui-test -- -D warnings
cargo test --locked --workspace
cargo run --locked --features ui-test -- --demo --opaque-window --diagnostics --snapshots artifacts/ui
```

- [桌面程序](crates/scoop-desktop/src/main.rs)用 GPUI 和 [GPUI Component](https://github.com/longbridge/gpui-kit) 实现原生窗口、虚拟列表、输入和弹窗。Windows 托盘、单实例唤醒、窗口置顶和材质由 [host](crates/scoop-desktop/src/host/windows.rs) 处理。
- [引擎](crates/scoop-engine/src/lib.rs)负责检测安装环境、读取清单、验证请求、串行执行任务和记录传输。界面直接调用 Rust 接口，后台读取按管理器独立调度。[扩展包管理器](docs/package-managers.md)介绍了请求如何绑定到管理器、软件源和安装位置。
- `ui-test` 仅供自动验收使用。原生窗口测试派发键盘和鼠标事件，读取平台渲染结果并保存 PNG。正式可执行文件不带此功能。文中的界面截图使用预览数据。
- 单独验证卸载和恢复界面可运行 `cargo run --locked --features ui-test -- --demo --opaque-window --diagnostics --test-cleanup --snapshots artifacts/cleanup`。演示模式在内存中模拟扫描和隔离，不会变更本机应用或注册表。
- 单独验证缩放可运行 `cargo run --locked --features ui-test -- --demo --opaque-window --diagnostics --test-scaling --snapshots artifacts/scaling`。测试在预览窗口内切换文字倍率、缩小窗口，用键盘和鼠标检查搜索、多选、弹窗和滚动。在 Windows 上还会验证 PerMonitorV2，向测试窗口发送 `WM_DPICHANGED`，核对渲染尺寸及物理坐标点击结果，并从 `UISettings` 重新读取系统文字倍率。测试不会修改系统设置。
- 集成测试脚本使用 Node.js 24，直接运行即可。已安装 npm、pnpm、Bun、Cargo 和 tar 时，可执行 `node scripts/global-smoke.mjs`。测试在临时目录中使用本地仓库，验证查询、安装、更新、卸载和路径隔离。
- Windows CI 在一次性的 GitHub 托管 Windows x64 运行器上创建独立的 Scoop 目录，通过 GPUI 窗口安装与卸载本地测试包，同时核对实际文件、列表状态和任务日志，并从窗口隔离再恢复专用测试目录，比较恢复文件的每个字节。另一个测试在运行器上临时登记专用桌面程序，验证安装信息、卸载器调用和残留检测。引擎测试另行覆盖 WinGet、MDM、GHProxy、包校验、缓存复用、预下载失败回退、版本切换和批量操作。验证通过后构建便携 ZIP 和 SHA-256 校验文件。
- 发布时可以推送与应用版本一致的 `vX.Y.Z` 标签，或在 `main` 提交对应的 `docs/releases/vX.Y.Z.md`，提交标题须为 `release: vX.Y.Z`。后一种方式会在全部测试通过后为该提交创建标签。工作流会为测试通过的 Windows x64 便携包计算 SHA-256，用 `node scripts/manifest.mjs` 生成 Scoop 清单，最后一起发布 `scoop-pilot-x64.zip`、`SHA256SUMS.txt` 和 `scoop-pilot.json`。

## 许可

[MIT](LICENSE) · [第三方声明](THIRD-PARTY-NOTICES.md)
