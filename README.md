# Scoop Pilot

用一个桌面窗口管理 Windows 上的 [Scoop](https://scoop.sh/) 软件包、软件源和缓存。打开时读取本机文件，安装与更新交给已有的 Scoop 执行。支持 x64、ARM64，界面可切换简体中文和英语。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="Scoop Pilot 软件包列表、更新状态、缓存占用和本机配置">
</picture>

[浅色界面](docs/images/light.png) · [深色界面](docs/images/dark.png) · [界面参考 Argus](https://github.com/Ray-lea/Argus)

## 开始使用

这是 0.2 重写分支。可从这个分支成功的 [CI 构建](https://github.com/sakiko999/scoop-pilot/actions/workflows/ci.yml) 下载 `scoop-pilot-x64` 或 `scoop-pilot-arm64` 构件，解压到普通用户可写的目录，启动 `scoop-pilot.exe`。GitHub 下载的构件可能还有一层 ZIP。构建产物未做代码签名。

- Windows 10/11 需要 [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)、PowerShell 和已有的 [Scoop 安装](https://github.com/ScoopInstaller/Install)。优先使用 `pwsh.exe`，也可使用系统自带的 Windows PowerShell。
- 启动后在后台读取软件清单，窗口会记住上次退出时的尺寸和最大化状态。重写版兼容旧版的语言、主题、下载参数和窗口尺寸。
- 首次启动会检测 `SCOOP`、`SCOOP_GLOBAL`、`SCOOP_CACHE`、Scoop 配置和默认安装目录。自定义根目录可以在设置中指定。通常用普通用户运行，只有修改全局安装时需要管理员权限。
- 先在「软件源」中同步，再到「更新」核对版本。刷新只重新读取本地文件，同步会执行 `scoop update`。批量更新跳过已锁定和权限不足的项目。
- 「发现」搜索本地软件源。输入 `bucket:main is:update`、`arch:arm64`、`is:starred` 等可组合筛选。点击软件包查看清单、依赖、版本、安装说明和可用操作。使用 Ctrl 或 Shift 选择多个软件包。
- 任务按顺序执行，可查看输出、取消单项或重试。中断安装可能留下部分文件，请在任务结束后检查安装状态。清理旧版本会移除可回退的版本。删除缓存前可逐项核对文件和大小。
- 用「设置」中的「导出 Scoopfile」备份软件与可识别的软件源。换机后使用「导入 Scoopfile」补装，核对清单中的旧版本与软件源当前提供的版本，再选择安装项。只使用本地已有的软件源，自动跳过已安装、全局、锁定、架构或来源不符的项目。每个文件最多 2 MB、2,000 个软件包。
- 软件源中的清单可能包含有执行权限的脚本。请只添加可信的软件源，安装前可先查看原始清单。导入导出均不处理本机代理等配置。

按 `Ctrl+F` 搜索，`Ctrl+1` 至 `Ctrl+8` 切换页面，`F5` 刷新，`F1` 查看快捷键。使用 `--opaque-window` 禁用窗口材质，`--demo` 打开交互预览。通过 `--diagnostics` 启动时会向标准错误输出启动进度，适合排查窗口加载问题。

## 下载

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

- `crates/scoop-engine` 负责清单和已安装版本索引、命令校验、队列、MDM 与缓存。可用 `cargo run --locked --example inspect -- <Scoop根目录>` 只读检查目录。
- `src-tauri` 负责桌面窗口、托盘、系统对话框和限定用途的命令接口。
- `src` 包含 React 界面、虚拟列表、查询逻辑和隔离的预览数据。
- Windows CI 在临时目录放置固定版本的 Scoop 和按 [Extras 清单](https://github.com/ScoopInstaller/Extras/blob/c9849b1d2d9e2f4ef8ad956615e5df51e74b874f/bucket/misterdownloadmanager.json) 校验的便携版 MDM，用回环地址提供带哈希的测试包，通过 WebView2 驱动编译后的窗口，验证 CLI 预下载、缓存复用、安装、锁定、运行中 MDM 的 IPC 升级流程、清理和卸载。测试实例使用独立数据目录并关闭远程控制。桌面流程使用 PowerShell 7，独立的真实 Scoop 队列测试通过 Windows PowerShell 5.1 验证原生下载、失败重试和本地版本切换。浏览器回归测试独立运行。
- `scoop/scoop-pilot.template.json` 是构建模板。版本标签工作流对验证后的两个 ZIP 计算 SHA-256，运行 `node scripts/manifest.mjs` 生成随版本发布的 `scoop-pilot.json`。

## 许可

[MIT](LICENSE) · [第三方声明](THIRD-PARTY-NOTICES.md)
