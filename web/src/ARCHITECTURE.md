# 迹录网页架构

[桌面工具架构与改动入口](../../docs/architecture.md) · [构建与测试](../README.md) · [Rust 服务入口](../../apps/space-data/main.rs) · [Axum 路由](../../apps/space-data/api.rs) · [快照查询](../../apps/space-data/queries.rs)

## 从栏目找数据

SpaceData 通过 Axum 在本机回环地址提供网页和 HTTP 接口。[main.ts](main.ts) 先发出首轮请求，再异步加载 [app.js](app.js)。主机版还会加载展览入口。`app.js` 中的 `mounts` 创建各栏目视图，`refreshSources` 处理后续刷新，`applySource` 接收键鼠和清风的分批结果。

| 页面与入口 | 快照来源 | 需要联查的代码 |
| --- | --- | --- |
| [活动总览](overview/overview-view.js) `home` | 概况与评分使用四项快照，数据展示另查声音活动和机况 | [总览模型](overview/overview-model.js)、[评分模型](score/activity-score-model.js)和[顶栏](shared/header-telemetry.js)使用同一份快照。 |
| [键盘活动](keyboard/keyboard-overview.js) `keyboard` | `keystats` | 键鼠与应用统计沿用这个来源名。日用计数来自主程序提交的[汇总批次](../../apps/space-data/facts.rs)。[明细加载](keyboard/keyboard-details.js)按所选范围和应用补取。 |
| [空格与快捷键](space/space-view.js) `space` | `space` 和 `keystats` | 常规快捷键来自 `space`，Fn2 媒体键取自键鼠日记录。已打开的空格页由 `applySource` 的键鼠分支一并更新。 |
| [文字输入](text/text-view.js) `text` | `windinput` 和键鼠小时分布 | [清风月报](../../apps/space-data/wind.rs)与[词频副本](../../apps/space-data/words.rs)分开同步。总览和文字输入共用[词云](text/text-words.js)。 |
| [声音活动](sound/view.js) `sound` | 本机 `/api/activity/sound` | 按需加载。页面从 sampleSeconds 和 mergeSeconds 读取规则，可见时随采样周期每 10 秒更新，往日档案每分钟复查，切页取消请求。档案响应的 first 和 firstSecond 表示本机首次观测日期和当天秒数，常规刷新继续沿用。[时段模型](sound/model.js)合并重叠区间并按小时切分。记录设置使用同一路径 POST。 |
| [写作记录](writing/writing-view.js) `writing` | `writing` | [编辑器](writing/writing-editor.js)将日记录和周报都提交至 `POST /api/writing/day`，周报带 `kind: "week"`。[保存逻辑](../../apps/space-data/writing.rs)核对 `expected`，冲突返回 HTTP 409。 |
| [机况](monitor/view.js) `monitor` | 本机监控日表、分时汇总及同日活动 | 主机独立明细入口 `#monitor-overview`，不需要新增展厅。按需读取 [本机接口](../../apps/space-data/monitor/report.rs)。日历和列表共用[统计模型](monitor/model.js)。 |

## 机况刷新

总览目录的「数据展示」指向 #activity-storage。来源卡和[数据管理](overview/inventory.js)默认可见，主库构成默认展开，预览和备份变化按需展开。来源总数由当前可见卡片计算。进入视口附近时并行请求空间、机况及声音状态（archive=0），离开总览后取消，手动刷新或返回重新读取。通过 `/api/activity/inventory` 查询本机空间与备份快照。只有点选分类时才获取预览，手动导出时取同列数据。CSV 防止文本被解释为公式，JSON 保持原值。内存快照不传入浏览器。

总览中的机况卡请求[监控归集状态](monitor/storage.js)。首次接管使用修订号 1，检查状态时从该版本之后获取变更，避免重复接收整份历史。监控保持本机独立统计，未参与原有活动评分。

进入该页后从 `/api/activity/monitor` 读取日期列表、所选日 24 小时汇总和本机输入数。后续用 `since` 只补变化的日总量，所选日分时仍完整返回。页面可见时每 16 秒刷新，换页或换日期取消旧请求。[应用流量](monitor/applications.js)可从原生窗口直达 `#monitor-apps`，接近视口再请求 `/api/activity/monitor/apps`。日期范围最多 366 天，单日按小时返回，周和月按日返回。季度与年指定 `bucket=month`，由服务按月汇总，减少本机回环流量。[应用模型](monitor/app-model.js)补齐时间刻度，分列应用和代理来源。仅在可见范围、日期或数据版本变化时重新读取。进入[按天对照](monitor/comparison.js)区域才读取 `/api/activity/monitor/compare`，仅用已结束日期中双方都有数值的本机记录。手动刷新会失效对照缓存。来源筛选到外来设备时不显示主机数据。浏览器只记视图偏好。机况设置由 SpaceTome 直接唤起，网页不提供原生窗口控制接口。

## 一次刷新怎么完成

1. [core/api.ts](core/api.ts) 的 `begin` 请求 `POST /api/activity/refresh`。服务启动清风月报采集，请求输入侧提交待入账的汇总，再返回本机的空格与写作数据。即使提交未获确认，页面也能读取已入账的记录。
2. 本机请求完成后，浏览器并行请求 `GET /api/activity/source/keystats` 和 `GET /api/activity/source/windinput`。清风接口等待月报采集完成，键鼠结果可以先显示。键鼠明细另走 `/api/activity/keyboard/detail/` 或 `/api/activity/keyboard/app/` 下的日期范围路径。
3. [core/store.ts](core/store.ts) 负责合并和选择版本。`app.js` 持有当前快照、更新相应视图，再由 `publishSnapshot` 和 [SOURCE_UPDATED 事件](shared/events.js)把当前结果交给展览等使用者。[浏览器存储](shared/storage.js)保存显示偏好、会话选择与未提交草稿，刷新所用的统计快照只在页面内存中保留。
4. 按 F5 或点击页面「刷新」还会单独请求 `POST /api/words/refresh`。日用版有待处理批次时调用已关联的清风扩展，随后同步词频。轮询结束后检查 `segmentationFailed` 和 `failed`，分别提示分词或同步失败。新开页面查看词云时读取上次保存的副本。补图标由 `POST /api/activity/icons` 单独触发，[图标同步](../../apps/space-data/icons.rs)只补缺项。

输入线程每 5 秒尝试提交已有汇总。页面在打开或刷新时请求新快照，服务另有定期备份。顶栏显示本机数据的实际刷新时间。设备间通过手动传递文件更新，页面没有跨设备同步定时器。

### 设备来源与筛选

- [设备筛选与明细](shared/devices.js)读取 `/api/activity/devices`。[区间模型](shared/source-model.js)遇到空白日期或来源变化即分段，合计和待确认分开显示。选中来源时使用 `?device=设备编号`，后续请求和打印保持当前范围。单个设备视图只读，写作请在全部设备视图保存。
- [设备查询](../../apps/space-data/devices/view.rs)统一处理活动快照、按日与应用明细、词频和来源，按[合并规则](../../apps/space-data/devices/combine.rs)选择有效贡献。互换数据格式为 1，独立于网页快照与库结构。接收、处理冲突及撤销时更新读取版本，页面按需要重取快照。
- [键盘显示口径](shared/device-profile.js)按本机设置处理特殊键。只有本机可使用导入的双空格配列，混合来源和其他设备使用标准 108 键。切换热图配列不会重写历史。

### 版本和日期

网页快照格式为 `version: 2`，主库结构为 `schemaVersion: 4`。两者都与增量同步使用的 `revision` 分开。首次加载读取完整日摘要，之后按来源分别核对版本。

- 本机刷新传 `space` 和 `writing` 的已知版本。空格的 `days` 可以只返回变化日，`actions` 始终是完整汇总。写作未变化时响应可省略该来源。保存与刷新交错时，`selectWriting` 保留较新的已提交结果。
- 键鼠和清风分别用 `since` 请求变化日。只有明确声明 `delta` 的结果才与历史日期合并，其他结果替换该来源的全部日记录。键鼠明细还须与摘要版本一致，避免把旧请求显示在新选择中。
- [日期工具](shared/dates.js)按本地自然日确定今天，接口使用 `YYYY-MM-DD`。评分的[日索引](score/rolling.ts)按日版本比对，兼容没有日版本的旧快照。校正键鼠或组合后，只重算该日及随后 30 个自然日内已有记录的热度。写作更正单独进入评分。
- 快捷键功能按动作编号统计，字母热度按 `space.days[].triggerLetters` 中实际消耗的字母扣除。`{}` 表示已知为零，缺少字段的历史记录才按[动作目录](../../crates/core/shortcut-actions.json)估算。

## 浏览器和无脚本页

[Vite 构建脚本](../vite.config.mjs)按[页面模板](stats-template.html)中的顺序合并样式，写入主题首屏配置和剔除 `runtime` 的动作目录。页面骨架不含个人统计。浏览器通过 `/` 取得入口页，通过 `/assets/` 加载本地资源。

关闭脚本后，浏览器跳转到 `/saved`。服务端的 `saved` 函数读取已提交的摘要，交给 [QuickJS 渲染入口](../Render/home.mjs)生成只读页面。它复用总览、评分、顶栏和键盘热图模块，依赖文件位于构建目录的 `Render/` 和 `src/`。修改这些模块时，调用尺寸监听等浏览器接口前先检查运行环境是否支持。

QuickJS-NG v0.18.0 使用 Windows x86 发行文件 `qjs-windows-x86.exe`，SHA-256 为 `79aa85a8208596dc04333e99726c254d43b9e814803f2100ea593341f2c95b0e`。DOM 实现取自 linkedom 0.18.12 的 `worker.js`，在项目中命名为 `linkedom.mjs`。[QuickJS 发行包](https://github.com/quickjs-ng/quickjs/releases/tag/v0.18.0) · [linkedom 源码](https://github.com/WebReflection/linkedom/tree/v0.18.12) · [QuickJS 许可](../Render/QuickJS-LICENSE.txt) · [linkedom 许可](../Render/LinkeDOM-LICENSE.txt) · [依赖许可](../Render/LinkeDOM-dependencies-LICENSE.txt)

## 页面、样式与主题

| 维护范围 | 实际入口 | 约定 |
| --- | --- | --- |
| 页面与栏目 | [模板](stats-template.html)、[装配](app.js)、各栏目模型与视图 | 维护数据计算、日期、范围和无障碍状态。业务代码避免判断具体主题或写死配色。 |
| 公共样式 | [基础变量](styles/base.css)、[通用布局](stats.css)、[视觉调整](styles/visual-polish.css) | 统一字号、间距、圆角和布局，保留各栏目功能入口。 |
| 栏目样式 | [热图](keystats-heatmap.css)、[键鼠](keystats-view.css)、[文字](text-view.css)、[写作](writing-view.css)、[评分](score/score-card.css) | 仅调整本栏目的布局，主题色从变量读取。 |
| 主题与展览 | [主题清单](themes/registry.js)、各主题的 `theme.css`、[装饰入口](decorations/index.js) | 维护色板、材质、展览和主题特有的交互，统计口径仍由各栏目共享。 |

### 字号

[基础样式](styles/base.css)定义以下七档常规字号和三档特殊字号。

#### 七档常规字号

| 变量名 | 建议值 | 职责与适用范围 |
| --- | --- | --- |
| `--text-caption` | `12px` | 常规中文的最小字号，用于次级说明、图注、表头、同比基准和坐标轴刻度 |
| `--text-label` | `13px` | 控件文字、按钮、导航项、表单标签、紧凑列表项 |
| `--text-body` | `14px` | 正文、表格数据、常规读数、说明段落 |
| `--text-title-sm` | `16px` | 卡片小标题、子图标题、二级强调读数 |
| `--text-title-md` | `20px` | 章节标题（`h2` / `h3`） |
| `--text-title-lg` | `clamp(26px, 2.5vw, 34px)` | 页面主标题（`h1`） |
| `--text-metric` | `clamp(30px, 3vw, 40px)` | 核心指标的大号数字 |

#### 三档特殊字号

以下字号只用于局部标记或特大展示。

| 变量名 | 建议值 | 职责与适用范围 |
| --- | --- | --- |
| `--text-micro` | `11px` | 仅用于键帽角标、全大写英文眉题和紧凑状态标记，禁止用于中文长句 |
| `--text-hero` | `clamp(46px, 4.8vw, 60px)` | 评分卡主分值、单卡特大读数 |
| `--text-display` | `clamp(64px, 6vw, 80px)` | 徽章字母评级和背景装饰水印字 |

### CSS 层序与语义变量

`styles/base.css` 声明全局级联顺序。

```css
@layer base, shell, components, domain, theme;
```

下列六组变量分布在公共样式和各主题的 `theme.css` 中。`styles/base.css` 提供公共默认值和旧变量别名。[架构检查](../tests/TestWebArchitecture.py)要求全部主题提供通用变量，对深色主题和带展览的主题还会核对评分与花章配色。

1. **表面层级**　`--bg-canvas`、`--bg-surface`、`--bg-inset`、`--bg-elevated`、`--bg-hover`、`--bg-glass`
2. **墨色层级**　`--ink-primary`、`--ink-secondary`、`--ink-muted`、`--ink-inverse`
3. **边界与焦点**　`--border-subtle`、`--border-strong`、`--focus-ring`、`--shadow-card`、`--shadow-popover`
4. **语义与数据**　`--accent`、`--accent-soft`、`--accent-ink`、`--left`、`--left-soft`、`--left-ink`、`--right`、`--right-soft`、`--right-ink`、`--status-ok`、`--status-warn`、`--status-error`、`--chart-1`..`--chart-10`、`--chart-grid`、`--chart-neutral`、`--category-english`、`--tooltip-bg`、`--tooltip-ink`
5. **评分与花章**　`--fs-keys`、`--fs-writing`、`--fs-copper`、`--fs-ink`、`--fs-muted`、`--fs-title`、`--fs-edge`、`--fs-paper`、`--fs-base-paper`、`--fs-paper-shade`、`--fs-medal-face-bg`、`--fs-plate-paper-light`、`--fs-plate-paper-dark`、`--fs-plate-rim`、`--fs-plate-ink` 等
6. **字体与形制**　`--font-ui`、`--font-display`、`--font-num`、`--font-mono`、`--radius-control`、`--radius-card`、`--radius-panel`

森屿的色板、纸面、栏目识别色和图表参数集中在 `themes/forest/theme.css`。公共样式加载后，`details.css` 处理页边、目录、控件和总览，`score.css` 处理打字机和评分，`hardware.css` 处理键鼠和组合，`reading.css` 处理文字、词云和写作。数据集用 `chartToken` 指向具体的语义颜色，没有指定时沿用原主色和次色。手形五金、花章和词云从各自容器上取色。

森屿的浮动目录沿用晨光共用的圆角卡片尺寸、横排文字和进度点，保留松绿色及原有投影。经典图标的变量仅设在收起时的入口按钮上，展开目录与正文仍用森屿的书房图标。小窗口下允许卡片浮在内容上方，可拖动或切换停靠侧。

### 主题注册与首屏着色

[主题清单](themes/registry.js)导出 `DEFAULT_THEME_ID`、`THEMES`、`THEME_BY_ID`、`getTheme(id)`、`hasTheme(id)` 和 `themeScheme(id)`。首屏脚本在加载样式前将主题 ID 写入根节点的 `data-theme`，将明暗模式写入 `data-scheme`。键位配色来自注册项的 `heatmap`。

[shared/theme.js](shared/theme.js) 导出 `StatsTheme`。通过 `name`、`scheme`、`isLight` 和 `list` 查询主题，使用 `color()`、`palette()`、`categories()` 和 `getChartTokens()` 获取图表颜色与样式。[图表组件](shared/chart.ts)管理同一画布上图表实例的更新和释放。

### 展览与导航

[展览加载器](themes/exhibit-loader.ts)根据注册项 `exhibit` 按需载入模块。`exhibitHost` 指向宿主，`exhibitTitles` 可为五个栏目指定不同标题。加载器按入口缓存实例，换展时先调用旧实例的 `leave()`，只有当前请求能调用 `enter()`。载入失败时恢复本栏目明细。

[共享导航](shared/navigation.js)以 `#<栏目>-exhibit` 定位展览，原统计锚点定位明细。按日跳转把日期写入当前浏览历史，刷新和前进后退时恢复选择。跨厅步行通过 `NAVIGATE` 的 `replace: true` 更新位置，保留画布焦点。[铜雾航纪](themes/steampunk/observatory.js)的五幕共用画布，静态仪器与实时场景使用相同的读数和键位坐标。

[潮汐美术馆](themes/tide/museum.js) 的站位与碰撞由 [floor.js](themes/tide/floor.js) 定义，楼层标记区分桥面与桥下的同一水平坐标。`history.state.tideVisit` 保存每条历史的参观状态，`jilu.tideVisit` 作为当前标签页回馆的后备。按日模型 [model.js](themes/tide/model.js) 只读页面快照。Three.js 场景按需导入，按同一坐标系制作建筑、玻璃鲸和四厅作品，启动时预热材质，离场释放渲染资源。无 WebGL 时五张本地 WebP 只作示意，展签仍从按日模型取数。

## 验证入口

[架构检查](../tests/TestWebArchitecture.py)检查主题注册、样式变量、首屏着色和指定模块的依赖约定。[Chrome 场景](../tests/chrome.mjs)覆盖主题、展览、明细、浏览历史和无脚本渲染。[增量对照](../tests/incremental.mjs)验证评分、触发字母、日期合并和写作版本选择。涉及 HTTP 行为时同时看 [Rust 接口测试](../../tests/SpaceData/navigation.py)和[实际服务联测](../../tests/SpaceData/chrome.py)。
