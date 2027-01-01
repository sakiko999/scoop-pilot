# 包管理器、软件包生态和安装位置

Scoop Pilot 为每个管理器提供相同的读取和操作接口。以 `typescript` 为例，npm、pnpm 和 Bun 都可以在仓库中查到这个名字，也可以分别安装它。在「软件包」里切换范围即可查看同一份包索引。「全部软件包」把相关搜索结果合并为一组，「已安装」和「可更新」按实际安装位置分开列出。

| 概念 | 例子 | 用途 |
| --- | --- | --- |
| 生态 `ecosystem` | `npm`、`crates` | 决定包名语法、版本语义和关联展示。不能据此取得另一个管理器的写入权限。 |
| 管理器 `manager` | `npm`、`pnpm`、`bun`、`cargo`、`scoop`、`winget`、`windows` | 确定本机接口、参数、能力、软件源和校验方式。 |
| 软件源 `source` | 系统已登记的索引名称和地址 | 选择由管理器提供的索引。切换软件源会使已查询的操作失效。 |
| 全局安装环境 `instance` | pnpm 当前的全局根目录、命令目录和仓库 | 区分同一个管理器切换路径前后的目标。由引擎解析，界面只回传标识。 |
| 软件包 `id` | `@scope/cli`、`main/git`、`Git.Git` | 保留管理器给出的原始标识，用于查询和执行。 |
| 安装记录 | 包目录、已安装版本、架构 | 表示实际安装。管理器只允许按名称操作且记录有歧义时，保留全部记录并禁用写入。 |

`ecosystem:npm` 会选中 npm、pnpm 和 Bun。搜索按各自配置访问软件源。同名包的仓库、授权和版本可能不同。平铺搜索结果时，选择目标会同步切换版本、描述、命令和路径。按管理器或来源分组可查看全部结果。收藏、任务、批量勾选和写入按 `manager + instance + id` 隔离。GPUI 使用 `workspace.json` 保存这些收藏键和分组偏好。

## 只有本机清单的来源

`PackageManager::installed_only()` 表示管理器只提供本机记录。Windows 实现读取当前用户、机器级 32 位和 64 位卸载信息，以及当前用户的应用包。它参加已安装视图和任务队列，不参加在线查询、软件源和批量更新。名称和版本均吻合且没有歧义时，WinGet 和 Windows 在已安装视图中共用一行，可以切换操作目标。执行请求仍然绑定到各自的安装记录。

引擎在卸载前记录目标，任务成功后进行可选的只读检查。界面只提交扫描返回的对象，文件和注册表的实际地址由引擎解析。隔离操作和安装、更新、卸载互斥，按项重新检查安装状态、路径及扫描快照。恢复只接受原隔离目录里可验证的记录。新的管理器应当通过现有记录提供名称、实际路径和安装范围，避免把命令或自由输入的路径交给清理逻辑。

## 如何确定全局路径

| 管理器 | 包与命令目录 | 读写范围 |
| --- | --- | --- |
| [npm](https://docs.npmjs.com/cli/v11/commands/npm-root/) | `npm root --global` 和 `npm prefix --global`。Windows 的命令目录就是 prefix。 | 只列出顶层安装，使用 `install --global` 和 `uninstall --global`。 |
| [pnpm](https://pnpm.io/cli/root) | `pnpm root --global` 和 `pnpm bin --global`。每个包优先取 `list --global --depth=0 --long --json` 返回的实际路径。 | 新版 pnpm 可能按工具建立独立项目。读取项目里的直接依赖声明，跳过可识别的文件、链接、Git 和别名更新。 |
| [Bun](https://bun.com/docs/pm/cli/pm) | `bun pm ls --global` 返回的全局项目和 `bun pm bin --global`。 | 从全局项目直接依赖读取包名，再查对应安装的 `package.json` 得到实际版本。按完整包名查询仓库。 |
| [Cargo](https://doc.rust-lang.org/cargo/commands/cargo-install.html) | 优先取 `CARGO_INSTALL_ROOT`、Cargo 配置 `install.root`，再使用 `CARGO_HOME` 或用户的 `.cargo`。命令目录是根目录下的 `bin`。 | `cargo install --list` 按 crate 枚举工具。`cargo install <name> --version <version>` 编译安装可执行 crate。卸载按 crate 名操作。 |

各 CLI 的工作目录是一次性的。npm 的 `prefix` 等设置若把全局包或命令目录指向这个临时位置，Pilot 会在读取时提示改用绝对路径。Cargo 的 `install.root` 只写 `tools` 时，一些版本会按工作目录解释。请使用绝对路径，或按 [Cargo 配置文件的相对路径规则](https://doc.rust-lang.org/cargo/reference/config.html#config-relative-paths) 写成 `./tools`。`CARGO_INSTALL_ROOT` 需要使用绝对路径。支持通过 `include` 引入的配置。若多处都设置了安装目录，主文件优先，后引入的文件优先于先引入的文件。相对路径从定义该设置的配置文件所在目录的上一级开始解析。

每个管理器当前管理一套生效的 CLI 和全局环境。若路径指向 [Corepack](https://github.com/nodejs/corepack#environment-variables) 启动器，Pilot 仅使用本机已有的工具版本。请先在终端准备好需要的版本。改动 prefix 或安装根后按 F5。若系统 PATH 本身改变，需要重启应用以继承新环境。全局安装不等于管理员权限，也不能保证该目录在系统 PATH 中优先。原生端另行记录规范化后的全局目录和命令目录标识。若已经读取的管理器共用全局目录或命令目录，确认框会提示涉及的管理器。处于同一生态且共用全局目录时，队列会拒绝对同名包的重复操作。仅共用命令目录时，命令仍可能重名，操作前需核对目标。

## 软件源与安装环境

每次读操作都带有管理器独立的 `ReadScope`，包含目录快照和当前的源选择。具备可选源的适配器通过 `sources` 和 `test_source` 实现发现与测试。GPUI 设置页为支持切换索引的管理器提供软件源选择。测试和保存均须匹配该管理器最近返回的列表。

[WinGet](../crates/scoop-engine/src/managers/winget/sources.rs) 支持现有的 HTTPS 预索引源。选择覆盖项后，操作请求必须携带相同的源名称和地址。执行前会再次核对系统配置。源变更使该管理器的快照和在途查询失效。已有任务时禁止中途换源。已安装的 Windows 软件仍按原来的管理器和 ID 标识，切换镜像不会复制安装记录。

npm、pnpm、Bun 和 Cargo 的软件源由各自的 CLI 配置决定。全局环境标识包含能识别的仓库信息，仅在界面展示不含凭据的默认地址或仓库别名。包作用域另有配置时，以对应工具的实际解析结果为准。

## 从查询到执行

1. [注册表](../crates/scoop-engine/src/managers/mod.rs)把管理器 ID 映射到内置实现。每个实现通过 `detect` 定位可执行文件。所有路径统一通过 `environment.tools` 发布。停用管理器使其在途查询失效，原生端也会拒绝新的操作。
2. [桌面运行时](../crates/scoop-desktop/src/runtime.rs)直接调用 `Engine::inventory`、`Engine::search` 和 `Engine::details`。每个包管理器独立执行阻塞读取，结果通过通道送回 GPUI。更换来源、停用管理器或切换查询后，旧结果无法覆盖新快照。读取失败的管理器仅保留只读信息，其他管理器仍可操作。Scoop 复用本地清单、依赖和缓存。
3. [全局工具](../crates/scoop-engine/src/managers/developer.rs)在独立临时工作目录调用 CLI，避免读取启动目录的项目配置。仅当用户手动检查更新时才按已安装的包名查询版本。搜索到新版不会直接产生升级权限。刷新时，仅在环境、包名、安装位置、版本都相同且依然可管理的情况下复用已查到的版本。同一生态共用全局根目录的管理器会等该目录的写入队列执行完后一起刷新，其他目录可以独立读取。
4. [软件包索引](../crates/scoop-desktop/src/catalog.rs)将快照和在线匹配合并，按可用能力生成 `Row::request`。已安装、可更新和发现视图均由同一组索引生成。以下请求都使用同一个 `update`，各适配器负责翻译为自己的命令。全局工具使用已核对的版本，界面只提交结构化请求，命令和参数由引擎生成。

```json
[
  { "manager": "scoop", "kind": "update", "id": "main/git" },
  { "manager": "winget", "kind": "update", "id": "Git.Git" },
  { "manager": "pnpm", "instance": "<原生端返回的标识>", "kind": "update", "id": "@scope/cli", "targetVersion": "2.0.0" }
]
```

5. [队列](../crates/scoop-engine/src/queue.rs)先校验全部请求，包括同一安装位置内的冲突，再串行执行。CLI 路径、全局根、命令目录和可识别的仓库共同确定环境标识。执行前重新读取安装状态，目录改变或目标不再符合条件时停止。执行后再次读取，核对目标版本或确认已经卸载。先前已成功的任务不会因后续失败而回滚。

## 下载记录

软件包工作区只展示安装、版本和来源等信息。下载面板使用 `(task.id, download.id)` 定位单次传输，包括同一任务中的多个文件和镜像重试。接入预下载的适配器通过 `mdm::fetch_verified` 发出开始、进度、校验和完成事件。原生下载没有可观测的速度时，保留任务日志即可。

[任务和下载](../crates/scoop-desktop/src/transfers.rs)共享任务快照。每次通知只更新任务状态，下载面板按需读取所选传输的 `Download::samples`。下载进度变化不会触发整个软件包索引重建。引擎使用单调时钟，每 250 毫秒保留一条读数，维护最近 60 秒的样本和整次传输的峰值。界面按实际时间绘图，速度缺失时保留空白。清除任务历史会一起释放样本。

## 增加一个管理器

- 在 [Rust 注册表](../crates/scoop-engine/src/managers/mod.rs)声明稳定 ID 并实现 `PackageManager`。复用已有 `Action`，为可写操作实现来源校验、目标冲突检查、执行和结果验证，按需提供搜索或详情。对仅支持读取的适配器拒绝写入。
- 对 npm 兼容的全局工具，参考 [JavaScript 适配器](../crates/scoop-engine/src/managers/javascript.rs)复用包名、元数据和版本解析，单独实现 CLI 探测、路径解析、安装清单和命令参数。不同仓库之间不能替换搜索结果。
- 在[统一索引](../crates/scoop-desktop/src/catalog.rs)中确认新管理器映射到合适的记录类型和可用操作。在[操作预览](../crates/scoop-desktop/src/catalog/commands.rs)中补全命令、协议和风险提示。窗口及各页面复用管理器注册表和统一记录。接入预下载时，适配器负责选择文件、提供可信校验值并将验证后的文件交给原生工具。
- 增加[预览数据](../crates/scoop-desktop/fixtures/demo.json)、[目录测试](../crates/scoop-desktop/src/catalog/tests.rs)及[原生窗口回归](../crates/scoop-desktop/src/walkthrough.rs)。用 `node scripts/global-smoke.mjs` 验证实际全局工具。脚本在临时目录启动本机测试仓库，安装两个版本，模拟 npm 切换目录，检查同名包隔离并清理。请确保本机可调用 npm、pnpm、Bun、Cargo 和 tar。

更多构建与验证命令见 [README](../README.md#开发与验证)。
