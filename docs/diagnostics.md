# Windows x64 离线排障

开启 `-Symbols` 后，一次链接生成同一版本的完整程序、精简程序和单独的调试信息。遇到问题时，先取得出错设备的实际程序或带异常记录的 Windows 转储，再使用对应的私有符号包。已有普通发布版没有本流程的配套符号，不能用重新编译的文件追溯其故障行。

## 构建与留存

开发机首次准备依赖时可用 `./build.ps1 -Setup -Symbols`。已有普通开发环境只需补取[独立工具的锁定依赖](../scripts/symbolize/Cargo.lock)。在 Development 用 PowerShell 7 运行以下命令，第一组只需准备一次。

~~~powershell
. ./env.ps1
cargo fetch --locked --manifest-path scripts/symbolize/Cargo.toml --target x86_64-pc-windows-gnu
~~~

~~~powershell
./build.ps1 -Symbols -Test -Package
~~~

[构建入口](../build.ps1)默认不启用符号。加上 `-Symbols` 后，Cargo 只读本机缓存。`-Symbols` 可与完整构建、回归、性能测试、打包和 Obsidian 联测组合。便笺、浏览器、迁移、钩子等单项入口仍面向普通构建。验证候选交付程序时使用上述完整命令。

| 文件 | 用途与保留范围 |
| --- | --- |
| `target/Desktop/diagnostic/` | 继承 release 优化的[诊断配置](../Cargo.toml)，启用完整调试信息。含工具与测试样本，属于编译缓存。 |
| `target/Desktop/stripped/` | [配对脚本](../scripts/symbols.py)从同一次链接结果生成精简副本。测试和打包均从这里取程序。这里的 `symbols.json` 仅供构建时核对。 |
| `.artifacts/symbols/*.symbols.zip` | 私有留存，每个设备各一份。内含 `manifest.json` 和每个交付模块的 `.dbg`，主机版覆盖七个程序及让位和外观共用的 DLL，使用 `rust-objcopy --only-keep-debug` 去掉重复的程序代码和资源。构建日志中的 `PASS paired stripped binaries` 会列出对应文件名、大小和 SHA-256。 |
| `.artifacts/packages/` | 原有试用包与更新包。没有附带调试文件、转储、配对清单或调试工具。 |

正式验收时，核对交付包里的实际 EXE、配对 DLL 与私有清单，另行留存符号 ZIP 和日志中的校验值。清单记录版本、设备、Git 提交、有无本地修改、主要 Rust 构建输入摘要、编译器，以及每个模块的 SHA-256、RSDS 标识、映像大小和对应调试文件的 SHA-256。源码副本缺少 Git 时，提交和修改状态为空。有未提交修改的构建需要额外保留实际源码。相同版本号、设备名甚至提交号都不能单独证明程序与符号匹配。

`-Finalize` 可清理两个设备的诊断编译缓存与精简副本，保留 `.artifacts/symbols/`。含转储、独立调试文件或 ZIP 的构建目录也会保留。私有符号可能带有本机源码路径，转储可能含运行中的文本和个人信息。只在可信本机分析，不要随普通发布包、工单或评审材料分发。

## 解析异常

在开发仓库运行，使用初次准备过的私有工具链。解析时会离线构建或复用[行号读取器](../scripts/symbolize/src/main.rs)。无需运行出错程序。下面的变量应指向已核验的私有符号 ZIP 和本地文件。

~~~powershell
. ./env.ps1
$symbols = Read-Host '对应的私有符号 ZIP 路径'
$dump = Read-Host '本地故障转储路径'
python -B scripts/symbols.py resolve $symbols --dump $dump
~~~

[转储读取](../scripts/debug_image.py)从 x64 的 [ExceptionStream](https://learn.microsoft.com/en-us/windows/win32/api/minidumpapiset/ns-minidumpapiset-minidump_exception_stream) 和 [ModuleListStream](https://learn.microsoft.com/en-us/windows/win32/api/minidumpapiset/ns-minidumpapiset-minidump_module) 取得异常指令、模块加载基址、映像大小与 CodeView RSDS。先按标识和映像大小匹配清单，再校验调试文件的 SHA-256 和内部标识。转储不包含可供重新计算原 EXE 哈希的全部文件字节。若还持有出错程序，可再用下面的命令核对原文件。

~~~powershell
$image = Read-Host '实际出错的 EXE 路径'
$rva = Read-Host '模块内故障偏移，十六进制请加 0x'
python -B scripts/symbols.py resolve $symbols --image $image --rva $rva
~~~

`--image` 要求 EXE 的完整文件哈希和 RSDS 都匹配。可在 `--rva` 后传多个偏移。若手头是绝对指令地址，需要先减去该进程中该模块的实际加载基址。输出为 JSON，`locations` 对应各个地址，`frames` 由内联位置向外列出函数、源文件、行号和列号。路径属于构建时的源树，需要按相应版本查看。优化后的多条指令可能共用同一行。

如另有同一次运行从 [RtlCaptureStackBackTrace](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-rtlcapturestackbacktrace) 得到的返回地址，可在 `--dump` 后追加 `--return-va` 和这些绝对地址。只传入该符号包覆盖的模块。x64 返回地址会减一以定位调用位置，异常指令地址保持原值。脚本不会从任意转储自动展开整条线程栈。缺少异常流、RSDS 或对应模块时停止，不猜测最接近的版本。系统 DLL、其他架构和 MSVC 的 PDB 需要相应的调试工具。

## 验证方式

每次符号构建都运行[隔离测试](../tests/diagnostics/check.py)。只读 Windows 资源加载器得到的便笺清单、图标组及各个图标。另用优化并剥离后的[独立测试 EXE](../tests/diagnostics/probe.rs)和[测试 DLL](../tests/diagnostics/bridge.rs)制造受控断点，由该进程自己的线程调用 [MiniDumpWriteDump](https://learn.microsoft.com/en-us/windows/win32/api/minidumpapiset/nf-minidumpapiset-minidumpwritedump)。分别核对真实异常指令、跨模块返回地址和内联位置。临时转储随测试目录释放。测试不调整 WER、不访问其他进程，也没有在正式程序中安装异常处理器。
