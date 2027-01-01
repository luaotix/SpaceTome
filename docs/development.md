# 日常开发与发布

命令从 Git 仓库根目录使用 PowerShell 7 运行。首次检出先按[构建与验证](#构建与验证)准备环境。仓库有锁文件，项目专用工具链和 node_modules 不进 Git。新机器需要先准备依赖，已有环境可离线复用。

## 选择这次需要的范围

工程可以单独检出，目录名和上级目录无需固定。建议使用较短的本地路径，给 SQLite 临时副本与编译产物留出路径长度。构建只写开发产物，测试使用隔离窗口和合成资料。运行测试前检查 [首次使用与升级说明](personal-data.md#第一次使用和升级)中的启动模式，避免把安装目录当成测试工作目录。

| 修改范围 | 先检查 | 完成后核对 |
| --- | --- | --- |
| 文档 | 源码依据、示例命令、链接和 `git diff --check` | 原稿、生成内容及随包指南一致。README 的 `<!-- source-only -->` 以下内容只供源码读者使用 |
| 网页 | 按[网页说明](../web/README.md)执行 `pnpm.cmd --dir web run build`、`test` 和 `test:chrome` | 接口变化还需 Rust 服务联测 |
| 原生功能 | 按[修改影响表](change-guide.md)选择单元测试与专项检查 | 覆盖实际入口、状态保存、错误恢复和受影响的共享组件 |
| 设备资料和迁移 | 验证旧库、断线补交、去重、导入撤销和恢复 | 用合成资料比较转换前后的统计及原始副本，核对两个设备方向 |
| 发布候选 | 核对版本、完整回归、设备清单、许可和解压测试 | 分开记录构建、目标系统实测与尚未覆盖的环境 |

## 提交前检查

用 `git status --short --branch` 检查文件范围，用 `git diff` 和 `git diff --cached` 核对内容，同时检查未跟踪文件。验证文档链接和会被打包的文本，保留依赖来源、许可和必要的升级说明。测试数据须能从工程内的样本重建。实机日志、截图、资料摘要、调试符号和安装包留在工程之外或指定的构建目录。

## 构建与验证

首次打包，请先阅读[对应源码交付](#对应源码交付)。普通编译无需准备第三方源码缓存。

在本仓库根目录使用 PowerShell 7、Python 3.11 以上、Node.js 24 以上和 pnpm 11。首次运行 `./build.ps1 -Setup` 下载项目专用的 Rust 工具链、Zstandard 静态库和[锁定的运行库](../scripts/runtime_inputs.py)，校验下载内容后安装依赖并构建。Git 中不含 QuickJS 和 SQLite 的可执行文件。已有开发环境缺少 .tools/zstd/libzstd.a 时也需运行一次，解包依赖支持 Zstandard 的 tar.exe。之后可离线构建。集成测试需要本机 Chrome，Obsidian 专项的环境变量见[选区说明](pairs.md)。

~~~powershell
./build.ps1
./build.ps1 -Test
./build.ps1 -Package -Performance
~~~

第一条只构建，第二条执行常规回归，第三条执行回归和性能评估，在 `.artifacts/packages/` 下生成程序包和本地源码归档，并校验文件和第三方许可。GitHub Releases 只上传程序包。追加 `-WithObsidian` 可联测隔离的 Obsidian 实例。普通构建不会读取个人资料或改动日用安装。详见[程序包与设备初始化](architecture.md#程序包与设备初始化)。

需要留存源码行号时，按[离线排障说明](diagnostics.md)准备独立开发依赖，再执行 `./build.ps1 -Symbols -Test -Package`。完整回归和打包使用同一次编译得到的精简程序。对应的私有符号包放在 `.artifacts/symbols/`，与发布包分开保存。普通构建保持原有行为。

常规回归与性能测试使用仓库内的合成数据和独立预期。实机键盘固件、清风真实候选、跨物理屏幕 DPI、长时间待机及不同编辑器插件仍需在相应设备和环境下体验。

## 局部编译与专项检查

以下是主机版的独立示例。按本次任务选用，加载环境后再运行对应 Cargo 命令。不要和完整构建同时写入同一缓存。

~~~powershell
. ./env.ps1
cargo build --offline --locked --release --target-dir target/Desktop -p space-layout --bin SpaceLayout
cargo build --offline --locked --release --target-dir target/Desktop -p space-tome --bin SpaceTome
cargo test --offline --locked --target-dir target/Desktop -p space-tome --test shortcuts
~~~

前两条编译命令分别产生 `target/Desktop/release/SpaceLayout.exe` 与 `SpaceTome.exe`。仅构建一个 EXE 不会准备所有伙伴程序、网页或安装目录。

手动试摆[方寸书桌](space-keys.md#方寸书桌)可以运行 `./target/Desktop/release/SpaceTome.exe --desk-preview`。仅未安装的构建支持此入口。每次都从书桌打开，保留上次在预览中点「完成」保存的布置。在首页按 Esc 退出。预览共用原生搜索、概览、布置与外观设置，只提供示例目录与统计，选择外部项目时在下方显示项目名，不启动对应程序。它不会注册托盘或全局快捷键，预览配置单独放在可执行文件旁的 `Trial/Desk/`。自动化验收仍从 `./build.ps1 -TestPanel` 进入非交互窗口站。

- **布局**有[独立布局测试命令](space-layout.md#验证范围)，使用合成窗口。运行 `./build.ps1 -TestLayouts` 可单独构建布局并检查隔离窗口及截图。需要本体切换、模式和路径联测时从 `./build.ps1 -Test` 进入，重点看 [启动与升级](../tests/first_run_station.py)和[隔离日用](../tests/daily_station.py)结果。
- **机况**用 `./build.ps1 -TestMonitor`。构建会在 `target/Desktop/release` 为 `SpaceMonitor.exe` 配对 `SpaceMonitor.Layout-<SHA256>.dll`。机况程序和配套文件必须一起交付。构建脚本会先编译布局与外观共用的组件并向 SpaceMonitor 提供修订号和摘要。直接运行 `cargo build --offline --locked -p space-monitor --target-dir target/basic` 可在独立目录构建不启用自动让位和外观切换的机况，保留现有空隙和轮显。未配对产物不能直接打包，交付前用主机构建脚本重编。校验清单和主机更新映射都要包括这份配套 DLL，不能混入其他构建的文件。
- **输入和便笺**可分别用 `./build.ps1 -TestHooks`、`./build.ps1 -TestNotes`。前者检查监听与保存流程，不能替代动作表回放。修改界面还要看实际窗口，参照[设计与验收](design.md)。
- **浏览器、设备和迁移**的 `-TestBrowser`、`-TestDevices`、`-TestTransfer` 复用上次产物。源码有改动或已清理时先用 `./build.ps1` 重建目标设备，再在同一设备运行专项。主机 `-TestTransfer` 同时检查从零建立日用资料和更新保留资料。`-Package` 从同一个桌面 ZIP 解压到两个独立目录，再运行同一检查。更多条件见[测试指南](../tests/README.md)。

## 对应源码交付

### 获取与重建

1. 在所用版本的发布页下载 `Source code (zip)` 或 `Source code (tar.gz)`。程序目录内的 `Modules/Shared/licenses/SpaceTome/SOURCE.txt` 直接指向本次构建的提交。对应源码可免费获取。
2. 将工程解压到简短的新路径。按[环境要求](#构建与验证)安装开发工具，在含 `Cargo.toml` 的根目录用 PowerShell 7 运行 `./build.ps1 -Setup`。普通构建无需 Git 历史。首次运行需联网获取工具链、Cargo 与 pnpm 依赖和[运行库](../scripts/runtime_inputs.py)。
3. Rust 依赖的名称、版本和原包 SHA-256 见 [Cargo.lock](../Cargo.lock)。按 `https://static.crates.io/crates/{名称}/{名称}-{版本}.crate` 下载，文件可用 tar 解压。程序包内与 `SOURCE.txt` 同目录的 `RUST-DEPENDENCIES.tsv` 列出了本次构建解析的各个原包直链。诊断工具另有[锁文件](../scripts/symbolize/Cargo.lock)。
4. SQLite、QuickJS、图表库、表情原始数据等的下载地址与 SHA-256 见[外部源码清单](../scripts/source-inputs.json)。可用 `Get-FileHash -Algorithm SHA256` 核对下载内容。更新表情目录见 [PICKER.md](../vendor/qcclip/PICKER.md)。

### 维护者打包与发布

1. 从独立 Git 检出目录构建。复核提交、版本和隐私边界，确保本地 `v<版本>` 标签指向准备发布的提交。运行 `./build.ps1 -Setup -Package`，已有开发环境和缓存时可执行 `./build.ps1 -Test -Package`。打包过程不会上传文件或更新标签。
2. 打包前后核对工程文件摘要。仅当标签导出内容和实际工程逐文件一致时，`SOURCE.txt` 才写入固定提交的链接。缺少匹配标签时按本地构建处理，不发布这个包。其他发行者须提供与其修改版对应的源码地址。
3. 核对 `.artifacts/packages/` 中的程序包、第三方许可和本地完整源码 ZIP 内的 `SHA256SUMS.txt`。本地归档含工程、Rust 依赖原包、外部源码和构建说明，供核验和恢复。依赖未变时复用原有来源。
4. GitHub Releases 只上传 `SpaceTome-<版本>-windows-x64.zip`。在程序下载处提供对应提交的源码、依赖清单和构建说明。发布前后以未登录状态验证入口、内容和校验值，核对标签自动生成的两份源码归档。按 [GPLv3 第 1 条及第 6(d) 条](https://spdx.org/licenses/GPL-3.0-only.html)持续提供对应源码，缺少可靠上游来源时另行托管并更新指引。

## 安装和回退

1. **核对程序包。** 可用 `./build.ps1 -Test -Package` 验证程序及对应源码。按需增加[诊断符号](diagnostics.md)、性能及 Obsidian 专项。检查版本、网页、设备标志、许可和校验清单。程序包不含个人资料，首次使用和更新流程见[资料说明](personal-data.md#第一次使用和升级)。
2. **保留资料。** 更新前，保存编辑中的文档，确认统计入账，正常退出并检查待提交批次。核对现有程序及依赖，备份完整的 Profile，包括隐藏标记和数据库旁文件。先解压到新目录，再按[升级步骤](devices.md#更新与故障恢复)处理，遇到冲突或不兼容先停下查明原因。
3. **复核与回退。** 检查启动入口、服务、统计保存确认和受影响功能。回退程序前确认资料格式兼容，单独保存升级后产生的记录，避免用旧资料覆盖新内容。涉及机况时核对下方的显示状态。
4. **保留验证结果。** 正式版本更新 [CHANGELOG](../CHANGELOG.md)，只写产品变化、兼容范围和可复现的验证方法。按[正式版本验收](#正式版本验收)预览清理范围。日常测试的临时目录由[统一入口](../scripts/test_runs.py)回收，失败同样留痕。

### 任务栏读数验收

主机日用更新和回退都要检查。尤其是更换了 SpaceMonitor 或布局 DLL 时，磁盘上的配对文件与资源管理器当前使用的组件可能不同。

1. 切换前在目标任务栏记录显示项目数、实际同屏行数、是否轮显和「运行状态」中的让位提示。保留字号、行距、上下留白及自动让位开关，记下 DPI 和任务栏占用情况。
2. 切换后先记录启动阶段的读数窗口是否存在、可见和机况报告的显示状态。等任务栏布局稳定，在相近的应用按钮占用下复核。连续观察超过两个 6 秒轮显周期，确认原来能同时看到的各项仍在同一页，文字没有裁切或遮住图标。核对 S 托盘入口、机况采样和统计保存。只记录行数、状态、位置等必要信息，不保存日用桌面截图。
3. 如果原来 4 行变为 3 行加轮显，先查「等待重载」。布局 DLL 驻留在资源管理器中，只重启 SpaceTome 或重新复制 DLL 无法更新已加载的组件。不要缩小字号、改间距、删除已加载文件或绕过版本检查。未恢复前将显示验收记录为待完成。
4. 获准重启资源管理器时，先确认没有正在进行的文件操作，提醒桌面和任务栏会短暂消失。确认新任务栏已响应、旧组件已退出，再复核上述项目。若退出卡住，先检查文件操作和窗口，不擅自强制结束进程。也可等用户下次正常登录后复核。
5. 若没有旧组件提示但仍轮显，测量最后一个应用按钮底边到首个托盘按钮顶边的距离，扣除上下留白，与[布局代码](../apps/space-monitor/layout.rs)按当前 DPI 计算的最低高度比较。结合让位提示判断实际空间限制。另见[机况显示规则](jilu.md#机况)。

主机安装目录下用 `.\SpaceTome.exe --readout-status | Out-String | ConvertFrom-Json` 查询本次显示状态。命令复用本体和机况之间的只读请求，不打开面板或启动服务。退出码非零表示未取得有效状态，不据此推定窗口隐藏。

- 每次观察同时记录时间、窗口是否存在、可见性、实际行数和返回的四个字段。先看 `hidden` 是否处于本次会话主动隐藏状态，再看 `mode`。`Starting`、`NoBar`、`Measuring`、`NoRoom` 分别表示尚未刷新、未找到可用竖栏、测量中和空间不足。`WindowUnavailable` 表示已有位置但读数窗口暂不可用，`Fullscreen` 表示为全屏窗口让路或等待恢复绘制。
- `Visible` 与 `Rotating` 分别表示同屏与轮显。`spacing` 说明让位情况，`contrast` 说明取色情况。服务状态是上次刷新结果，可能与采样时刻略有偏差。遇到不一致时保留原始样本，复核进程是否更换、窗口是否存在、实际行数和任务栏空位。保留后续恢复时刻，不用恢复后的结果覆盖早期样本。

## 正式版本验收

日常测试无论成功或失败都会自动移除本轮临时安装、合成资料和截图原件。[精简记录](../tests/README.md)在 `.artifacts/checks/`，最多保留 20 份，合计不超过 64 MiB。测试后按 2 GiB 预算整理可再生的 Rust 中间产物。正式版本通过验收后，先保留必要的报告与经过核验的交付副本。随后可单独执行 `./build.ps1 -Finalize`。验收未通过时暂存包继续保留。

默认只检查工程内 Rust 的 `target`、网页的 `web/dist` 与已登记且内容未变的成功测试输出。若还要回收有完整归档的暂存包，先用 `./build.ps1 -PreviewCleanup -ReleaseArchive $releaseDir` 查看范围，验收完成后用相同路径运行 `./build.ps1 -Finalize -ReleaseArchive $releaseDir`。`$releaseDir` 指向仓库之外的程序包归档目录，仅供逐文件核对。未指定时不查找外部归档，保留所有暂存程序包。清理脚本会分别核验平铺的缓存和按构建目标分目录存放的缓存，一次清除符合条件的内容。含隔离资料的目录会保留，只在父目录已空时移除它。可随时用 `./build.ps1 -PreviewCleanup` 只读查看清理范围。未归档或改过的包以及历史对照程序会保留。

保留本机 `.tools`、`vendor`、`web/node_modules` 和锁文件。下次直接用 `./build.ps1` 离线重建，首次编译耗时会增加。使用依赖上次构建结果的专项测试前，先构建对应版本。
