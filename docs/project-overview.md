# SpaceTome 如何工作

想先从日常操作理解各模块怎样配合，或查哪些工作仍在定时运行，可以从[使用者读本《SpaceTome 是怎样运转的》](how-spacetome-works.md)开始。更新读本时，修改 Markdown 原稿后按[图解生成说明](../scripts/guide/README.md)同步 HTML。

产品重塑与后续开发遵循 [SpaceTome · 方寸之书](product-charter.md)的产品与设计纲领。本文说明当前版本 SpaceTome 的名称、模块分工与运行方式。

SpaceTome 记录并展示个人数字生活。主面板打开时可以直接搜索，进入概览可看今天的活动，迹录用来回看更长的时间。日常操作和记录各自独立，打开工具无需先打开主面板。桌面版默认标准 108 键，可在键控设置中导入双空格配列。

## 模块与入口

[操作表的模块架构图](../apps/space-tome/view/guide/overview.rs)以 SpaceTome 为根，托盘、主面板和操作表归本体。按使用目的划分三类。

| 分类 | 归类依据 | 现有成员 |
| --- | --- | --- |
| 功能模块 | 直接完成日常任务，包括后台记录和查看状态 | 键控、键迹、混音、便笺、剪藏、窗序、机况、取色 |
| 数据体系 | 统一保存、查询和展示统计 | 数据服务 SpaceData、迹录 Jilu |
| 辅助工具 | 关联清风输入法、跨设备迁移资料 | SpaceWindLink、SpaceTransfer |

新功能是否独立运行、是否自行保存文件，都不改变它的归属。取色由本体按需打开，归入功能模块。为已有功能增加设置页或快捷键时，沿用原模块。

SpaceTome 管理入口、进程、命令、全局快捷键和统一设置。键控 SpaceKeys 负责空格组合、光标移动、成对符号等键盘增强，键迹 SpaceInput 负责键鼠汇总，混音 SpaceSound 负责应用音量和发声时段。[SpaceColor](space-keys.md#spacecolor) 包含[屏幕取色](space-keys.md#屏幕取色)、调色、传统色和收藏。取色网格和调色窗口都由本体管理，通过 WebView2 显示本地调色控件。便笺 SpaceNotes、窗序 SpaceLayout、机况 SpaceMonitor 各有自己的窗口和程序。数据服务 SpaceData 管理本机统计，迹录 Jilu 展示这些资料。清风输入法的统计由迹录同步，写作数据由用户手动录入，可来自不同的写作软件。

主机按 Shift + 空格打开[主面板和统一设置](space-keys.md#主面板和统一设置)，可以搜索应用、工具、网页和文件。系统托盘只显示 SpaceTome 的 S 图标。左键直接进入概览，右键打开混音 SpaceSound 调节默认设备和各应用的音量，中键管理键控和键迹的运行状态、重载或退出。机况、窗序等模块共用这个入口，模块独立进程和任务栏上的实时读数不需要额外的托盘图标。

键迹 SpaceInput 共用主程序的输入监听，主面板直接展示今日与累计，统计自动保存，托盘中键可以在本次运行暂停记录。需要确认键鼠计数入账时，从概览左下角进入「运行状态」，点「保存统计」。暂停键迹仍可使用键控。暂停键控后，键迹和普通全局组合键继续按各自的设置运行。两者都暂停才停止键鼠监听。设置中的「快捷键」管理按键分配，「键控」管理增强功能及输入模式。「外观与主题」和「机况与任务栏」都在主面板内编辑。空格＋F6 打开迹录 Jilu，写作数据仍可在网页录入。SpaceData 负责存储、同步、查询和备份，沿用原有 Profile 和历史来源标记。

## 从一次启动看清本体

手动双击根目录的「SpaceTome.exe」和开机自动启动（参数 `--daily`）使用同一个本体。主机首次使用包由用户双击启动，创建[空白个人资料](personal-data.md)并显示主面板。后续启动沿用资料，检查安装标记后接管托盘。[两个辅助工具](../apps/space-launchers/) 按需使用，SpaceWindLink 负责关联本机清风输入法，SpaceTransfer 负责跨设备迁移资料。

| 操作 | 谁负责 | 另一个程序如何参与 |
| --- | --- | --- |
| 单按空格、组合操作、托盘、空格＋F1 | [SpaceTome.exe](../apps/space-tome/) 常驻 | 主机点托盘 S 或再次双击本体打开概览。Shift + 空格默认打开快捷首页，F4 在首页和概览之间切换。空格＋F1 打开[操作表](../apps/space-tome/view/guide.rs)。左右空格和动作规则来自[核心库](../crates/core/)。 |
| 托盘右键、迹录 → [声音活动](jilu.md#声音活动) | 混音 SpaceSound | 本体按需打开[调音面板](../apps/space-tome/view/panel/space_sound.rs)，收起后释放接口。SpaceData 每 10 秒[采样](../apps/space-data/space_sound/mod.rs)一次，合并同一应用间隔不超过 30 秒的时段。 |
| 空格＋F2、7、8 | [SpaceNotes.exe](../apps/space-notes/) 按需启动 | 主程序发送切换、翻屏消息。便笺自己管理原生编辑器、滚动、撤销、草稿与保存。 |
| 空格＋F3、主面板搜索标签名 | [文匣](space-clip.md#文匣) | 进入剪藏，沿用原文匣的短语、标签与固定入口。 |
| 主面板搜索「剪藏」「表情」「符号」、设置中的剪藏页、启用后 Alt＋V | [剪藏](space-clip.md) | 本体管理历史、预览、分组、独立位置和快捷粘贴，支持批量拖放、导出图片、编辑收藏、直接输入表情和符号。SpaceData 使用独立本地内容库。 |
| 空格＋F6 | [SpaceData.exe](../apps/space-data/) 日用时常驻 | 主程序尝试提交计数，再打开本机浏览器。关标签页后仍可入账。 |
| 任务栏读数或主面板「机况设置」 | [机况 SpaceMonitor](../apps/space-monitor/) | 左键点击读数查看应用网络，再点收起。右键进入「机况与任务栏」。「应用网络」查看实时排行，「网络」选择网卡，「应用流量」控制应用记录和刷新间隔。SpaceMonitor 负责采样和竖栏显示，SpaceData 接收汇总，迹录「机况 → 应用流量」展示历史排行与趋势。 |
| 空格＋F7 | [SpaceLayout.exe](../apps/space-layout/) 按需启动 | 主程序查路径、窗口类与模式。布局程序记录、微调并恢复窗口。按软件启用的自动归位由本体接收新窗口通知。 |
| 清风输入、刷新词云 | 清风的独立扩展 | 清风侧分词，迹录同步按日词频，网页绘制。详见[每日词云](wordcloud.md)。 |

主程序负责重启异常退出的 SpaceData，正常退出时先尝试交付计数，再通知服务停止。便笺与布局可单独退出。程序间的约定在 [protocol](../crates/protocol/)，统计管道在 [transport](../crates/transport/)，Windows 操作在 [platform](../crates/platform/)，路径和待提交文件在 [storage](../crates/storage/)。共享代码编入所需的程序，安装目录 Shared 存放公共许可。

## 从数据找到画面

- **键鼠与快捷键**由主程序汇总，经本机管道交给 SpaceData 写入 SQLite。网页里的 `keystats` 沿用历史来源名，无需运行旧采集器。清风月报、每日词频和手动写作记录各有来源，不能相互推算。
- **浏览器**访问服务选定的本机回环地址。日用版从 `Modules/Jilu/index.html` 提供页面，试用版从 `web/index.html` 提供页面，从 `/assets/` 提供资源，通过 `/api/` 接受请求。直接打开 HTML 文件不能完整使用迹录。入口和端口取自当前运行状态，勿写死。
- **网页源码**在 [web/src](../web/src/)。[Vite](../web/vite.config.mjs) 组合 [HTML 模板](../web/src/stats-template.html)、栏目、CSS 和脚本，生成 `web/dist/设备名/`，随程序交付到 `Modules/Jilu/`。安装版的 Render 和 src 供无脚本摘要使用。改主题从[前端架构](../web/src/ARCHITECTURE.md)入手。
- **资料**独立于源码。安装根下的[个人资料](personal-data.md)合并后用 `Profile/Settings/SpaceTome.settings` 保存设置和布局，`Data/SpaceNotes` 保存便笺，`Data/SpaceData` 保存剪藏库 `SpaceData.Clipboard.db`、统计主库 `SpaceData.db` 和词频副本 `WindInput/SpaceData.Words.db`，`Data/SpaceInput` 暂存待提交汇总。还要保留标记、数据库旁文件、Runtime 和 Backups。设备间用[迁移工具](devices.md)传递选定的资料，不靠 Git 合并。

## 从哪里继续

窗序在套件中的分工、自动归位与方案的关系，以及下一步的界面设计，见[窗序产品手册](space-layout-product.md)。

先看[修改影响表](change-guide.md)，细节查[架构](architecture.md)。准备开发时看[验证与发布](development.md)，提交前看[检查清单](development.md#提交前检查)。构建和测试只需要工程与相应的工具链，无需现用安装或个人资料。
