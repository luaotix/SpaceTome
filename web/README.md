# 迹录前端

查主题与交互时先看[界面验收](../docs/design.md)。文字输入的月报和词频分别更新，分词、同步与显示故障见[每日词云](../docs/wordcloud.md)。

日用时由 `SpaceData.exe` 在本机提供网页，按空格＋F6 打开。使用、资料位置与备份见[迹录说明](../docs/jilu.md)。修改页面前可按[网页架构](src/ARCHITECTURE.md)定位栏目、来源和 Rust 接口。

## 构建与验证

以下命令都在项目根目录运行。整套工程按[构建说明](../README.md)准备环境，执行 `./build.ps1 -Test` 会先构建网页，再构建 Rust 程序并运行自动化，包括[隔离的 Rust 服务与 Chrome 联测](../tests/SpaceData/chrome.py)。该测试自行生成合成资料并启动服务。

只改网页时可单独执行下列步骤。需要 Node.js 24 或以上、pnpm 11 和 Python 3.11 或以上，浏览器测试另需本机 Google Chrome 和 QuickJS。QuickJS 不随 Git 检出，第二条命令只恢复网页渲染器并校验摘要，不需要安装 Rust 工具链。已用 `./build.ps1 -Setup` 准备好依赖时可跳过前两条。只跑构建和模型测试可以跳过第二条，后续补装 QuickJS 时要重新构建网页。

```powershell
pnpm.cmd --dir web install --frozen-lockfile --ignore-scripts
python -B scripts/runtime_inputs.py --fetch --web-only
pnpm.cmd --dir web run build
pnpm.cmd --dir web run test
pnpm.cmd --dir web run test:chrome
```

| [脚本](package.json) | 覆盖范围 |
| --- | --- |
| `build` | TypeScript 类型检查和 Vite 构建。[架构检查](tests/TestWebArchitecture.py)会读 `dist/Desktop/index.html`，改过源码后先重新构建。 |
| `test` | [测试入口](tests/run.mjs)依次运行模型测试、架构检查和增量对照。 |
| `test:chrome` | 默认用 [Node.js 模拟服务](tests/server.mjs)和合成数据，在随机回环端口验证页面、浏览历史、无脚本页、软件 WebGL 和禁用 WebGL 的回退。截图写入 `.artifacts/web-chrome/`。 |
| `test:performance` | 单独重跑 [三年合成数据增量对照](tests/incremental.mjs)。计时只覆盖评分计算，网络、数据库和页面绘制另计。 |

Chrome 联测通过 `--profile` 指定已启动的测试实例，仅接受 `.artifacts` 下的隔离路径。测试核对端口、进程和资料标识后会执行刷新。请勿使用日用资料。

[Vite 配置](vite.config.mjs)生成 `dist/Desktop/index.html` 和 `dist/Desktop/assets/`，另为服务端无脚本渲染生成 `dist/Desktop/Render/` 与 `dist/Desktop/src/`。[打包脚本](../scripts/pack.py)把开发试用版放在 `SpaceData.exe` 旁的 `web/`，安装交付时由[安装映射](../scripts/portable.py)单独放到 `Modules/Jilu/`。开发版缺少同目录网页时会向上查找 `web/dist/Desktop/index.html`。

## 使用与数据范围

主机版保留晨光、森屿、铜雾航纪、潮汐美术馆四种展示方式。后两种在支持 WebGL 时按需加载 Three.js，无法创建渲染器时继续提供静态展览和日期明细入口。关闭脚本会转到 `/saved`，可阅读已提交的概览、趋势、按键热图和评分。实时刷新、编辑、主题切换与三维交互需要浏览器脚本。


「数据来源」通过 `?device=` 同时限定首页、分栏、评分、词云和明细。切换时保留页面位置与观察日期，重新请求所选范围。只有全部设备视图可以提交写作记录。「日期与贡献」单独请求 `/api/activity/devices`，即使它暂时失败，页面仍可查询其他统计。[分设备计算口径](../docs/devices.md)。

首次打开或按 F5 会读取完整日摘要。当前页面再次同步时，浏览器按来源版本请求变化日，写作记录未改变时沿用已确认结果。键鼠明细与应用键位分开按范围读取。浏览器只在当前页面保留用于增量合并的快照，重新加载时从头核对。

快捷组合按实际触发功能计数。字母热度优先按当日 `triggerLetters` 中已用字母扣除，空对象表示当日没有需要扣除的字母。历史记录缺少此字段时沿用动作表估算。评分历史有缺日时保留日历间隔，校正键盘或动作后只重算当天及其后 30 天内的热度。写作更正不改变键位热度。

## 外部来源与独立副本

下表路径相对于当前资料根目录。日用版使用带安装标记的 `Profile`，试用版使用程序旁的 `Trial`，开发联测使用显式 `--profile` 指定的隔离目录。键鼠来自键迹 SpaceInput，快捷键来自键控 SpaceKeys，均由主程序提交汇总，接口里的 `keystats` 是沿用的来源名，无需另启 KeyStats。未配置外部来源时可继续查看已迁入的记录。复制 SQLite 文件时应使用一致的备份，避免漏掉 WAL 中已提交的事务。

| 操作 | 所用资料 | 行为 |
| --- | --- | --- |
| 打开交互页、按 F5 或点击「刷新」 | `Sources/WindInput/data/stats/YYYY-MM.toml` 和同目录的 `meta.toml` | 支持版本 1 月报。按内容摘要比较文件，保留修改日和历史日期。解析失败保留上次入库结果。 |
| 清风显示设置 | `Sources/WindInput/data/` 和 `Sources/WindInput/` 下的 `config.toml`、`schemas/*.schema.toml` | 后者优先，仅提取速度系数与方案名。缺少系数时速度留空。设置文件不进原件备份。 |
| 按 F5 或点击「刷新」 | 清风目录内的 `extension-data/daily-wordcloud/words.sqlite3` | 已关联清风的日用版检查待处理批次编号，有积压时先调用扩展分词。迹录只同步 `daily_words`，保留来源中整日缺失的历史。失败时使用原副本。试用版不会启动扩展。 |
| 屏蔽部分词库 | `Sources/WindInput/data/<方案>/dicts/*.dict.yaml` 及方案的用户词库 | 打开时列举，默认不选，勾选后仅在本机过滤词云与排行。已选词库不可用时隐藏词语。 |
| 读取词云 | `Data/SpaceData/WindInput/SpaceData.Words.db` | 独立 JLWC v1 副本，按截至指定日期的单日、近 7 天、近 30 天和全部历史查询。 |
| 点击「补充新应用图标」 | `Sources/Icons/<应用标识>.png` | 使用已记录的应用标识，去除首尾空白并转小写。例如 `editor.exe.png`。接受不超过 64 KiB、宽高均不超过 64 像素、8 位非隔行静态 PNG。已有图标保持不变，未找到时显示缩写。 |

清风月报和累计文件按 SHA-256 去重。每天保留各文件当日最后一次有效版本，最近七个自然日以外的日版本随刷新轮换。每份原件的当前版本与已入库日统计长期保留。词频和图标更新需要显式操作，普通 GET 仅读取已保存结果。

## 可选的本地来源配置

需要改用指定目录时，在资料根目录下使用 UTF-8 文件 `Config/SpaceData/Sources.json`。下例是虚构的本地路径。试用版只接受试用目录内的来源，开发版测试只读取对应隔离区内的来源。三个字段都可以省略，服务在下一次对应的刷新中读取新设置。[路径检查](../apps/space-data/paths.rs)对来源及图标映射都生效。

```json
{
  "windInputDir": "D:/Example/IME",
  "windInputInstallDir": "D:/Example/Program",
  "appIcons": {
    "editor.exe": "D:/Example/Editor/Editor.exe"
  }
}
```

- `windInputDir` 替代上表的 `Sources/WindInput`，指定统计月报、词频、可选词库和用户显示设置的根目录。`windInputInstallDir` 提供其 `data` 目录下的默认速度系数和方案名，优先级低于用户显示设置。两者只接受本地磁盘的绝对路径，不展开环境变量，不遍历网络共享或目录联接。
- 关闭的 SQLite 来源在禁止并发写入的只读句柄保护下打开，以免在来源目录生成 WAL 旁文件。活跃的 WAL 库须已具备日志和共享内存索引，读取期间 SQLite 使用正常的共享锁访问已提交记录。旁文件不完整、来源忙或格式无效时，保留之前的独立副本。
- `appIcons` 中的键对应已记录的应用标识，不区分大小写。只有点击“补充新应用图标”时，才为缺失应用查找显式 PNG 或映射的本地 EXE。PNG 优先。服务把 EXE 当作只读数据，提取首组图标资源，用 Win32 绘制成 32 像素 PNG。程序不会启动目标应用、加载其程序集或扫描当前进程。无法提取时仍显示名称缩写。

`./build.ps1 -Test` 包含[来源专项](../tests/SpaceData/sources.py)。该测试生成隔离来源并启动独立服务，覆盖来源更正、无效数据回滚、原件轮换、图标缓存、词云分期、词库失效和服务重启。

## 仅更新迹录

网页与数据接口保持兼容时，主机可以单独构建 `web/dist/Desktop/` 并运行上面的前端测试。交付完整目录，包括首页、哈希资源、无脚本渲染器和源文件。核对设备标识、保留旧版目录，将新目录整体切换到 `Modules/Jilu/` 后刷新页面。先保存浏览器里的写作草稿。旧版打开的标签页可能仍请求已更名的资源，更新后需重新载入。

页面刷新无需重启键迹、机况或 SpaceData。首页暂时缺失时返回 HTTP 503，补回后在同一地址重试。验证用 `./build.ps1 -TestMonitor` 的隔离窗口站，禁止移走正在使用的主机网页做故障测试。
