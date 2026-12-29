# SpaceTome 第三方许可清单

SpaceTome 自有代码采用 [GPL-3.0-only](LICENSE)，另见[链接例外与网站标志](EXCEPTIONS.md)。第三方材料保留原有版权和许可。

程序包的许可目录在 `Modules/Shared/licenses`。其中 `SpaceTome/SOURCE.txt` 给出对应提交的源码和构建说明链接，`SpaceTome/RUST-DEPENDENCIES.tsv` 逐项列出 Cargo 为目标平台解析的依赖、版本、上游许可表达式、许可目录、原包校验值和下载地址。清单包括构建工具和解析所需的可选包，并非每一项都会链接进程序。许可目录下同名文件夹保存各依赖的许可原文。

## 原生程序和数据

下表中的随包文件路径均相对于上述许可目录。源码中的说明和工具链清单直接链接到仓库文件。

| 组件及用途 | 许可 | 来源和随包声明 |
| --- | --- | --- |
| [QcClip](https://github.com/mosheng1/QcClip) 的剪藏采集、粘贴、临时窗口和选择器逻辑 | Apache-2.0 | 按模块移植并修改。两个固定提交和改动见 `QcClip/ORIGIN.md`、`QcClip/PICKER.md`，许可见 `QcClip/LICENSE` |
| [Twemoji 17.0.3](https://github.com/jdecked/twemoji/tree/v17.0.3) | CC BY 4.0 | Twitter、Jason Sofonia、Justine De Caires 等贡献者。SVG 转为 48 × 48 WebP 图块并建立索引，见 `QcClip/TWEMOJI-LICENSE.txt` 和 `QcClip/PICKER.md` |
| Unicode 17.0、Emoji 17.0、CLDR 47 | Unicode-3.0 | © Unicode, Inc. 字符分类与中文标注转换为 TSV，见 `QcClip/UNICODE-LICENSE.txt` |
| [JFLib 0.2.2](https://github.com/JFLibrary/JFLib/blob/61fa5c0aabc9e193f12676f84ac3d5b935fa57e1/lib/plat/win_screen.rs) 屏幕取色 | MIT | 改动见[移植说明](crates/platform/picker/README.md)，随包附 `JFLib-MIT.txt` |
| [SQLite 3.53.4](https://www.sqlite.org/releaselog/3_53_4.html) | 公有领域 | [SourceGear.sqlite3](https://www.nuget.org/packages/SourceGear.sqlite3/3.53.4) 的 x64 DLL，见 `sourcegear.sqlite3-LICENSE.txt` 和同名 nuspec |
| [Zstandard 1.6.0](https://packages.msys2.org/packages/mingw-w64-x86_64-zstd) | BSD-3-Clause | MSYS2 的 MinGW 静态库，见 `Zstandard.txt`。[上游源码清单](scripts/source-inputs.json)中的 MSYS2 源码归档含构建配方和补丁 |
| [WebView2 SDK 1.0.2210.55](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.2210.55) | 微软 BSD 三条款 | 仅分发 x64 加载器，见 `WebView2-LICENSE.txt` 和 `WebView2-NOTICE.txt`。Rust 绑定另列入依赖表 |
| Rust 标准库及 GNU 工具链运行库 | 各自许可 | 见 `rust/COPYRIGHT-library.html`、`rust/licenses`、`rust/COPYING3` 及 `rust/COPYING.RUNTIME`。工具链版本见[工具链清单](scripts/sdk.json) |

执行 `./build.ps1 -Setup` 或显式运行[环境准备脚本](scripts/runtime_inputs.py)的 `--fetch` 命令时，脚本会按锁定版本补齐缺失或校验不符的 SQLite、WebView2 加载器和 QuickJS。加上 `--web-only` 可单独准备 QuickJS。脚本校验上游包和实际分发文件的 SHA-256，源码树不附带这些可执行文件。

Windows 组件、WebView2 Runtime、NVIDIA NVML、Core Temp 和 Everything 由本机提供，程序包不附带这些外部程序或驱动。链接例外仅限 [EXCEPTIONS.md](EXCEPTIONS.md) 指定的两项。

## 迹录、调色和静态摘要

下面的路径以程序包的 `Modules/Jilu` 为起点。

| 组件 | 许可 | 声明位置 |
| --- | --- | --- |
| [Chart.js 4.5.1](https://github.com/chartjs/Chart.js/tree/v4.5.1) 和 @kurkle/color 0.3.2 | MIT | `assets/Chart.js-LICENSE.md` |
| [Three.js r180](https://github.com/mrdoob/three.js/tree/r180) | MIT | `assets/Three.js-LICENSE.txt` |
| [wordcloud2.js](https://github.com/timdream/wordcloud2.js) | MIT | `assets/wordcloud2-LICENSE.txt` |
| KeyStats 键盘统计界面，pipizhu | MIT | `assets/KeyStats-LICENSE.txt` |
| [iro.js 5.5.2](https://github.com/jaames/iro.js/tree/9f0ae6c8dc22fd819885731966357f06fa0b4943)、@irojs/iro-core 1.2.1 | MPL-2.0 | 未修改的浏览器文件，见 `color/iro-LICENSE.txt`、`color/NOTICE.txt`。iro-core 上游原包的 JS 映射文件含 TypeScript 原文 |
| Preact 10.0.0 | MIT | `color/NOTICE.txt` |
| [chroma.js 3.3.0](https://github.com/gka/chroma.js/tree/5f7e0bce31729f2134b5ffb734ac6a1d13f894e0) | BSD-3-Clause | `color/chroma-LICENSE.txt`，含 ColorBrewer 和 X11 声明 |
| chinese-colors、chinacolor、NipponColors.jl 的色名和色值 | MIT | 三份固定版本数据的作者、链接与许可见 `color/NOTICE.txt` |
| [QuickJS-NG 0.18.0](https://github.com/quickjs-ng/quickjs/releases/tag/v0.18.0) | MIT | 独立运行的 x86 解释器，见 `Render/QuickJS-LICENSE.txt` |
| [LinkeDOM 0.18.12](https://github.com/WebReflection/linkedom/tree/v0.18.12) 和内嵌依赖 | ISC、MIT 等 | `Render/LinkeDOM-LICENSE.txt` 和逐项列出的 `Render/LinkeDOM-dependencies-LICENSE.txt` |

发布页的 GitHub 源码归档保留本项目的移植代码、绘图脚本、构建脚本和锁文件。外部源码和表情目录输入的下载地址与 SHA-256 见 [scripts/source-inputs.json](scripts/source-inputs.json)。详细步骤见[源码获取与构建说明](docs/development.md#对应源码交付)。@kurkle/color 的原始 JS 位于其源码映射的 `sourcesContent`。
