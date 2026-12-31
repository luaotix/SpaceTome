# 修改影响表

原生窗口先看[界面分工](native-ui.md)和[剪藏样板](native-ui.md#剪藏样板)。先按用户描述找到负责模块，再沿实际改动扩大验证范围。表内列的是容易遗漏的关联，命令与前提见[开发流程](development.md)和[测试指南](../tests/README.md)。

| 任务 | 首选入口 | 容易遗漏的影响与验证 |
| --- | --- | --- |
| 模块窗口打开、收起与常驻 | [统一标准](design.md#打开与常驻)、[逐窗审核](window-audit.md)、[唤出](../apps/space-tome/activation.rs)、[外部点击](../apps/space-tome/popup.rs) | 按[验收步骤](window-audit.md#实现与验收依据)核对图钉与改键、两组按钮、独立进程和编辑保护。隔离实窗检查窗口状态，实机另查任务栏图标增减与恢复。 |
| 全局快捷键、统一命令、键控与键迹开关 | [命令目录](../apps/space-tome/commands.rs)、[注册与冲突](../apps/space-tome/shortcuts.rs)、[窗口与作用范围](../apps/space-tome/shortcuts/routing.rs)、[分派](../apps/space-tome/host.rs)、[键控](../crates/keys/) | 核对搜索、托盘和全局键的同一入口，验证双向改键冲突与恢复、独立暂停的四种组合、重启恢复和保存确认。跨窗口修改加跑主面板专项，核对前台切换、编辑选区、长按及非输入窗口。 |
| 空格、键位、F9/F10 | [快捷键](space-keys.md)、[动作目录](../crates/core/shortcut-actions.json) | 动作 ID、输入状态、F1 排序、统计字母与两种键盘。跑独立回放，监听及保存改动加输入专项。 |
| 主面板、搜索和统一设置 | [主面板](../apps/space-tome/view/panel/launcher/)、[按键分流](../apps/space-tome/view/panel/launcher/keys.rs)、[输入汇总](../apps/space-tome/service.rs)、[概览流量](../apps/space-tome/service/overview.rs) | `-TestPanel` 检查快捷搜索、概览、内嵌设置和任务栏往返。改[统计接口](../apps/space-data/devices/view/panel_cache.rs)还跑 `-TestDevices`。改空格处理还跑 `-TestHooks`、核心库测试和[独立回放](../tests/shortcuts.rs)。 |
| [个人资料与备份](personal-data.md) | [设置读写](../crates/storage/bundle.rs)、[规则](../crates/storage/protection.rs)、[版本与提取](../apps/space-data/protection.rs)、[容量](../apps/space-data/inventory.rs) | 核对设置转换前后原始字节、旧项冲突、选择性备份、恢复隔离和损坏保护。运行合并资料下的[剪藏实窗](../tests/clip_station.py)和[迹录容量](../tests/SpaceData/inventory.py)。修改[清理任务](../apps/space-data/clip/retention.rs)还需检查保护范围、触发值和清理量上限及 `-TestClipRetention` [大库联测](../tests/SpaceData/clip_retention.py)。 |
| 剪藏、文匣与表情符号 | [工作窗口](../apps/space-tome/clip/ui.rs)、[布局](../apps/space-tome/clip/ui/layout.rs)、[动作](../apps/space-tome/clip/ui/actions.rs)、[改键](../apps/space-tome/clip/ui/preferences.rs)、[入口](../apps/space-tome/view/panel/launcher/settings.rs)、[剪藏库](../apps/space-data/clip.rs) | 跑 `-TestPanel`，核对主面板直达、主题与字号、改键冲突、返回保留选区和常驻。用 `-TestClip` 核对两栏、拖动、卡片与预览。统计调整另跑 `-TestHooks`、`-Test` 和 `-TestBrowser`，验证断线、重复交付、设备合并与撤销。等待窗口测试结束后再跑 `-TestClipBrowser` 的 [Chrome 和 Edge 隔离测试](../tests/clip_browser.py)，检查浅色宽窗、图片、链接和文件剪贴板。 |
| 系统托盘与模块入口 | [唯一托盘规则](../AGENTS.md#单一托盘入口)、[Frame](../apps/space-tome/frame.rs)、[通知管道](../crates/transport/lib.rs) | [工作区检查](../tests/workspace.py) 同时检查源码和编译出的 EXE。跑 `-TestPanel` 和 `-TestMonitor`，验证提醒、读数显隐、布局唤回和统计导出。 |
| 桌面主题与图标控件 | [主题登记](../crates/theme/lib.rs)、[图标规则](design.md#图标与交互反馈)、[反馈组件](../crates/theme/icons.rs) | `./build.ps1 -TestPanel` 遍历登记表，检查配色、交互和[实窗](../tests/README.md#悬浮提示)。其他受影响的窗口按各模块专项验证。 |
| F1、托盘和窗口图标 | [frame.rs](../apps/space-tome/frame.rs)、[view.rs](../apps/space-tome/view.rs) | [主机托盘面板](../apps/space-tome/view/panel.rs)、速查和停用状态分开看。区分托盘、任务栏和文件图标。实窗检查焦点、双击及切换。 |
| 标点与选区 | [选区处理](pairs.md)、[实现](../crates/keys/pairs/) | 空选区、换行、撤销、焦点变化、剪贴板恢复。需时验证隔离 Obsidian，避免占用日用剪贴板。 |
| 便笺外观、滚动和编辑 | [便笺](space-notes.md)、[控件分工](architecture.md#便笺的标签栏和文件)、[表格](grid.md) | 绘制与命中坐标、多栏、中文输入、撤销、草稿和关窗保存。执行便笺专项。 |
| F7 窗序 | [界面分工](native-ui.md#窗序的应用)、[布局](../apps/space-layout/ui/layout.rs)、[面板操作](../apps/space-layout/actions.rs)、[匹配](../crates/layout-core/model.rs)、[配置](../crates/layout-core/store.rs) | 分组、数值、贴边和整套[自动归位](../apps/space-tome/host/placement.rs)运行 -TestLayouts 与 -TestPanel。示例与桌面模式分开，核对同名选择、取消不移动、负坐标、工作区变化、重录和前景。改窗口类或协议还要查[本体](../apps/space-tome/native.rs)及 F7 再次切换。 |
| 迹录网页启动、断线与恢复 | [网页监听](../apps/space-data/web_listener.rs)、[地址核验](../apps/space-tome/service/session.rs)、[标签唤回](../apps/space-tome/service/tabs.rs) | [隔离联测](../tests/SpaceData/http_recovery.py)核对网页失联期间的统计交付、同端口与换端口重启。另查[写入回执](../apps/space-data/api/tests.rs)、原标签重连和草稿保留。 |
| 迹录样式、主题或三维场景 | [网页架构](../web/src/ARCHITECTURE.md)、[界面标准](design.md) | 桌面版四个主题、窄屏、静态回退、无脚本页。先用网页测试，改接口后补真实服务联测。 |
| 机况 SpaceMonitor、历史流量或硬件 | [侧栏定位](../apps/space-monitor/layout.rs)、[采样](../apps/space-monitor/)、[传感器与几何](../crates/monitor-win/)、[历史页](../web/src/monitor/) | `./build.ps1 -TestMonitor`。定位核对像素缺口、托盘图标锚点、间距释放、项目增减、菜单开关、托盘边距和拥挤时轮显。统计核对交接日、累计、断线与跨小时、缺读、重试、同日输入、备份恢复。改主托盘入口再跑 `-TestPanel`。 |
| 键迹 SpaceInput、快捷键入账与保存确认 | [计数](../crates/core/aggregate.rs)、[提交](../apps/space-tome/recorder.rs)、[管道](../crates/transport/)、[入账](../apps/space-data/facts.rs) | 编号、断线、重试、去重、批次确认、跨日、暂停、异常退出和历史评分。联查浏览器读取与双机贡献。 |
| 词云、屏蔽词库、输入字数 | [每日词云](wordcloud.md)、[月报](../apps/space-data/wind.rs) | 先区分原始分词、同步副本和显示过滤。更换扩展与更新迹录分别验收。 |
| 统计库、写作和跨设备 | [统计](jilu.md)、[迁移](devices.md)、[设备实现](../apps/space-data/devices.rs) | 旧库升级、保存冲突、重试、同日合并、重复导入、撤销、首次历史只计一次。迁移前后核对两端资料与原暂停状态。 |
| 新增独立工具 | [工作区](../Cargo.toml)、[职责分层](architecture.md#cargo-工作区)、[路径](../crates/storage/install.rs) | 先说明为何需要独立生命周期。若需要，联查启动和退出、模式隔离、资料位置、设备适用范围、许可、安装清单、卸载与回退。 |
| 程序名、安装目录或启动入口 | [下方核对清单](#更名或迁移入口)、[桌面版交付](development.md#安装和回退) | 开发和日用保持相同的程序名。版本资源见 [product_info.rs](../apps/product_info.rs)。实际更名涉及多个程序，不能只替换磁盘文件。 |

## 更名或迁移入口

以 `SpaceData.exe` 为例，用 `git grep -in -e 'SpaceData' -e 'space-data' -e 'space_data'` 同时查程序名、包名和内部标识。对照[变更记录](../CHANGELOG.md)的升级表，检查[资料迁移](../scripts/migration/README.md)、备份清单、历史数据只读导入、封存摘要、程序集版本、网页与历史文档。历史版本事实保留，现行资料统一用当前名称。

1. 确认变化的是显示名、编译目标、安装名还是目录。核对 [Cargo 目标](../apps/space-tome/Cargo.toml)、[安装识别](../crates/storage/install.rs)、[本体启动检查](../apps/space-tome/host/startup.rs)、[迁移后的恢复](../apps/space-data/devices/runtime.rs)。
2. 检查 [构建](../build.ps1)、[设备校验](../scripts/editions.py)、[打包](../scripts/pack.py)、[便携交付](../scripts/portable.py)和[首次使用及更新](../tests/first_run_station.py)、日用、迁移联测。保证更新时不会留下两个活动入口。
3. 经授权切换本机时核实实际开机快捷方式的目标、参数及工作目录，确认单实例、服务、统计保存和常用按键入口。区分程序打包、本机部署与多设备实测。备份现有程序和启动项，保留原 Profile。
