# 日常开发与发布

命令从 Git 仓库根目录使用 PowerShell 7 运行。首次检出先按 [README](../README.md#构建与验证)准备环境。仓库有锁文件，项目专用工具链和 node_modules 不进 Git。新机器需要先准备依赖，已有环境可离线复用。

## 选择这次需要的范围

工程可以单独检出，目录名和上级目录无需固定。建议使用较短的本地路径，给 SQLite 临时副本与编译产物留出路径长度。构建只写开发产物，测试使用隔离窗口和合成资料。运行测试前检查 [README](../README.md#选择入口) 中的启动模式，避免把安装目录当成测试工作目录。

| 修改范围 | 先检查 | 完成后核对 |
| --- | --- | --- |
| 文档 | 源码依据、示例命令、链接和 `git diff --check` | 原稿、生成内容及随包指南一致。README 的 `<!-- source-only -->` 以下内容只供源码读者使用 |
| 网页 | 按[网页说明](../web/README.md)执行 `pnpm.cmd --dir web run build`、`test` 和 `test:chrome` | 接口变化还需 Rust 服务联测 |
| 原生功能 | 按[修改影响表](change-guide.md)选择单元测试与专项检查 | 覆盖实际入口、状态保存、错误恢复和受影响的共享组件 |
| 设备资料和迁移 | 验证旧库、断线补交、去重、导入撤销和恢复 | 用合成资料比较转换前后的统计及原始副本，核对两个设备方向 |
| 发布候选 | 核对版本、完整回归、设备清单、许可和解压测试 | 分开记录构建、目标系统实测与尚未覆盖的环境 |

## 提交前检查

用 `git status --short --branch` 检查文件范围，用 `git diff` 和 `git diff --cached` 核对内容，同时检查未跟踪文件。验证文档链接和会被打包的文本，保留依赖来源、许可和必要的升级说明。测试数据须能从工程内的样本重建。实机日志、截图、资料摘要、调试符号和安装包留在工程之外或指定的构建目录。

## 局部编译与专项检查

以下是主机版的独立示例。按本次任务选用，加载环境后再运行对应 Cargo 命令。不要和完整构建同时写入同一缓存。

~~~powershell
. ./env.ps1
cargo build --offline --locked --release --target-dir target/Desktop -p space-layout --bin SpaceLayout
cargo build --offline --locked --release --target-dir target/Desktop -p space-tome --bin SpaceTome
cargo test --offline --locked --target-dir target/Desktop -p space-tome --test shortcuts
~~~

前两条编译命令分别产生 `target/Desktop/release/SpaceLayout.exe` 与 `SpaceTome.exe`。仅构建一个 EXE 不会准备所有伙伴程序、网页或安装目录。

- **布局**有[独立布局测试命令](space-layout.md#验证范围)，使用合成窗口。运行 `./build.ps1 -TestLayouts` 可单独构建布局并检查隔离窗口及截图。需要本体切换、模式和路径联测时从 `./build.ps1 -Test` 进入，重点看 [练习](../tests/desktop.py)和[隔离日用](../tests/daily_station.py)结果。
- **机况**用 `./build.ps1 -TestMonitor`。构建会在 `target/Desktop/release` 为 `SpaceMonitor.exe` 配对 `SpaceMonitor.Layout-<SHA256>.dll`。机况程序和配套文件必须一起交付。构建脚本会先编译布局与外观共用的组件并向 SpaceMonitor 提供修订号和摘要。直接运行 `cargo build --offline --locked -p space-monitor --target-dir target/basic` 可在独立目录构建不启用自动让位和外观切换的机况，保留现有空隙和轮显。未配对产物不能直接打包，交付前用主机构建脚本重编。校验清单和主机更新映射都要包括这份配套 DLL，不能从旧安装复制替代品。
- **输入和便笺**可分别用 `./build.ps1 -TestHooks`、`./build.ps1 -TestNotes`。前者检查监听与保存流程，不能替代动作表回放。修改界面还要看实际窗口，参照[设计与验收](design.md)。
- **浏览器、设备和迁移**的 `-TestBrowser`、`-TestDevices`、`-TestTransfer` 复用上次产物。源码有改动或已清理时先用 `./build.ps1` 重建目标设备，再在同一设备运行专项。主机 `-TestTransfer` 同时检查从零建立日用资料和更新保留资料。`-Package` 直接解压生成的两个主机 ZIP 再运行同一检查。更多条件见[测试指南](../tests/README.md)。

## 对应源码交付

[运行文件清单](../scripts/runtime_inputs.py)固定 QuickJS、SQLite 和 WebView2 加载器的上游地址、下载摘要、归档成员和文件摘要。首次 `-Setup` 将缺少的依赖下载到 `.tools/runtime-downloads/` 并单独复核目标文件。日常构建和打包只用本地已验证的文件。检出路径可包含空格，Rust 参数在 PowerShell 和任务栏组件脚本中都用 Cargo 的编码参数格式传递。

1. 在 Git 检出目录运行 `./build.ps1 -Setup -Package`。已安装开发工具时，也可先在加载 `. ./env.ps1` 的终端运行 `python -B scripts/source_bundle.py prepare --fetch`，仅补齐缺少的上游源码。下载地址和 SHA-256 固定在 [source-inputs.json](../scripts/source-inputs.json)。缓存位于 `.tools/source-cache`，普通 `-Package` 离线使用。不要用未经核验的新摘要绕过校验。
2. 编译前记录工作区文件摘要，打包时核对同一批文件的实际内容。交付范围包括工程源码、文档、脚本、测试、固定资源和锁文件，不带 Git 历史、安装目录、Profile、编译器或缓存目录。新增文件先核对再加入 Git。未提交的已跟踪改动也会进入源码包，正式发布前必须复核差异。
3. 在 `.artifacts/packages` 将每个程序包与其 `licenses/SpaceTome/SOURCE.txt` 指向的源码 ZIP 配对，日用包从 `Modules/Shared` 下查找。按整包 SHA-256 验证，再按 ZIP 内的 `SHA256SUMS.txt` 复核内容。试用、首次使用和更新包共用同一轮的源码 ZIP。同版不同构建按摘要区分。
4. [GPLv3 第 6 条](https://spdx.org/licenses/GPL-3.0-only.html)要求的对应源码随程序一起归档。提供程序下载时，在同一位置同时提供匹配的源码 ZIP，免额外费用，程序可下载期间保持源码可用。不得只提供最新分支。打包脚本不会上传文件或更改仓库可见性。

**从源码重建**。把源码 ZIP 解压到简短的新路径，按 `BUILD.txt` 在 `Development` 下执行命令。普通重建无需 Git 历史，首次安装需联网取得工具链、Cargo 索引和 pnpm 构建依赖。原始 Rust 依赖在同级 `crates` 中，均为可解包的 `.crate` 文件，校验值与 `Cargo.lock` 一致。外部库和表情原始数据在 `upstream` 中，更新表情目录时按 [PICKER.md](../vendor/qcclip/PICKER.md) 操作。重新发行前将审核后的工程纳入自己的 Git 仓库，再按上述步骤打包。

## 安装和回退

1. **核对程序包。** 可用 `./build.ps1 -Test -Package` 验证桌面程序及对应源码。按需增加[诊断符号](diagnostics.md)、性能及 Obsidian 专项。检查版本、网页、设备标志、许可和校验清单。普通包不含个人资料，首次使用与程序升级的区别见[资料说明](personal-data.md#第一次使用和升级)。
2. **保留资料。** 从旧版本升级前，保存编辑中的文档，确认统计入账，正常退出并检查待提交批次。核对旧程序及依赖，备份完整的 Profile，包括隐藏标记和数据库旁文件。先解压到新目录，再按[升级步骤](devices.md#更新与故障恢复)处理，遇到冲突或不兼容先停下查明原因。
3. **复核与回退。** 检查启动入口、服务、统计保存确认和受影响功能。回退程序前确认资料格式兼容，单独保存升级后产生的记录，避免用旧资料覆盖新内容。涉及机况时核对下方的显示状态。
4. **保留验证结果。** 正式版本更新 [CHANGELOG](../CHANGELOG.md)，只写产品变化、兼容范围和可复现的验证方法。按[正式版本验收](../README.md#正式版本验收)预览清理范围。日常测试的临时目录由[统一入口](../scripts/test_runs.py)回收，失败同样留痕。

### 任务栏读数验收

主机日用更新和回退都要检查。尤其是更换了 SpaceMonitor 或布局 DLL 时，磁盘上的配对文件与资源管理器当前使用的组件可能不同。

1. 切换前在目标任务栏记录显示项目数、实际同屏行数、是否轮显和「运行状态」中的让位提示。保留字号、行距、上下留白及自动让位开关，记下 DPI 和任务栏占用情况。
2. 切换后先记录启动阶段的读数窗口是否存在、可见和机况报告的显示状态。等任务栏布局稳定，在相近的应用按钮占用下复核。连续观察超过两个 6 秒轮显周期，确认原来能同时看到的各项仍在同一页，文字没有裁切或遮住图标。核对 S 托盘入口、机况采样和统计保存。只记录行数、状态、位置等必要信息，不保存日用桌面截图。
3. 如果原来 4 行变为 3 行加轮显，先查「旧版组件」。布局 DLL 驻留在资源管理器中，只重启 SpaceTome 或重新复制 DLL 无法更新已加载的组件。不要缩小字号、改间距、删除已加载文件或绕过版本检查。未恢复前将显示验收记录为待完成。
4. 获准重启资源管理器时，先确认没有正在进行的文件操作，提醒桌面和任务栏会短暂消失。确认新任务栏已响应、旧组件已退出，再复核上述项目。若退出卡住，先检查文件操作和窗口，不擅自强制结束进程。也可等用户下次正常登录后复核。
5. 若没有旧组件提示但仍轮显，测量最后一个应用按钮底边到首个托盘按钮顶边的距离，扣除上下留白，与[布局代码](../apps/space-monitor/layout.rs)按当前 DPI 计算的最低高度比较。结合让位提示判断实际空间限制。另见[机况显示规则](jilu.md#机况)。

主机安装目录下用 `.\SpaceTome.exe --readout-status | Out-String | ConvertFrom-Json` 查询本次显示状态。命令复用本体和机况之间的只读请求，不打开面板或启动服务。退出码非零表示未取得有效状态，不据此推定窗口隐藏。

- 每次观察同时记录时间、窗口是否存在、可见性、实际行数和返回的四个字段。先看 `hidden` 是否处于本次会话主动隐藏状态，再看 `mode`。`Starting`、`NoBar`、`Measuring`、`NoRoom` 分别表示尚未刷新、未找到可用竖栏、测量中和空间不足。`WindowUnavailable` 表示已有位置但读数窗口暂不可用，`Fullscreen` 表示为全屏窗口让路或等待恢复绘制。
- `Visible` 与 `Rotating` 分别表示同屏与轮显。`spacing` 说明让位情况，`contrast` 说明取色情况。服务状态是上次刷新结果，可能与采样时刻略有偏差。遇到不一致时保留原始样本，复核进程是否更换、窗口是否存在、实际行数和任务栏空位。保留后续恢复时刻，不用恢复后的结果覆盖早期样本。
