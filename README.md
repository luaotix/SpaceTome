# SpaceTome · 方寸之书

**记录操作，展示你的生活。**

在 SpaceTome 主面板可以搜索应用、文件和常用文字，进入概览查看今天的活动，在迹录中回看长期变化。当前工程版本为 0.9.1。

适用于 Windows 10 / 11 x64。桌面工具和数据服务 SpaceData 均由 Rust 编译。日用运行无需 AutoHotkey、.NET 或 Rust 开发环境。解压时保留包里的目录结构。

## 安装与更新

从 [GitHub Releases](https://github.com/luaotix/SpaceTome/releases/latest) 下载 **SpaceTome-0.9.1-windows-x64.zip**。新装和更新共用同一个程序包。请完整解压到本地可写的新目录，保留原目录，勿覆盖解压。

- **第一次使用**　直接双击 `SpaceTome.exe`。程序会在旁边建立空白 `Profile` 并打开主面板。默认按 Shift＋空格唤出，按空格＋F1 查看操作表。
- **已有资料**　先保存工作、正常退出原程序并备份原目录。**启动新版前**，把原来的完整 [Profile](docs/personal-data.md) 复制到新目录，与 `Modules` 并列。双击启动后核对历史、便笺和设置，已有键位会继续生效。
- **添加另一台电脑**　在原电脑的「SpaceTransfer.exe → 新电脑」准备同组的独立 `Profile`，放入新电脑的程序目录后再启动。之后可通过 `.jilu` 交换统计。详见[多设备使用说明](docs/devices.md)。

日用时启用全局快捷键、本机活动统计和任务栏读数。剪藏历史默认关闭，程序不会自行设置开机启动。个人资料和备份未加密，请妥善保管。

## 日用

在主面板搜索[剪藏](docs/space-clip.md)，也可以从「设置 → 剪藏」进入。空格 + F3 打开「文匣」，还可以直接搜索文匣标签、表情或符号。在剪藏设置中开启记录后，Alt + V 查看历史，Ctrl + 数字粘贴前十条，Ctrl + Shift + V 粘贴纯文本。配置和内容只保存在本机。

剪藏的采集、格式识别和临时窗口收起机制移植自 [QcClip](https://github.com/mosheng1/QcClip) 的部分代码，由 SpaceTome 适配原生窗口、快捷键和本地存储。[来源与改动](vendor/qcclip/ORIGIN.md) · [Apache 2.0 许可](vendor/qcclip/LICENSE)

本体负责托盘、主面板、命令与全局快捷键。主机开机快捷方式指向 `SpaceTome.exe`，工作目录为程序所在目录，参数为 `--daily`。键控与主面板共用[个人设置](docs/personal-data.md)。

主机按 **Shift + 空格** 唤出[主面板](docs/space-keys.md#主面板和统一设置)，输入应用或网站名称后按回车。按 Tab 和 Shift + Tab 循环选择。按住空格可看编号，空格 + 数字打开最近使用，Ctrl + 空格 + 数字打开已固定。搜索时用空格 + 数字选当前页结果。数字按下即打开，第十项用 0。右键结果可以固定到首页或设置别名，拖动固定项调整顺序。点击搜索框或按 Ctrl + H 查看历史。

应用和网页没有匹配项时，自动交给本机 Everything 搜索文件。按 Ctrl + E 切换到文件搜索，也可用 `>` 开头。按 Shift + 回车或点 G 图标，通过默认浏览器搜索 Google。点击右上角 S 或按 Ctrl + 逗号进入设置，可修改快捷键、网址、结果条数和文件筛选。

按 F4 在快捷首页与概览之间切换，单击托盘 S 图标可直接打开概览。左右键切换概览、机况和工具，上下键选择入口，回车打开。点右上角的 S 进入设置，在「主面板 → 首页布局」设置 6 至 12 列的宽度范围、固定项排数及底部数据摘要。概览的四个常用工具可在「主面板」单独调整。Esc 逐层返回，点外部收起。收起后 30 秒内再按唤出键，可以继续刚才的搜索、概览或设置。启动项目后，下次从首页开始。「设置 → 主面板 → 恢复上次页面」可调整时长或关闭恢复。托盘双击只处理一次，右键打开混音 SpaceSound，中键或概览右下角的「···」打开管理菜单。

从迹录目录查看机况统计，或者点「设置 → 机况与任务栏 → 网络 → 查看迹录」。自动选择优先使用一张已连接的物理网卡，避开代理隧道。左键点击任务栏上的机况数字可查看各软件的实时上下行、今日用量和代理转发，再点收起，右键打开机况设置。也可从「机况」页点「应用网络」进入，点「在迹录中查看」回看应用排行与分时趋势。已接管的机况随主程序启动，主屏竖向任务栏默认在托盘上方显示透明文字，右侧竖栏空间紧张时机况通过自带的 XAML 组件调整通知区上边距，使应用图标按需上移。不会创建占位按钮，无法让位时分组轮显。系统托盘只保留 SpaceTome 的 S 图标。在「设置 → 机况与任务栏」调整字体、项目、网卡和提醒，网络页可导出流量 CSV。应用网络右上角的齿轮直达「应用流量」，可调整刷新间隔。点概览左下角的运行状态可暂时隐藏或恢复任务栏读数。旧流量与新采样的范围见[历史流量与硬件](docs/jilu.md#机况)。

**更新后任务栏少了一行，或每 6 秒换一组读数？** 先点今日概览左下角的运行状态。如果提示「等待重载」，说明 Windows 资源管理器还在使用更新前的布局组件。只重启 SpaceTome 无法替换它。保留原字号、行距和显示项目，等文件操作结束后重启 Windows 资源管理器，或保存工作后注销再登录。等任务栏稳定，再确认原有各行能同时显示。若仍轮显，请查看当前提示和任务栏剩余空间。

默认使用标准 108 键配列。按住空格再按下表中的键，即可使用键控。

| 键位 | 功能 |
| --- | --- |
| F1 | 打开或收起「SpaceTome 操作表」。概览默认的「操作表」或工具页的「快捷键速查」也可打开，点击页签或按左右方向键查看空格快捷键、托盘与混音、工具与设置 |
| F2 | [便笺](docs/space-notes.md)的打开、恢复和关闭。有修改时询问保存 |
| F3 | 打开剪藏的[文匣](docs/space-clip.md#文匣)，可直接编辑短语和标签 |
| F6 | 打开[迹录](docs/jilu.md)，先尝试提交最近的计数 |
| F7 | [窗序](docs/space-layout.md)的打开或关闭 |
| F9 | 切换默认逐字或按词导航，J / L 与 D＋J / L 互换 |
| F10 | 仅主机导入双空格配列后可用。切换右空格第三候选，候选窗可见时单按右空格发送数字 3 |
| 7 / 8 | 便笺翻屏，保持前台焦点 |


主机在「设置 → 快捷键」按主面板、全局、窗口与模块分组。可按组合键或动作名查找，数字直选可逐组更换前缀或关闭。点击操作后按组合键，例如 Ctrl + 空格，或按住 Alt 和空格再按 K。默认 Ctrl + D 暂停或恢复当前窗口的自动收起，其他应用可以正常覆盖它。更多录入和恢复方法见[快捷键说明](docs/space-keys.md)。

主机默认保留 F13 至 F15 的普通功能。使用双空格键盘时，可在「设置 → 键控 → 键盘配列」导入本地 JSON，或在这里恢复标准 108 键。导入后两个空格都能组合，右空格需由键盘发送 F13，F14 和 F15 可连续退格。重新打开迹录即可看到新键盘。已有[本机历史配置](docs/space-keys.md#本机历史统计)时可沿用其中的配列。

支持[成对标点包裹选区](docs/pairs.md)、PotPlayer 粘贴例外，也可用 Win＋滚轮调节便笺透明度。F9 和 F10 的状态保存在个人设置中。

按空格＋反引号可把选中的文字包成 `` `代码` ``。没有选中文字时插入两个反引号，光标停在中间。按住不放只触发一次。

单按空格时，松键后发送一对带标准扫描码的空格按键，供 uTools 等按键位识别操作的软件使用。是否用空格执行选中项由目标软件决定。组合键触发后不会再补空格，双空格配列启用第三候选后，候选窗可见时单按右空格仍选第三项。

迹录「活动总览 → 数据展示」汇集六类本地数据来源和[数据管理](docs/jilu.md#总览中的数据管理)。直接查看本机统计占用和主库构成，按需查看备份变化及回执整理状态，可按分类预览和导出汇总。恢复前请核对备份的完整性。

按空格＋F6 打开迹录，从目录进入[声音活动](docs/jilu.md#声音活动)。主机默认在后台统计默认输出上各应用的持续发声时段，不录音。可在「记录设置」暂停或更改排除名单。声音年轮、声音河流和年度报告列入[路线图](docs/roadmap.md)。

右键点 S 图标打开「混音 SpaceSound」。点击标题或按 D 展开、收起输出设备名，每次打开默认收起。顶部单独控制总音量。「系统」会话可用时排在应用列表首行，随列表翻页。每条滑轨下方的彩色分段显示播放电平，小音量也能看清。电平可以越过滑块，实际音量看右侧数字。点击图标或「系统」切换静音，拖动滑块或在音量条上滚动，每格调节 2%。悬停在应用图标或滑条上，顶栏会显示应用名称。活跃会话优先显示，暂停的应用仍可调节。列表超过八行时，在条外滚动或点顶栏箭头翻页。先用 Tab 或上下方向键选择，再用左右方向键微调，回车切换静音。选中的应用退出后需重新选择。调整音量会保留静音状态。按 Esc 或点击外部收起。混音只控制当前设备的共享模式会话，独占播放和分配到其他设备的应用不在控制范围内。

主机中键点击 S 图标时，菜单贴着竖向任务栏的工作区一侧打开。菜单前两行分别控制键控和键迹。暂停键控会停用空格组合及增强操作，普通全局组合键和键迹仍按各自设置运行。暂停键迹会停止记录键鼠，键控仍可使用。重载保留两项暂停状态。键迹 SpaceInput 使用本体的键鼠监听。在今日概览或「设置 → 键控」切换按词移动，使用双空格配列时还可切换右空格第三候选，在「设置 → 快捷键」修改对应的按键。主面板的字体和缩放在「设置 → 外观与主题」调整。数据服务 SpaceData 负责写库和备份，已接管的机况 SpaceMonitor 随服务启动。便笺 SpaceNotes 和窗序 SpaceLayout 按需运行。双击窗口行即可在面板内微调尺寸与贴边。左侧方案可分组，自动归位默认关闭，按整套方案开启。重复软件不能同时启用，开启后由本体接收新窗口事件。

主机上，进入概览，点「键迹 → 保存统计」。若键迹已暂停，先恢复记录。看到「键鼠统计已保存」表示上次写入失败的键鼠统计和本次取到的新计数已经入账。若提示尚未确认，请保持程序运行，检查磁盘空间和目录权限后再试。机况由后台另行提交。

最后一批统计重试后仍无法写入时，未写入的计数可能丢失。禁用、重载时会在右下角提示。锁屏或休眠期间发生的写入失败，等会话恢复后再提示。只有普通退出时需要点击确认，系统关机或注销时无需操作。[迁移工具](docs/devices.md)会等待保存结果，处理期间暂时禁用操作按钮，并显示常驻服务的恢复进度。

使用词云时，先在清风启用「每日词云」扩展，再用「SpaceWindLink.exe」关联本机可信的清风目录。点击迹录「刷新」时，扩展会把积压的汉字段按输入日期分词，随后迹录更新词云。也可以按 F5。导出本机统计时也会尝试更新词频。推荐每日词云 1.0.0，按变动日期同步，在「屏蔽部分词库」中可自行勾选一个或多个本机词库，默认不选。

[便笺](docs/space-notes.md)左上角两个固定图标分别切换主便笺、双栏便笺，点「＋」新建或打开文件。单行顶栏右侧可调字号、纸张、分栏和置顶，点「…」调整段号、段间距与窗口位置。Ctrl＋S 或正文右键菜单保存当前栏，F1 查看操作，Esc 退出。每栏滚动条随纸张变色，靠近右缘时展开。

右下角提示静音显示。按空格＋F9 或主机的空格＋F10 切换时，最新状态立即出现在当前屏幕的右下角，之前的提示上移并淡化，最多同时显示三条。每条开关提示约 1.6 秒后单独消失。提示不抢焦点，鼠标可穿透。

安装版只接受带有安装标记的 `Profile/`。请保留整个目录。备份前先退出程序，勿将个人资料提交到版本库，也不要并行运行多个输入采集器。设备资料包、统计备份及迁移文件含有个人数据，请妥善保管。

键盘和鼠标分别检查监听状态。发现设备有活动但对应监听持续无响应时，程序会尝试自动恢复，在右下角提示。已经累计的统计会保留，失效期间漏掉的输入无法补记。键控和键迹都暂停时，输入监听和相应检查才一起停止。见[迹录说明](docs/jilu.md)。

## 许可

在「设置 → 关于 → 开源许可与致谢」查看项目许可、贡献来源和品牌说明，点击「打开许可目录」可离线查阅全文。发布修改版或介绍项目时可参考[品牌使用说明](BRAND.md)。

SpaceTome 自有程序代码采用 [GPL-3.0-only](LICENSE)。[许可例外与第三方标志](EXCEPTIONS.md)说明 WebView2 和 NVIDIA NVML 的链接许可，以及速启中网站标志的使用范围。第三方组件和素材保留各自的许可。

[第三方许可清单](THIRD_PARTY.md)列出随包组件及素材。在对应版本的发布页选择 `Source code (zip)` 或 `Source code (tar.gz)` 即可免费获取工程源码。参见[依赖源码与构建说明](docs/development.md#对应源码交付)。程序包内的 `Modules/Shared/licenses/SpaceTome/SOURCE.txt` 也列出了本次构建的固定链接。

<!-- source-only -->
## 维护与交接

从[开发约定](AGENTS.md)和[构建与验证](#构建与验证)开始。仓库包含程序、资源、测试和工具，不要求已有安装、历史资料或特定的工作区目录名。

| 要解决的问题 | 阅读入口 |
| --- | --- |
| 本体是谁，F1、F2、F6、F7 如何配合 | [产品与模块](docs/project-overview.md) · [快捷键与托盘](docs/space-keys.md) |
| 一个改动会牵涉哪些地方，如何验证 | [修改影响表](docs/change-guide.md) · [日常开发与发布](docs/development.md) · [测试指南](tests/README.md) |
| 界面如何延续已有风格，词云问题查哪边 | [设计与验收](docs/design.md) · [每日词云](docs/wordcloud.md) |
| 哪些决定已落地，哪些还在讨论 | [决策与历史索引](docs/decisions.md) · [更新记录](CHANGELOG.md) |
| 怎样准备可复现的改动和测试样本 | [提交前检查](docs/development.md#提交前检查) · [资料边界](AGENTS.md#工程和资料边界) |

## 工作区目录

仓库根目录同时是 Cargo 工作区。下表中的安装路径相对于解压目录。自动化测试在隔离目录使用合成资料。

| 功能 | 源码 | 安装后的位置 |
| --- | --- | --- |
| 本体 SpaceTome | [托盘与主面板](apps/space-tome/frame.rs) | `SpaceTome.exe` |
| 键控 SpaceKeys | [按键输出与选区处理](crates/keys/) | 随本体运行，设置由本体统一保存 |
| 便笺 | [SpaceNotes](apps/space-notes/) | `Modules/SpaceNotes` |
| 窗序 | [SpaceLayout](apps/space-layout/) | `Modules/SpaceLayout` |
| 混音 SpaceSound | [分应用调音](apps/space-tome/view/panel/space_sound.rs)与[播放历史](apps/space-data/space_sound/) | 面板由 SpaceTome 按需打开，时段由 SpaceData 记录 |
| 键迹 SpaceInput | [记录控制](apps/space-tome/space_input.rs) | 随 SpaceTome 运行 |
| 机况 SpaceMonitor | [监控进程](apps/space-monitor/worker.rs) | Modules/SpaceMonitor |
| 数据服务 SpaceData | [服务](apps/space-data/main.rs) | Modules/SpaceData |
| 迹录 Jilu | [网页](web/) | Modules/Jilu |
| 共享库、公共资源 | [共享库](crates/) | 共享代码编入程序，许可文件在 `Modules/Shared` |
| 清风关联与资料迁移 | [辅助工具](apps/space-launchers/) | `SpaceWindLink.exe`、`SpaceTransfer.exe` |

[个人资料](docs/personal-data.md)按剪藏、迹录、设置和便笺管理。合并后 `Profile/Settings/SpaceTome.settings` 保存个人设置和布局，`Profile/Data/SpaceNotes` 保存 Markdown 文档，`Profile/Data/SpaceData/SpaceData.Clipboard.db` 保存剪藏及文匣。`Profile/Data/SpaceInput` 暂存待提交的输入汇总。SpaceData 将各来源的记录写入 `Profile/Data/SpaceData/SpaceData.db`，本地词频副本为同目录下的 `WindInput/SpaceData.Words.db`。`Profile/Runtime` 保留服务状态和端口，`Profile/Backups` 保留资料备份。升级时保留完整的原目录。

[Cargo 工作区](docs/architecture.md#cargo-工作区)包含六个应用包和十个库。机况布局增强组件使用独立的 Cargo 清单，随主机构建配对。构建依赖在 `vendor` 和 `.tools`。桌面程序位于 `target/Desktop/release`，网页位于 `web/dist/Desktop`。测试和打包暂存使用 `.artifacts/`。

## 从源码接手

[可选的 Alice 配列示例](docs/examples/alice.json)只随源码提供。可下载原始 JSON 文件后从主机「设置 → 键控 → 键盘配列」导入。程序只读取键位数据和说明，不会修改键盘固件。旧记录默认单列未知位置，也可在本机单独配置历史分摊规则。

本目录是独立的 Git 仓库。先看[架构与改动入口](docs/architecture.md)，再按[工程约定](AGENTS.md)和[测试指南](tests/README.md)选择验证范围。网页的开发说明见[迹录前端](web/README.md)，升级与回退见[安装和回退](docs/development.md#安装和回退)。

| 要找的内容 | 入口 |
| --- | --- |
| 主程序、快捷键及共用协议 | [主入口](apps/space-tome/main.rs)、[运行与消息分派](apps/space-tome/host.rs)、[核心库](crates/core/lib.rs)、[统计通信](crates/protocol/lib.rs)、[动作目录](crates/core/shortcut-actions.json) |
| 配套程序 | [便笺](apps/space-notes/main.rs)、[窗序](apps/space-layout/main.rs)、[机况](apps/space-monitor/worker.rs)、[数据服务](apps/space-data/main.rs) |
| 设备来源和迁移 | [设备模型](apps/space-data/devices.rs)、[原生迁移窗口](apps/space-data/devices/window.rs)、[首次初始化](apps/space-data/first_run.rs)、[日用程序包](scripts/portable.py)、[设备快照](scripts/device_snapshot.py) |
| 开发及发布 | [构建入口](build.ps1)、[离线工具链配置](env.ps1)、[打包脚本](scripts/pack.py)、[验收清理](scripts/finish_release.py) |
| 从上一代 C# 工程接管 | [一次性迁移说明](scripts/migration/README.md)。已有 Rust 安装的日常构建和测试无需经过此流程。 |

## 构建与验证

首次打包，请先阅读[对应源码交付](docs/development.md#对应源码交付)。普通编译无需准备第三方源码缓存。

在本仓库根目录使用 PowerShell 7、Python 3.11 以上、Node.js 24 以上和 pnpm 11。首次运行 `./build.ps1 -Setup` 下载项目专用的 Rust 工具链、Zstandard 静态库和[锁定的运行库](scripts/runtime_inputs.py)，校验下载内容后安装依赖并构建。Git 中不含 QuickJS、SQLite 与 WebView2 加载器的可执行文件。已有开发环境缺少 .tools/zstd/libzstd.a 时也需运行一次，解包依赖支持 Zstandard 的 tar.exe。之后可离线构建。集成测试需要本机 Chrome，Obsidian 专项的环境变量见[选区说明](docs/pairs.md)。

~~~powershell
./build.ps1
./build.ps1 -Test
./build.ps1 -Package -Performance
~~~

第一条只构建，第二条执行常规回归，第三条执行回归和性能评估，在 `.artifacts/packages/` 下生成程序包和本地源码归档，并校验文件和第三方许可。GitHub Releases 只上传程序包。追加 `-WithObsidian` 可联测隔离的 Obsidian 实例。普通构建不会读取个人资料或改动日用安装。详见[程序包与设备初始化](docs/architecture.md#程序包与设备初始化)。

需要留存源码行号时，按[离线排障说明](docs/diagnostics.md)准备独立开发依赖，再执行 `./build.ps1 -Symbols -Test -Package`。完整回归和打包使用同一次编译得到的精简程序。对应的私有符号包放在 `.artifacts/symbols/`，与发布包分开保存。普通构建保持原有行为。

常规回归与性能测试使用仓库内的合成数据和独立预期。实机键盘固件、清风真实候选、跨物理屏幕 DPI、长时间待机及不同编辑器插件仍需在相应设备和环境下体验。

## 正式版本验收

日常测试无论成功或失败都会自动移除本轮临时安装、合成资料和截图原件。[精简记录](tests/README.md)在 `.artifacts/checks/`，最多保留 20 份，合计不超过 64 MiB。测试后按 2 GiB 预算整理可再生的 Rust 中间产物。正式版本通过验收后，先保留必要的报告与经过核验的交付副本。随后可单独执行 `./build.ps1 -Finalize`。验收未通过时暂存包继续保留。

默认只检查工程内 Rust 的 `target`、网页的 `web/dist` 与已登记且内容未变的成功测试输出。若还要回收有完整归档的暂存包，先用 `./build.ps1 -PreviewCleanup -ReleaseArchive $releaseDir` 查看范围，验收完成后用相同路径运行 `./build.ps1 -Finalize -ReleaseArchive $releaseDir`。`$releaseDir` 指向仓库之外的程序包归档目录，仅供逐文件核对。未指定时不查找外部归档，保留所有暂存程序包。清理脚本会分别核验平铺的缓存和按构建目标分目录存放的缓存，一次清除符合条件的内容。含隔离资料的目录会保留，只在父目录已空时移除它。可随时用 `./build.ps1 -PreviewCleanup` 只读查看清理范围。未归档或改过的包以及历史对照程序会保留。

保留本机 `.tools`、`vendor`、`web/node_modules` 和锁文件。下次直接用 `./build.ps1` 离线重建，首次编译耗时会增加。使用依赖上次构建结果的专项测试前，先构建对应版本。
