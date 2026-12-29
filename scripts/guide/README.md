# 生成《SpaceTome 是怎样运转的》

正文只改 [Markdown 原稿](../../docs/how-spacetome-works.md)。在仓库根目录执行以下命令，生成器只用 Python 标准库，默认写入 `.artifacts/guide/SpaceTome-工作原理.html`。独立检出无需安装日用程序，也不读取个人资料。

~~~powershell
python -B -X utf8 scripts/guide/build.py
python -B -X utf8 scripts/guide/build.py --check
~~~

输出到其他位置时，使用 `--output <文件路径>` 指定 HTML，再用相同参数加 `--check` 核对结果。先确认目标目录，生成时会覆盖指定的 HTML。

HTML 内嵌样式、脚本、图标和图表，可离线阅读。指向原稿与源码的相对链接按输出目录计算，换位置请重新生成。仓库只跟踪原稿、生成工具和合成示例。生成和检查都不会写入 PDF。

## 改动与验证

- [生成器](build.py)按原稿生成标题、版本、核对日期、章节和表格。它只处理本篇使用的 Markdown 写法。增改二级标题时同步 `CHAPTERS`，后台工作清单的分组标题对应 `TIMER_GROUPS`。表格内的链接指向仓库文件。
- [图解](illustrations.py)维护启动关系、操作示例、场景、开关和短间隔提示。增改模块时，同时核对原稿启动树与对应程序卡片。后台工作清单增加短于一秒的项目时补充 `SHORT_INTERVALS`，总行数自动统计。
- [页面模板](page.html)、[排版](guide.css)和[交互](guide.js)共同提供桌面、窄屏和无脚本阅读方式。新交互请同步[浏览器检查](check.cjs)中的预期。
- [图表](charts.py)读取[合成示例](example.json)。两组演示使用相同的十分钟活动量，第一组每 30 秒额外执行一次固定工作。每次为示例中的背景线程增加 10 毫秒和 3,000 万个 CPU 周期。线程时间已计入进程。逐分钟时间以毫秒记录，事件数以次计，连续两秒的周期数以千为单位。生成器和浏览器检查会核对两组数据与图例，见[读图方法](../../docs/how-spacetome-works.md#怎样比较常驻开销)。不要加入个人实测序列。

浏览器验收使用[网页工程](../../web/package.json)已有的 Playwright 和本机 Chrome。需要时以 `CHROME_PATH` 指定浏览器可执行文件。省略参数检查默认预览，也可传入使用 `--output` 生成的 HTML 路径。

~~~powershell
node scripts/guide/check.cjs
~~~

脚本在离线浏览器中检查链接、图表数值、筛选、开关、导航与不同宽度的排版。截图仅存于 `.artifacts/guide/screens/`。
