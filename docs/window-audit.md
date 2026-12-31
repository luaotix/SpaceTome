# 模块窗口打开与常驻审核

本表记录桌面版开发中的窗口行为。按[统一标准](design.md#打开与常驻)对照[模块清单](project-overview.md#模块与入口)、[命令目录](../apps/space-tome/commands.rs)、[唤出目标](../apps/space-tome/activation.rs)、窗口实现和测试。实际任务栏图标、出现时机及分组仍需实机核对。

**剪藏、调色和窗序采用临时与常驻两种状态。便笺和混音保留专门的操作方式。** 主面板、应用网络和操作表的差异仍保留在表内。同一窗口内的页面合并统计。

## 逐窗结果

| 窗口与入口 | 新打开时及点击外部 | Ctrl + D 和右上角按钮 | 还需调整或验证 |
| --- | --- | --- | --- |
| [剪藏](../apps/space-tome/clip/ui/window.rs) · 历史、文匣（空格＋F3）、表情、符号、颜文字 | 工具窗，点外部收起。菜单、编辑确认和拖放有保护 | [顶栏](../apps/space-tome/clip/ui/paint.rs)保留设置、常驻，编辑确认时禁用齿轮。常驻追加三键 | 常驻使用抽屉图标。核对不切换焦点时图标的出现时机，以及与本体、调色同时显示时的分组 |
| [主面板](../apps/space-tome/view/panel/launcher/window.rs) · Shift＋空格、概览、机况、统一设置 | 工具窗，点外部收起，切页共用状态 | 只暂停收起。[首页](../apps/space-tome/view/panel/launcher/draw.rs)用 S 进入设置，图钉替换搜索标志。[设置页](../apps/space-tome/view/panel/launcher/draw/preferences.rs)临时状态已有关闭 | 补可点的常驻按钮、任务栏切换和三键，搜索工具另行排布，设置页也遵循同一规则 |
| [混音](../apps/space-tome/view/panel/space_sound.rs) · 托盘右键、自定义唤出键 | 工具窗，点外部收起，拖动音量时保护操作 | Ctrl + D 只暂停收起，[标题](../apps/space-tome/view/panel/space_sound/paint.rs)显示图钉标记 | 保留托盘右键弹窗与原有关闭操作，不套用五键布局 |
| [应用网络](../apps/space-tome/view/panel/network.rs) · 自定义唤出键、任务栏读数左键 | 工具窗，点外部收起 | Ctrl + D、P 和窗口图钉可暂停收起。[右上角](../apps/space-tome/view/panel/network/paint.rs)始终有设置、图钉、关闭 | 关闭移到常驻状态，补最小化、最大化和任务栏切换。保留行内图钉的排序功能 |
| [操作表](../apps/space-tome/frame.rs) · 空格＋F1 | 无所有者的置顶标题栏窗口，未隐藏任务栏入口，点外部保留 | 无常驻切换，系统标题栏带关闭 | 改为临时打开，补两种状态和按钮，唤回时保留页签和滚动位置 |
| [便笺](../apps/space-notes/main.rs) · 空格＋F2 | 任务栏窗口，初始置顶。失焦时收起顶栏并保存草稿，正文仍在 | [顶栏](../apps/space-notes/toolbar.rs)有置顶、最小化。[图钉和 Ctrl + T](../apps/space-notes/actions.rs)控制置顶 | 保留置顶书写与对照阅读，不随外部点击收起正文 |
| [窗序](../apps/space-layout/ui.rs) · 空格＋F7 | 工具窗，失活收起。命名、编辑、选窗、试排、拖动、菜单、待确认和应用布局期间保护当前工作 | [齿轮](../apps/space-layout/ui/layout/page/chrome.rs)打开主题设置，图钉与常驻键共用[常驻命令](../apps/space-layout/actions.rs)，常驻后追加三键 | 核对常驻后被其他窗口覆盖、最小化唤回、完成布局后保留，以及取消常驻后再点外部收起 |
| [SpaceColor 调色](../apps/space-tome/view/picker/editor.rs) · 主面板直达、取色时按 E | 工具窗，点外部收起，唤回原页面 | [原生顶栏](../apps/space-tome/view/picker/editor/draw.rs)提供设置、常驻，常驻后追加三键，使用 C 图标 | 核对任务栏往返、原生输入焦点、缩放与取色返回 |

### 跨窗口操作

- 从应用网络点齿轮，会先隐藏应用网络并把原视图交给主面板。[返回](../apps/space-tome/view/panel/launcher/settings.rs)会恢复原视图。后续应检查常驻时进入设置、返回和直接关闭设置三条路径，避免两个窗口的图标或常驻状态互相替换。
- 主面板启动普通工具时[会判断是否常驻](../apps/space-tome/view/panel/launcher/actions.rs)。[屏幕取色](../apps/space-tome/view/picker.rs)还会向可见主面板发送关闭消息，经[收起流程](../apps/space-tome/view/panel/launcher/resume.rs)清除常驻。后续要区分为取样暂时让开画面和用户主动关闭，分别核对完成与取消后能否回到原窗口。

## 其余入口

按[本体分派](../apps/space-tome/host.rs)区分用户实际操作的对象，避免给同一窗口重复添加任务栏入口。

- **键控、键迹与机况。** 键控设置、运行状态、今日概览、机况页及机况设置随主面板。键控模式切换、键迹采集、[任务栏读数](../apps/space-monitor/display.rs)本身没有可切换的工作窗口。混音的声音活动、键迹详情、机况统计和流量历史进入迹录。
- **迹录与数据服务。** 空格＋F6 唤出[浏览器标签](../apps/space-tome/service/tabs.rs)，含写作等页面。任务栏和 Ctrl + D 由浏览器管理。SpaceData 在后台工作。若要让迹录也按上述方式临时打开，需要另行确定由谁承载窗口，不能直接收起用户的浏览器。
- **屏幕取色。** 快捷键先进入[取色网格](../crates/platform/picker/mod.rs)，它是一次性的全屏工具窗，鼠标点击用于取样，右键或 Esc 取消。转入调色后按上表审核。从调色发起取色再返回应保留原状态。
- **其他界面。** [清风关联](../apps/space-launchers/space_wind_link.rs)和[资料迁移](../apps/space-data/devices/window.rs)是单独启动的辅助工具，现用系统标题栏，没有模块唤出键。托盘菜单、通知、磨砂底层及附属对话框均不单列为快捷键模块窗口。

## 实现与验收依据

[公共收起逻辑](../apps/space-tome/popup.rs)登记主面板、剪藏、混音、应用网络和调色。[主面板、混音和应用网络](../apps/space-tome/view/panel.rs)一直使用工具窗样式。剪藏、调色和窗序共用 [taskbar_window](../crates/platform/window.rs)，可见时先隐藏，再切换样式并原位显示，不主动转移焦点。剪藏和调色分别设置窗口大小图标和[窗口级 AppUserModelID](https://learn.microsoft.com/en-us/windows/win32/shell/appids)，切换后重新登记外部点击。窗序由独立进程处理失活，激活时从同一安装的主窗口读取常驻键。

[剪藏实窗用例](../tests/clip_station.py)检查图标、长按、非置顶、失活保留和取消后收起。[调色实窗用例](../tests/launcher_station.py)检查窗口行为、色轮和原生输入，[转换测试](../apps/space-tome/view/picker/editor/color.rs)检查七种格式。以下统一验收项目适用于采用两种状态的窗口。

1. **首次打开。** 每个入口分别从关闭状态唤出，核对无任务栏图标、右上角仅两键。点桌面和其他应用都应一次收起，目标收到点击。加测窗口未取得前台、键盘切换应用和快速重开，旧消息不能关掉新窗口。
2. **常驻和取消。** 分别用图钉、默认键、改绑后的键切换，长按只切一次。核对任务栏图标和三个按钮同时出现，点击外部仍保留且可以被覆盖。最大化后取消常驻，核对还原、图标和三键立即消失，再点外部收起。
3. **任务栏往返。** 同时常驻两个模块，分别最小化，从任务栏和唤出键恢复，核对模块图标、窗口身份、页面和输入焦点。只关闭其中一个，检查无残留图标，另一个状态不变。重开恢复临时状态，托盘始终只有一个 S。
4. **操作现场。** 核对各行列出的特殊操作，覆盖菜单、输入法、拖放、未保存内容和取消关闭。检查窄窗、不同缩放下两组按钮的绘制与点击区域，隐藏的按钮不能响应点击。

按[测试指南](../tests/README.md)从 `./build.ps1 -TestPanel` 验证剪藏和调色，涉及窗序或读数入口时分别加 `-TestLayouts` 或 `-TestMonitor`。非交互窗口站用合成资料验证窗口状态和操作。**真实任务栏另验**，在有资源管理器的测试桌面观察图标是否当场增减、能否点回对应窗口，记录系统版本和任务栏合并设置。只检查样式位或窗口截图不能判定这项通过。
