# Rust 桌面工具架构与改动入口

首次接手见[模块关系](project-overview.md)，按任务定位见[修改影响表](change-guide.md)。[决策记录](decisions.md)区分当前实现和历史提案。后台工作的取舍和验证依据见[常驻设计与取舍](resident-design.md)。

从 [main.rs](../apps/space-tome/main.rs) 进入 [host.rs](../apps/space-tome/host.rs) 的 `run`，先看启动模式，再看 `Host::listen` 如何接收消息，`Host::route_message` 如何区分已处理、转交窗口和退出。主程序、便笺、窗序各用独立的 Cargo 包。[SpaceData](../apps/space-data/Cargo.toml) 和 [SpaceMonitor](../apps/space-monitor/Cargo.toml) 各自独立构建，共用[版本和 DPI 资源生成器](../apps/monitor_resources.rs)。两个辅助工具都在 [space-launchers](../apps/space-launchers/Cargo.toml) 中。

日用程序的位置由 [install.rs](../crates/storage/install.rs) 统一解析。模块通过当前可执行文件反推安装根目录，本体位于根目录，其余伙伴程序按 `Modules/模块名/程序.exe` 查找。程序路径与启动时的工作目录无关。安装包的文件列表由 [portable.py](../scripts/portable.py) 生成，通过[日用联测](../tests/daily_station.py)与[迁移联测](../tests/transfer_station.py)检查。

## 本体和命令

[SpaceTome](../apps/space-tome/main.rs) 负责生命周期、单一托盘、主面板与命令执行。[命令目录](../apps/space-tome/commands.rs)为同一个操作提供固定编号、主面板 ID、名称和检索词。主面板的快捷首页、概览和设置视图共享同一顶层窗口。全局键、托盘和已固定的项目都可以直接调用相应操作。

[快捷键策略](../apps/space-tome/shortcuts.rs)处理默认值、系统热键申请、作用范围和冲突提示。[设置编辑器](../apps/space-tome/view/panel/launcher/shortcuts.rs)负责录入和保存。已注册组合在交换时复用，替换失败就保留原有分配。外部配置已变更但重载失败时，阻止旧配置写回，并保留失败原因直到下一次成功重载。普通系统热键被占用时，重载会记录不可用的组合，保存时才拒绝有冲突的改键。Ctrl、Alt、Shift 等普通组合由本体接收，空格与功能键的组合由键控识别。两种方式使用同一组逻辑动作编号，历史计数无需改号。空格＋F3 沿用旧短语动作编号，进入剪藏的文匣。[剪藏键位](../apps/space-tome/clip/settings.rs)与本体全局组合互查冲突。

主程序按键控和键迹各自的状态决定是否需要输入线程。在只开键迹时，记录物理输入并更新修饰键状态，原样放行所有按键。两者都关时停止监听，系统热键和托盘入口仍然运行。系统休眠、重载或资料工具重启本体时，分别保留两个模块的状态。

## Cargo 工作区

`space-core`、`space-theme`、`space-protocol`、`space-monitor-core` 和 `space-storage` 全库由编译器禁止 `unsafe`。`space-layout-core` 的 [model.rs](../crates/layout-core/model.rs) 也有这项限制，窗口操作仍有 Windows 适配。[根清单](../Cargo.toml)统一声明版本和依赖。各应用仅引用需要的库，应用之间通过进程通信。[依赖检查](../tests/workspace.py)逐包运行 `cargo tree`，包含测试和构建依赖。

| 共享库 | 职责与边界 |
| --- | --- |
| [space-keys](../crates/keys/lib.rs) | 键控的 Windows 输出、选区查询与成对标点处理，供本体调用。主程序包为 [space-tome](../apps/space-tome/Cargo.toml)。 |
| [space-core](../crates/core/lib.rs) | 快捷键状态机、按日聚合、批次模型、严格 JSON 解析。开启 `jilu` 后还包含[设备、记录和迁移文件校验](../crates/core/jilu.rs)。输入日期、单调时钟和时区由外部提供。 |
| [space-protocol](../crates/protocol/lib.rs) | 管道命名、长度约束、确认字节和[窗口协议](../crates/protocol/window.rs)。和核心库一样，可以脱离 Win32、Tokio 与 SQLite 做单元测试。 |
| [space-platform](../crates/platform/lib.rs) | 进程句柄、窗口类、[悬浮提示](../crates/platform/hint.rs)、GDI 和 GDI+ 资源、剪贴板、COM 接口，另负责文件与目录检查、系统随机数、时钟、窗口站识别、管道身份核验和文件夹选择。只依赖 windows-sys。 |
| [space-theme](../crates/theme/lib.rs) | 主题和模块登记、语义颜色与外观策略解析。本体启用 [artwork](../crates/theme/panorama.rs)，按需解码首页插画，主题预览共用取景规则。原生面板使用[极光](../crates/platform/gdi/light.rs)或[雾带](../crates/platform/gdi/mist.rs)。主题声明可用的动态区域，全局强度与各模块最终外观共同决定启用范围。[首页光影](../crates/theme/panorama/radiance.rs)沿用原画取景，[原生绘制](../crates/platform/gdi/motion.rs)缓存光影范围、底图和被控件遮挡的像素，按窗口管理计时器。窗口显示时从零计时。底边细纹使用稀疏像素，[极光](../crates/theme/panorama/surge.rs)和[雾湖](../crates/theme/panorama/lake.rs)共用波形表，按图分别记忆开场顺序。雾湖在活跃期每 50 毫秒更新，间歇降至每 125 毫秒。[飞鸟与涟漪](../crates/theme/panorama/lake/visitors.rs)只重算各自覆盖的小块区域。局部重绘沿用上次显示的时刻，隐藏时停表。取色网页通过合成层改变两处光影的透明度或位置。[配置与通知](../crates/storage/theme.rs)独立于启动器历史，窗口和菜单在[工作区检查](../tests/boundaries/themes.rs)中登记归属及适配入口。 |
| [space-storage](../crates/storage/lib.rs) | 安装路径与资料身份、测试隔离和待交付文件。队列只接受确认函数，收到确认后仍核对文件字节才删除。 |
| [space-transport](../crates/transport/lib.rs) | 供本体、SpaceData 与 SpaceMonitor 使用的 Tokio 管道适配，负责连接、收发、时限和确认。便笺、布局和辅助入口不依赖它。 |
| [space-layout-core](../crates/layout-core/lib.rs) | 本体与窗序共用的布局配置、窗口匹配、可见边框和工作区计算。 |
| [space-monitor-core](../crates/monitor-core/lib.rs) | [机况设置和显示快照](../crates/monitor-core/config.rs)、[读数、按小时汇总和父子进程协议](../crates/monitor-core/book.rs)。可脱离 Win32、Tokio 和数据库验证。 |
| [space-monitor-win](../crates/monitor-win/mod.rs) | 仅由 SpaceMonitor 使用，负责按钮几何、传感器、任务栏布局和外观连接。 |

快捷键动作目录由[核心库构建脚本](../crates/core/build.rs)生成绑定。便笺的图标和清单仅由[便笺构建脚本](../apps/space-notes/build.rs)链接。SQLite、HTTP 服务和实际事务由 SpaceData 管理。用 `. ./env.ps1` 加载本机工具链后，可以运行 `cargo tree -p space-notes --locked --offline` 核对单个包，也可以运行 `python -B tests/workspace.py --incremental` 在独立副本依次改动便笺源码和资源，检查其他程序是否复用构建结果。

布局主窗口创建时用 `SpaceLayout.Window.Mode` 区分独立示例和桌面模式，销毁时移除。主程序的 F7 和桌面模式重复启动时，按窗口类、模式属性与可执行文件路径查找，窗口标题可以改变。独立示例重复启动时只检查单实例锁，保留现有示例窗口。便笺的翻页和透明度请求、迁移工具发送的命令及停止时限也使用共享协议。

[可选的离线诊断工具](diagnostics.md)单独使用 `scripts/symbolize/Cargo.toml` 与自己的锁文件。它解析开发者留存的调试文件。产品入口的依赖树和普通安装包均不包含它。符号构建将精简程序交给与普通构建相同的设备校验、隔离回归和打包流程。

## Win32 资源与接口

界面的输入、动作、状态、布局和绘制分工见[原生界面工程约定](native-ui.md)。[剪藏样板](native-ui.md#剪藏样板)给出实际维护入口。窗口创建和主题适配沿用[窗口登记检查](../tests/boundaries/themes.rs)。

- [进程与互斥锁](../crates/platform/process.rs)使用标准库的 `OwnedHandle`。迁移先核对进程路径，再用同一个句柄等待退出并检查退出码。[监听句柄](../crates/platform/hooks.rs)由安装线程持有。卸载结果不明确时保留原句柄，避免重复安装。
- [窗口类](../crates/platform/window.rs)注册成功后才移交背景画刷。控件借用的字体要保留到控件销毁或换上新字体。[GDI](../crates/platform/gdi.rs) 区分窗口 DC、绘制会话和内存 DC。位图退出选中状态后才能释放。[GDI+](../crates/platform/gdiplus.rs) 管理绘图会话、画笔、画刷和路径，图形内容由便笺决定。
- [剪贴板](../crates/platform/clipboard.rs)管理打开、锁定、复制和移交。只有 `SetClipboardData` 成功才移交所有权。[选区事务](../crates/keys/pairs/clipboard.rs)负责轮询、检查写入者与序号、保留其他程序新写入的内容。便笺只读粘贴数据。
- [COM](../crates/platform/com.rs) 管理当前线程的初始化和接口引用。离线依赖使用 `windows-sys` 提供的 `VARIANT`，未提供的接口在平台库内按 SDK 声明。UI Automation 和 IAccessible2 中未调用的方法只保留具名指针字段。应用负责筛选编辑器、处理选区与复核焦点。
- [RichEdit](../crates/platform/com/richedit.rs) 统一处理本线程控件的文本查询与 TOM 排版保护。按 [Microsoft 的接口定义](https://github.com/microsoft/windows-rs/blob/master/crates/libs/windows/src/Windows/Win32/UI/Controls/RichEdit/mod.rs)校验 `GETTEXTEX` 的四字节对齐和 `ITextDocument` 的完整虚表。撤销记录暂停失败时先解冻再返回。冻结失败而暂停成功时，便笺仍能用 `WM_SETREDRAW` 控制刷新。

应用继续处理窗口消息、排版与绘图指令、快捷键和钩子恢复。传给系统的指针、窗口线程归属与回调的有效期仍需在调用处核对。

## 哪个进程负责什么

| 进程 | 生命周期与职责 |
| --- | --- |
| `SpaceTome.exe` | 主线程管理窗口、托盘、设置和工具入口。启用键控或键迹时，[输入线程](../apps/space-tome/hooks.rs)持有自己的 `Engine`。 |
| [SpaceData.exe](../apps/space-data/main.rs) | 主程序的[管理线程](../apps/space-tome/service.rs)负责启动和重启服务，将打开浏览器的请求交给模块运行时处理。服务随桌面程序常驻。服务用 Tokio 接收汇总批次、处理本机 HTTP 请求，主库写入由[单独的 SQLite 线程](../apps/space-data/db.rs)串行执行。 |
| [SpaceMonitor.exe](../apps/space-monitor/worker.rs) | SpaceData 托管的机况进程，接收本体设置，负责提醒、任务栏显示和网络硬件采样。 |
| [SpaceNotes.exe](../apps/space-notes/main.rs) | 按需打开，也可单独启动。界面线程持有 RichEdit 控件和撤销记录，后台线程处理正文保存、草稿及会话写入。 |
| [SpaceLayout.exe](../apps/space-layout/main.rs) | 按需打开，也可单独启动。通过窗口消息处理录制、选择和恢复，定时核验移动结果。 |

安装根目录的「SpaceTome.exe」自行执行[启动检查](../apps/space-tome/host/startup.rs)。「SpaceWindLink.exe」来自 [space_wind_link.rs](../apps/space-launchers/space_wind_link.rs)，只写本机清风关联配置。「SpaceTransfer.exe」来自 [transfer.rs](../apps/space-launchers/space_transfer.rs)，由安装包内的 `SpaceData.exe --daily --transfer-ui` 处理文件选择与写库，网页没有导入、撤销和重命名的写入入口。

主程序正常退出时，输入线程先卸载钩子，把余下计数交给[统计线程](../apps/space-tome/recorder.rs)。首次暂存成功后最多再等 900 毫秒尝试交付。首次暂存失败则每隔 180 毫秒重试写盘，最多三次，恢复后留待下次启动补交。`Recorder::stop` 和 `InputThread::stop` 同步返回的是本地写盘结果，未收到入账确认的文件仍保留。主程序随后通知 SpaceData 退出。便笺和布局各自处理关闭。

[本体的服务管理线程](../apps/space-tome/service.rs)先排空命令，再用 `WaitForMultipleObjects` 同时等命令事件和子进程句柄。发送端先入队、再发信号，多条通知合并不丢命令。正常监督不设定时轮询，等待失败时约 1.2 秒复查。退出时写原有的停止文件，等待子进程收尾，最多 7.5 秒。

子进程句柄只表示进程是否存活。启动后本体用现有模块运行时连接[键鼠记录管道](../crates/transport/lib.rs)，核对安装位置、资料标识及所启动的子进程 PID。四字节 `RDY1` 与合法批次长度互斥。[数据服务](../apps/space-data/main.rs)在真实写入队列完成一次空的立即事务才确认，不创建统计或收据。单次探测最多等 1.6 秒，失败后从 300 毫秒起逐次加倍等待，最长 30 秒。从开始探测起满 6 秒后，首次失败时提示，成功即停止探测。这项确认独立于网页的 `/health` 校验。[迁移恢复](../apps/space-data/devices/runtime.rs)也须通过记录探测，并核对本体、桌面标志及键控和键迹的暂停状态。

[数据服务](../apps/space-data/lifetime.rs)和[清风月报](../apps/space-data/monitor/activity/reports.rs)共用[目录通知](../crates/platform/change.rs)和[异步等待封装](../apps/space-data/wait.rs)。数据服务先订阅目录再核对停止文件，同时等父进程退出。Windows 线程池只发信号，收到目录通知后先恢复监听再读当前状态。注册对象持有 `Arc<Notify>`，回调通过 [Arc::as_ptr](https://doc.rust-lang.org/std/sync/struct.Arc.html#method.as_ptr) 借用共享对象。监听器可以跨线程转交，取消时先[停止新的回调](https://learn.microsoft.com/en-us/windows/win32/api/threadpoolapiset/nf-threadpoolapiset-setthreadpoolwait)，再[取消排队并等待正在执行的回调](https://learn.microsoft.com/en-us/windows/win32/api/threadpoolapiset/nf-threadpoolapiset-waitforthreadpoolwaitcallbacks)，最后关闭注册、释放句柄和共享引用。停止文件订阅失败约 1 秒后重试，月报目录订阅失败约 10 秒后重试。

主窗口把写入失败保存在 `pending_save_error`。禁用、重载与冲突停用时，在本次消息处理结束后更新状态并显示非阻塞提示。锁屏、断开、休眠和结束会话请求可叠加，全部解除后再提示。仅普通交互退出时用对话框确认。系统结束会话时无需点击，迁移工具通过退出码获知失败。

### 桌面事件与后台工作

[工作区检查](../tests/workspace.py)核对纯逻辑库的依赖。它们和 `storage` 全库、`layout-core/model.rs` 均须声明 `#![forbid(unsafe_code)]`。窗序的窗口操作和安全存储仍需系统调用。[登记表](../tests/boundaries/registry.rs)列出混合库中可使用原生接口的文件，其他业务库文件默认检查显式 `unsafe`。事件检查按实际订阅范围、线程和标志比较，另查直接创建的线程、启停条件以及交给阻塞线程池的工作。修改入口时补充[正反用例](../tests/boundaries/examples.rs)与[实窗验证](../tests/README.md#核对状态变化)。

排查监听范围时，先分清日用输入线程的键鼠钩子和窗口事件。当前有六处 `SetWinEventHook` 注册入口，每处可能安装多组监听。下表列出订阅条件，实际回调还会筛选对象。撤销由[事件句柄](../crates/platform/hooks.rs)负责。

| 入口 | 订阅范围与停止条件 |
| --- | --- |
| [输入焦点](../apps/space-tome/focus.rs) | 日用[输入线程](../apps/space-tome/hooks.rs)全局观察前台窗口，线程停用或重启时释放。只暂停键迹、保留键控时仍可能观察前台 |
| [自动归位](../apps/space-tome/host/placement.rs) | 有启用规则时全局观察创建至显示（含销毁）及开始拖动。重载先解除旧监听，无规则即停止 |
| [启动布局](../apps/space-tome/host/launch.rs) | 任务期间全局观察开始拖动、销毁、结束最小化和显示。等待还原时可能持续，任务停止或结束后释放 |
| [任务栏外观](../crates/monitor-win/appearance/events.rs) | 系统支持且启用时全局观察前台、最小化、桌面切换、销毁至隐藏、拖动结束和隐匿状态变化。关闭、重连或退出时释放原监听 |
| [读数定位](../apps/space-monitor/layout/events.rs) | 绑定任务栏后全局观察前台和拖动结束。显示至重排、位置变化只看任务栏线程，换栏时重绑，解绑时全部释放 |
| [读数窗口](../apps/space-monitor/display.rs) | 前台和捕获开始都只看任务栏线程，查不到线程号就不注册。清除或换栏时释放 |

核对长期工作时按使用者追踪。除本体的服务管理、输入和[保存](../apps/space-tome/recorder.rs)，还要检查启动布局任务、[图标](../apps/space-tome/view/panel/launcher/content.rs)和[文件搜索](../apps/space-tome/view/panel/launcher/files.rs)队列。收起面板可以取消查询，等待任务的线程仍可能存在。数据服务有 SQLite 队列和[声音历史](../apps/space-data/space_sound/mod.rs)，机况有[等待、采样和提交](../apps/space-monitor/runtime.rs)、[定位](../apps/space-monitor/layout.rs)、外观和[按需传感器](../crates/monitor-win/hardware/sampler.rs)。读数隐藏后定位线程也可能仍在等消息。分别检查线程是否存活、是否唤醒和实际用时，另计运行时线程池。

## 运行模式与资料范围

| 主程序入口 | 全局快捷键和布局 | 键鼠采集 | 资料位置 |
| --- | --- | --- | --- |
| 新目录，手动启动，含 `SpaceTome.setup` 且无资料 | 真实桌面，显示主面板 | 启用键迹时采集 | 在 `FirstRun/` 校验空白资料，成功后整体改名为 `Profile/` |
| 新目录，含 `SpaceTome.setup` 和复制来的完整资料 | 真实桌面 | 启用键迹时采集 | 核对现有 `Profile`，沿用设置、历史和设备身份 |
| 安装目录，无参数或 `--daily` | 真实桌面 | 启用键迹时采集 | 带专用标记的 `Profile` |
| 主机安装目录，`--readout-status` | 只读查询机况显示状态并退出 | 关闭 | 仅核对安装标记并连接本安装的机况服务 |

本体按照可执行文件的位置核对安装目录、模块、文件名和资料标记，保留对其他输入进程的冲突检查。隐藏的顶层窗口接收系统广播、托盘和模块消息，主面板与 F1 速查表按需显示。

本体取得桌面实例锁后，按有无 `Profile` 明确选择[初始化或更新](../apps/space-data/first_run.rs)。SpaceData 再次核对请求、安装状态和资料，拒绝链接、残留临时目录以及重复解压。只有手动启动可以创建空白资料，更新时即使资料在检查期间消失也不会切换到新建流程。一次性请求 `SpaceTome.setup` 消耗后以 `.spacetome-installed` 留在安装根目录。此后资料缺失会停止启动。

[个人资料](personal-data.md)按用途归为剪藏、迹录、设置、便笺。合并后的设置将原来的 `Config/` 路径当成逻辑名称，由 [space-storage](../crates/storage/bundle.rs) 统一做互斥、校验、逐项冲突检查与原子替换。不要直接对逻辑路径做文件操作。读写热键、保存会话和切换主题都无需打开 SQLite。[个人版本任务](../apps/space-data/protection.rs)单独占用一个有结束时间的后台任务，剪藏、迹录、版本库各用独立连接，不占统计写入队列。

### 本机请求的访问范围

[数据服务](../apps/space-data/web_listener.rs)只在 IPv4 回环地址监听。[建立连接时](../apps/space-data/web_listener/peer.rs)按 TCP 两端地址和端口定位客户端，再核对登录用户和 Windows 会话。无法确认时关闭连接。[请求处理](../apps/space-data/api.rs)另核对主机、来源和浏览器请求上下文，拒绝跨站嵌入及跨站生成静态摘要。静态页通过标准输入和标准输出与渲染器交换，活动快照无需另写临时文件。相同用户、相同会话中的本机进程仍可发起请求。

[统计管道](../apps/space-data/main.rs)接收入账前验证主程序身份。同一安装的数据服务只允许探测。[保存请求](../apps/space-tome/recorder.rs)只接受匹配的数据服务。连接失败由[监听器](../crates/transport/lib.rs)退避重试。单次提交限制与累计保护在[入账逻辑](../apps/space-data/facts.rs)，失败回滚不留半笔。服务退出时，[连接池](../apps/space-data/db.rs)等候在途读取完成再清理和收尾。

## 主窗口收到消息后查哪里

- **启动与恢复**　[instance.rs](../apps/space-tome/host/instance.rs)查找已有窗口，并取得桌面独占锁。[frame.rs](../apps/space-tome/frame.rs)把锁屏、断开、睡眠和结束会话分别上报。恢复只清除对应原因，手动禁用仍然有效。主窗口在 `restart_input` 里决定是否重新启动输入线程。
- **托盘和主面板**　[Host::handle_command](../apps/space-tome/host.rs) 分发窗口命令，托盘的创建、恢复和退出清理由 [Frame](../apps/space-tome/frame.rs) 负责。
- **全局快捷键**　[hooks.rs](../apps/space-tome/hooks.rs) 中的 `route_action` 将普通输出排到输入线程的消息循环。交给主线程的命令、候选选择和选区包裹由 [desktop.rs](../apps/space-tome/host/desktop.rs)分别处理。候选与包裹保留目标窗口和输入序号，过期操作不能发送到新窗口。
- **切换和重载**　[settings.rs](../apps/space-tome/host/settings.rs)持有设置目录句柄，只在成功读取或写入后更新已确认的模式。快捷键状态机先切换，若保存失败，主程序按上次确认的模式重建输入状态。

## 键盘和鼠标监听恢复

[监听检查](../apps/space-tome/hooks/health.rs)参考 [KeyStats 1.57](https://github.com/debugtheworldbot/keyStats/blob/v1.57/KeyStats.Windows/KeyStats/Services/InputMonitorService.cs) 用独立活动信号核对低级钩子回调的思路。输入线程独占两个钩子。每轮回调只标记设备类别，注入事件即使被排除在实体统计之外也能证明对应钩子仍在工作。有监听时，主窗口每 750 毫秒合并设备信号并通知输入线程。暂停两项功能或会话挂起时，仅保留 5 秒的后台消息补查。正常输入不额外启动常驻线程。[前台应用缓存](../apps/space-tome/focus.rs)随前台切换更新。未命中时由输入线程置位，下一次自检补查。正常每 15 秒复核，订阅失败按监听检查周期复核。

[便笺与旧脚本检查](../apps/space-tome/hooks/windows.rs)只在键控启用时工作。便笺完成启动和销毁后，按安装路径找本体并发送 `NOTES_CHANGED`。消息不带目标句柄，本体在界面线程重查窗口类和可执行文件路径。键控启动时也查一次，已知窗口失效时刷新，约 15 秒兜底。旧脚本能隐藏启动，复用本体维护时机，距离上次检查满 2 秒后按窗口类和脚本名核对，通常约 2.25 秒一次。无需全局创建和销毁订阅。自动归位启用时仍有自身的创建、显示和移动订阅。

某一设备约 1.5 秒没有回调后，程序临时向主窗口注册该类设备的 Raw Input 通知，仅用 `RID_HEADER` 识别类别，不读键值、坐标或原始负载，不额外计数。收到回调后取消该类后台通知。框架继续把前台 `WM_INPUT` 交给 `DefWindowProc`。键盘在同一轮或相距不超过 5 秒的两轮检查中至少收到两次通知，鼠标收到一次通知，即可作为该类设备仍有活动的依据。只有连续约 5 秒没有回调、取得活动依据后又等了至少 600 毫秒仍无回调时，输入线程才尝试卸下该侧旧句柄并重新注册。回调优先，会清除待核对的信号。延迟取决于活动时机和消息循环，不保证失效后 5 秒内恢复。

键盘重装时取消未执行的输出、过期选区操作及按住状态，鼠标重装时忘记旧坐标。两者均保留汇总、当前会话及批次序号。旧键盘句柄仍能正常卸下且重装成功时，只更新状态。旧句柄已失效或重装失败后恢复时，仍弹出可能漏计的提示。卸载结果不明时避免重复安装。连续失败三次后改为每 30 秒重试，恢复成功后首次正常回调会解除 30 秒冷却。输入线程意外退出时，主窗口在下一轮状态检查按原设置尝试重建。禁用、挂起和退出均销毁输入线程和活动探测，沿用原有会话状态和冲突检查。

## 主面板和剪藏的唤出

[主面板组合键](../apps/space-tome/view/panel/launcher/keys.rs)仍在空格释放时确认短按。日用版已通过 RegisterHotKey 注册 Ctrl＋空格、先按 Ctrl 再按物理空格且前台是其他窗口时，同时让 Windows 识别该组合。对应 WM_HOTKEY 只作回执，松开空格才执行主面板操作，已使用的第三键不再执行短按。使用右空格、反向按键、改键录制或系统注册失败时沿用原路径。输入线程只读取已发布的注册状态，不查询进程，也不等待系统回执。

剪藏、表情与符号仍通过[专用窗口消息](../apps/space-tome/clip/mod.rs)到达本体。全局注册会占用排除应用的按键，因此保留按应用匹配和前台补查，粘贴与独立存取仍要求按键当时已确认目标。

[窗口激活](../apps/space-tome/activation.rs)负责显示或还原、申请一次前台并确认控件焦点。初次未能置前时，仅在原前台未变、无新按下事件、中心被遮挡且距显示不超过 400 毫秒的情况下短暂调整一次层级，进出置顶层都禁止激活，原有置顶窗口不变。失败后的 50 毫秒单次复核只记录结果。收起或新请求会取消旧复核。这里不截图、不模拟按键、不附加其他程序的输入线程。

[临时窗口收起](../apps/space-tome/popup.rs)按 [QcClip 的外部点击规则](../vendor/qcclip/ORIGIN.md#temporary-window-dismissal)改写，独立于唤出结果。已有鼠标钩子只向临时窗口投递按下位置和本次编号。界面线程检查实际命中窗口、物理边界和自有附属窗口，保护输入法、菜单、托盘、拖放及模态操作。窗口即使没有拿到前台也能收到外部点击。键盘切换由原有前台通知和窗口失活消息补充，缓存刷新不触发收起。重新唤出或切换常驻会让旧消息失效，隐藏后结束订阅。外部点击保留原应用的鼠标操作，收起时不把焦点送回旧目标。没有增加监听线程或周期巡检。

[唤出诊断](space-keys.md#唤出诊断)仅保存固定条数的时间、模块和结果，不保存按键内容、应用名、窗口标题或剪贴板内容。输入回调只尝试写入，锁忙时跳过诊断。进入诊断页后按快照翻页。

## 主面板搜索框输入

主面板沿用全局键位映射和既有面板快捷键。文字输入、删除、粘贴、撤销和输入法上屏均由原生编辑框处理。[搜索刷新](../apps/space-tome/view/panel/launcher/window.rs)只看编辑框的 `EN_CHANGE` 通知，连续变更合并读取最终文本，不增加定时等待。若回车、点击、导航或文件搜索回复先到，先更新查询和结果代次，再处理该操作。

## 追一次按键和一次入账

~~~text
面板操作    输入线程 → 主线程 → 主面板按当前配置分派
打开工具    输入线程 → 主线程 → 便笺 / 窗序
统计入账    输入线程 → 统计线程 → SpaceInput 管道 → SpaceData → SpaceData.db
主动保存    本体 → 进程内通道 → 统计线程
网页刷新    浏览器 → SpaceData 本机 HTTP → SpaceTome.Flush 管道 → 本体统计线程
~~~

1. 日用模式下，[输入钩子](../apps/space-tome/hooks.rs)先按物理键更新[内存计数](../crates/core/aggregate.rs)，开启键控时再由 [Engine::edge](../crates/core/engine.rs) 根据按下、松开和模式决定动作。`PendingSpace` 表示松开时仍可单按，`Captured` 表示按键已被快捷键接管，`Forwarded` 表示按键已交给前台应用。两个空格一起参加组合时会同时失去单按资格，动作只记一侧。实体首按、长按连发、模拟输出和功能触发分别统计。只持久化汇总，禁止保存逐键顺序。
2. 钩子返回后，输入线程调用 [output.rs](../crates/keys/output.rs) 发送普通组合键和文本。便笺翻屏直接投递窗口消息，投递成功才计数。应用例外统一查 `Binding::excluded_executable`，统计时看焦点缓存，实际发送前再核对前台程序。面板、候选判断和成对标点交给主线程，选区包裹另起[工作线程](../crates/keys/pairs.rs)。焦点或输入状态已变化时，应放弃过期操作。
3. [统计线程](../apps/space-tome/recorder.rs)启动时尝试补交。之后首笔输入安排 5 秒后的[批次](../crates/core/stats.rs)，连续输入不顺延。没有新输入和待重试任务时，等待手动 `Flush`、下一批或退出。早到的 `Flush` 取当前快照并清除该批截止时间，暂存或确认失败约 5 秒后重试。本体复用同一个 Tokio 运行时处理管道，专门的统计线程负责同步写盘。[delivery.rs](../crates/storage/delivery.rs) 先写入 `Data/SpaceInput/Pending`，再通过 [SpaceInput 管道](../crates/transport/lib.rs)交给 SpaceData。磁盘和管道等待均留在钩子之外。
4. [facts::apply_batch](../apps/space-data/facts.rs) 按会话和序号查重，在同一事务中记录批次和更新统计。提交成功后才回执，发送端收到确认并核对文件后才删除暂存。丢失回执时用原字节重发，同编号不同内容会被拒绝。跨日补交按批次日期入账。

排查重试时先分清当前看到的是哪一种结果。

| 层次 | 成功条件与失败行为 |
| --- | --- |
| [数据库入账](../apps/space-data/facts.rs) | `BatchOutcome::Applied` 表示首次入账，`AlreadyApplied` 表示相同批次已经入账。相同编号但内容不同会报错。 |
| [管道回执](../apps/space-data/main.rs) | `commit_batch` 等事务提交成功才返回 `Ack::Confirmed`，涵盖首次和重复两种成功结果。提交失败、断线或超时都要保留原文件。 |
| [待交付目录](../crates/storage/delivery.rs) | `drain_pending` 返回 `DrainStatus::Complete` 才能确认整次提交成功。`Retained` 表示有文件未完成，残缺文件可以留待重试，其他有效批次仍可继续交付。 |
| [保存请求](../apps/space-tome/recorder.rs) | 旧批次写盘失败时，定时任务可以只重试旧批次。`Flush` 必须先写好旧批次，再向输入线程请求一次 `DRAIN`，将本次取到的计数一起提交。收到输入线程回复且待交付批次全部确认后，才能报告保存成功。输入线程取出计数后发生的新输入留到下次。 |

统计线程每次只发起一个快照请求。通知输入线程的消息若投递失败，保留同一请求，每隔约 5 秒重发通知，已有快照或退出信号可以中断等待。输入线程先交出本次快照，停止时再发送余下计数。若两者同时就绪，统计线程优先处理退出，并取回已交出的快照，按原顺序写入两批。等待快照时若回复端关闭或收到退出请求，已读到的保存请求明确返回 `Unconfirmed`。普通保存和定时重试共用同一套写盘告警节流。

**用空格＋F9 检查动作和按键有没有混淆。** [动作目录](../crates/core/shortcut-actions.json)经 [核心库构建脚本](../crates/core/build.rs) 生成绑定，[网页构建](../web/vite.config.mjs)也读取这份目录。空格＋F9 切换按词模式，主线程保存 `Config/SpaceKeys/modes.json`，失败时恢复原模式。开启后按空格＋J，`Gesture.id` 是按词左移的 11，`Gesture.binding` 仍是实际按下的 `J`。前者决定功能计数，后者通过 `triggerLetters` 参与[评分中字母热度的校正](../web/src/score/activity-score-model.js)，实体按键仍按实际输入统计。保留历史动作编号和独立回放预期。

## 迹录为什么可能暂时少一笔

键迹正在记录时，本体的主动保存与空格＋F6 经[进程内通道](../apps/space-tome/recorder.rs)向当前保存线程请求确认，最多等 1.6 秒。主动保存报告成功或未确认，空格＋F6 即使未确认也可唤回迹录。浏览器独立刷新仍由数据服务经 `SpaceTome.Flush` 请求本体提交，统计批次均经 `SpaceInput` 交给 SpaceData。排查时先区分内存计数、待确认文件、已提交记录和浏览器已显示的数据。

网页首次加载由 [main.ts](../web/src/main.ts) 发起，后续刷新由 [app.js](../web/src/app.js) 协调。[前端](../web/src/core/api.ts)常规刷新先调用 `POST /api/activity/refresh`。[服务端](../apps/space-data/api.rs)启动清风采集，并向本体请求提交键鼠统计，最多等 1.6 秒。即使键鼠未确认也会读取本地快照，此处不等清风采集结束。前端再分别取键鼠和清风数据，按[版本与日期合并](../web/src/core/store.ts)。`keystats` 是沿用的键鼠来源名。手动刷新另行同步[词频副本](../apps/space-data/words.rs)，词云进度与主库分开看。各栏目的数据依赖和界面入口见[网页架构](../web/src/ARCHITECTURE.md)。

### 机况 SpaceMonitor

SpaceTome 启动 SpaceData，SpaceData 按本机接管状态托管[独立的 SpaceMonitor 进程](../apps/space-monitor/worker.rs)。开发和日用使用相同的程序文件名。Cargo 包使用对应的小写连字符形式。安装映射在 [install.rs](../crates/storage/install.rs) 和 [portable.py](../scripts/portable.py)。

[任务栏外观](../crates/monitor-win/appearance/mod.rs)由 SpaceMonitor 独立线程处理，设置保存在机况配置的 `appearance` 字段，缺省关闭。启用后先判断独立节能规则和任务视图，再用[系统可见性接口](../crates/monitor-win/appearance/shell.rs)区分开始菜单与搜索，最后判断最大化窗口、普通窗口和桌面。[外观逻辑](../crates/monitor-win/glass/)与让位共用一份经过校验的 DLL，应用自定义效果期间维护心跳，只修改任务栏背景和分隔线，失联时释放覆盖。两项功能共用 XAML 连接和修订号，独立检查任务栏线程、维护控制窗口和心跳。外观依据弱引用和元素加载状态识别视觉树重建。只更换程序后仍可能遇到驻留的旧组件，见[任务栏读数验收](development.md#任务栏读数验收)。

[场景事件](../crates/monitor-win/appearance/events.rs)由外观线程接收。启动、配置变化和任务栏重连时立即判断，窗口切换、显隐、最小化、拖动或调整大小结束、桌面切换和节能通知按 75 毫秒合并，最后一次通知后约 350 毫秒复核动画结束状态。取消全局 `EVENT_OBJECT_LOCATIONCHANGE` 订阅，避免在过滤鼠标指针通知前唤醒外观线程。销毁通知只跟踪决定当前场景的窗口、前台窗口和预览窗口。无关工具浮窗显隐及不改变最大化状态和屏幕归属的普通拖动无需重新枚举。应用自行最大化或还原时可能只报告位置变化。枚举时保留普通窗口候选，已有最大化窗口时只需跟踪能证明该场景的窗口。普通和最大化外观不同时，等待循环约每 2 秒核对候选及代表窗口、前台窗口的可见范围。候选出现最大化标记后再检查可见性、最小化、屏幕归属、窗口类别、大小和 DWM 遮蔽。没有变化就继续等，保留原定的连接维护或续期时间。两种外观相同时不为此单独唤醒，约 10 秒后借现有唤醒更新场景标签。预览和系统浮层期间暂停这项检查。正常约 30 秒复核一次场景，某次事件引发的完整判断会重算期限，避免长期遗漏从未入选的窗口。读数隐藏或改变采样间隔不影响场景判断。

任务栏缩略图和任务视图都可能使用铺满屏幕的 XamlExplorerHostIslandWindow。以 GetWindowRgnBox 的裁剪区域换算屏幕坐标，未裁剪时保留窗口外框。任务栏线程的宿主不进入任务视图，其他线程的宿主仍需实际覆盖全屏。前台缩略图单独判断，预览期间保留之前的窗口场景，避免临时隐藏的窗口被判为桌面。已识别的前台预览若由任务栏线程持有，换曲时即使临时撤掉裁剪也保留原场景。隐藏、被系统遮蔽或预览结束后重新判断，首次发现所有窗口消失时再确认一次。

[外观控制端](../crates/monitor-win/appearance/mod.rs)切回系统原样时撤掉模式与续期标记，发消息请求还原。组件恢复成功后停表，控制端保留窗口事件，最迟约 10 秒核对连接，场景检查可提前唤醒，预览期间约 600 毫秒复核预览是否消失。配置和退出可主动唤醒。自定义背景生效时，控制端约 600 毫秒续期，组件约 350 毫秒检查一次，失联超过 1.8 秒则尝试恢复。必要的场景订阅失败才每 3 秒补查。

接入外观组件前检查一次同一登录会话的 TranslucentTB。已连接时，只在场景重新判断后需要自定义效果，或要换色、恢复过期效果时再查。返回系统原样和常规续期都跳过这一步。安静时沿用已有的约 30 秒场景复核，不为冲突检测另设期限。发现冲突便撤销效果并断开外观连接，约 10 秒后再试，设置变化和退出可打断等待。文字和采样不受影响。

检查使用 TranslucentTB 2026.4 的[单实例标记](https://github.com/TranslucentTB/TranslucentTB/blob/2026.4/Common/constants.hpp#L10-L11)及其[创建方式](https://github.com/TranslucentTB/TranslucentTB/blob/2026.4/TranslucentTB/main.cpp#L103-L109)。[平台封装](../crates/platform/process.rs)仅尝试打开同名互斥对象，成功即关闭句柄，拒绝访问也按占用处理。全程不扫描进程，不等待对方释放互斥对象。这个名称属于对方的内部实现，若将来改名或换用其他机制，保护可能失效。

主面板在本进程绘制机况设置，通过按用户和资料目录隔离的 SpaceMonitor 命名管道读取快照、测试通知和提交设置。双方核对同一安装目录的对端程序。保存携带原配置，拒绝覆盖其他已提交的更改，重复提交相同设置可安全重试。从主面板进入机况设置，在同一窗口切换项目、排版、外观、网络、应用流量、提醒和硬件。任务栏读数可临时隐藏，采样照常进行。流量 CSV 从机况设置的网络页导出。`Live` 返回实时文字、当前接口和外观状态，`Dashboard` 另声明短期硬件需求。只有完整设置读取与网络页的 `Link` 才枚举网卡。网络页显示期间单独刷新接口名和候选列表，保留未保存的草稿。「应用网络」用同一条管道读取记账日期、实际采样设置、当日列表和当前网卡最近 60 秒的采样，关闭窗口就停止请求。弹窗刷新间隔和置顶顺序分别保存在 `Config/SpaceKeys/network-view.json`、`Config/SpaceKeys/network-pins.json`。跨日时段通过受管的 SpaceData 本地报表接口异步读取，按最多 366 个自然日分段，截至快照所属日期的前一天。按应用标识合并历史与实时当日数据，时段或日期变化后丢弃过期响应。网卡走势只在机况进程内存保留，网卡切换或计数中断时清空。图标查询仅使用当前进程号并核对程序路径摘要，复用混音的异步图标缓存。

主机日用模式由 [Host](../apps/space-tome/host.rs) 和主面板共用消息循环。[主面板](../apps/space-tome/view/panel/launcher/)在同一进程维护快捷首页、概览和设置三种视图。系统热键唤出主面板或收起前台面板，托盘左键与「概览」入口都显示同一概览。工具命令沿用本体的命令分派。[内嵌设置](../apps/space-tome/view/panel/editor.rs)作为子窗口承载外观和机况。打开设置时保存来源，返回时恢复结果位置、概览页签或[应用网络](../apps/space-tome/view/panel/network.rs)的视图。任务栏读数右键直接进入设置，返回即收起。应用扫描、图标提取和 Everything 查询在后台线程处理，输入线程通过原子变量读取前台面板、编辑状态和已绑定的空格组合。由输入线程接管的空格组合在按下空格或补按修饰键时使用同一套匹配规则。只有还按着、未用于其他操作的空格可以参与匹配，无需设置两键的间隔。若长短组合共用前缀，等第三键或空格松开再决定执行项。单独交给系统注册的热键仍由 Windows 分派。输入线程只投递键位，主面板重新核对当前配置后分派，录入期间只送给当前录入行。面板关闭、输入法组字、翻页和结果变化都会使旧的数字选择失效。

[页面恢复](../apps/space-tome/view/panel/launcher/resume.rs)由面板线程处理。主动收起或失焦时，隐藏现有窗口并保留导航状态，以单调时钟记录收起时刻。再次唤出时检查时限，超时、重启或专用入口直接进入目标页。`launcher.json` 中的 `ResumeSeconds` 仅保存时长，缺省为 30 秒。恢复状态仅存在于当前进程，原有搜索历史的保存规则不变。

返回设置来源和快速恢复共用一次结果定位。先按页重建，再按项目标识找回选中项，列表缩短时限制到可用位置。Everything 重新发起查询，收到匹配回复后再定位。隐藏时取消旧查询、编号、快捷键录入及删除确认。外观与机况子窗口同步隐藏，暂停后台刷新，保留当前子页和编辑草稿。真正离开页面时才释放干净的编辑器。分派给系统打开的项目可能在启动回执前取走前台，已分派的结果不参与页面恢复。

[首页布局](../apps/space-tome/view/panel/launcher/home.rs)根据可解析的固定项和列数边界生成卡片、网格及摘要区域。搜索与首页使用同一宽度，排序仍由原搜索目录决定。设置缩略图和启动页共用布局。仅在首页摘要可见而且勾选对应类别时，才向输入、流量或实时机况通道请求摘要。

[快捷键目录](../apps/space-tome/shortcuts.rs)集中定义面板操作、默认键位和冲突规则，沿用全局命令目录。[输入线程](../apps/space-tome/view/panel/launcher/keys.rs)读取当前分组的前缀和延时，数字按下即投递位置和编辑代次，消费对应的重复按键和释放事件。窗口端验证前台、输入焦点、代次和可用位置。[编号和悬停提示](../apps/space-tome/view/panel/launcher/feedback.rs)由独立的窗口定时器控制，长按前缀不触发轻按动作。面板键位标识与核心统计编号相互独立。

[原生悬浮提示](design.md#悬浮提示)由各窗口持有一个 `space_platform::hint::Popup`。主面板、[便笺](../apps/space-notes/pointer.rs)与[窗序](../apps/space-layout/ui.rs)在目标变化时启动计时，显示前再次核对命中项、按下状态与当前动作。模块传入客户区物理坐标、内容和本窗口的字体与配色。[定位](../crates/platform/hint/position.rs)统一处理屏幕工作区、指针位图和热点，[绘制](../crates/platform/hint/render.rs)用同一组字体测量文字并生成带透明边缘的位图。提示窗从属于原窗口，按需创建，不激活、不截获鼠标，隐藏后释放位图。

[本体后台](../apps/space-tome/service.rs)刷新面板时，若正在记录，先直接向保存线程请求一次确认，最多等 1.6 秒。请求有各自的回执，超时仍查询已入账数据，迟到回执不能确认下一次请求。已取出的计数继续交付。退出时停止发起新查询。[面板接口](../apps/space-data/api.rs)只触发清风采集，最多等 1.8 秒，响应中的 `stale` 只表示本次清风同步未确认。键鼠状态和查询失败由本体记录，日期取自快照。[面板](../apps/space-tome/view/panel.rs)在一次输入汇总查询期间最多保留一次后续请求，普通刷新不弹保存通知。

设置中「搜索与启动」的结果数量用 [SearchLimit](../apps/space-tome/view/panel/launcher/settings.rs) 选择应用与网页、Everything 文件或搜索历史。[绘制](../apps/space-tome/view/panel/launcher/draw/preferences.rs)的行号只决定位置，标题、取值和加减动作都用同一字段标识。仍由原设置流程校验和保存。

[面板统计](../apps/space-data/devices/view/panel_cache.rs)在同一个 `POST /api/activity/panel` 响应中提供按键、打字、鼠标点击和写作汇总。只有打字与按键包含分时数据。写作修订号参与缓存失效。实时机况沿用已有的机况读取通道，[流量和时长](../apps/space-tome/service/overview.rs)通过本机数据服务查询。面板概览和历史流量查询无论成功、失败或子进程尚未启动，都先结束应答通道再通知界面。

[本体](../apps/space-tome/service/session.rs)初次读取 `Runtime/activity.json` 时核对子进程、资料标识、IPv4 回环地址与本轮监听标识 `generation`，本体查询和打开浏览器共用本轮的 `/health` 校验。校验或查询失败只清除对应的验证记录，下次可重验。即使复用端口，监听标识变化也要重新校验。发布采用临时文件改名，撤销时删除。读前在 Runtime 上建立[文件名变更通知](../crates/platform/change.rs)，查询时只检查进程与通知状态。目录有新增、删除或改名时复读，其他文件变化且地址信息相同可沿用原校验。通知不可用时回退到读文件。没有新增轮询、回调或等待线程。不得把地址改成原地覆写。

本体请求和响应都携带 `X-SpaceData-Generation`。服务端保留 Host 与 Origin 校验，拒绝与本轮标识不符的请求。浏览器可省略该头。客户端还要核对请求前后的校验对象，旧监听已发出的回复即使带着匹配的旧标识也不能覆盖新值。多段流量查询绑定同一轮。[服务端](../apps/space-data/api.rs)在读取请求体后、分派前再次检查本轮是否停止，已停止则返回 HTTP 503。已分派的写入仍按实际结果回复，在途标签等待返回停止信号。传输中断仍可能丢回复，写入和已发送的导航都不自动重放。

查找原标签遇到监听切换时，本体可在原有三秒窗口内重新查找。已成功启动浏览器就记录该次打开，不因之后的地址变更重复启动或报错。浏览器仅在明确打开网址或提交 Google 搜索时收到对应内容。主面板偏好见[配置与操作](space-keys.md#主面板和统一设置)。

[主面板](../apps/space-tome/view/panel/launcher/content.rs)隐藏时停止定时刷新。可见项目从上次请求起算，正常间隔为实时值 2 秒、流量概览 16 秒、输入汇总 30 秒。实时值或流量概览查询出错时，相应间隔改为 8 秒，强制刷新可提前请求。图标、索引、搜索结果与错误、统计等主动投递消息。打开时最长约 5 秒补查，等待读数或流量回复时缩短至 1 秒。设置页的读数状态和连接信息可见时约 2.5 秒复核，请求正常完成由消息通知。应用网络按选定间隔安排下次快照，结果、历史流量和图标就绪时主动唤醒，等待回复时留 1 秒补查。即使快照仍在路上，也会先取回已解码的图标。切换设置标签后丢弃已不适用的后台回复。

主程序 [Frame](../apps/space-tome/frame.rs) 持有唯一的系统托盘图标，负责资源管理器重启后的重建。模块通过 HostNotice 投递短文本，采用 `SpaceTome.Notice` 管道并保留原有帧格式。主程序[登记来源与标题](../apps/space-tome/service.rs)，只接受已登记模块且核对同一用户与安装路径。当前仅机况获准发送，发送方不能指定标题或命令。主程序确认消息已排队后，在界面线程更新现有图标的通知，调用失败时显示角落提示。队列确认不代表用户已经看见通知。SpaceMonitor 同时只允许一条流量提醒等待确认，收到确认后才把触发当日的日期交给写入线程。发送失败时先等 500 毫秒重试一次，仍失败则等 15 秒后随采样再次判断。日期写入失败时仅重试写入。若回执在管道传输中丢失，重复提示仍有可能。

[混音 SpaceSound](../apps/space-tome/view/panel/space_sound.rs)仅在主机日用交互环境打开时启动[音频线程](../apps/space-tome/view/panel/space_sound/worker.rs)。该线程独占 [Core Audio 接口](../crates/platform/com/audio.rs)，约每 80 毫秒读取音量和峰值，约每 850 毫秒检查默认多媒体输出和会话。显示端和生产者用短锁交接最新快照、关闭状态和通知标记，锁外执行音频操作。未处理的更新合并成一次唤醒。线程结束也发通知，拖动松开后补取，后续快照仍核对写入序号。用 IsSystemSoundsSession 识别系统声音并排在应用列表首位，只有总音量不参与分页。峰值保留浮点精度，界面按 −72 至 0 dBFS 映射显示长度，快速上升、平缓回落，显示刻度不参与音量写入。普通应用按可执行文件完整路径分组，通用宿主和未知来源单列。组内以最高音量和峰值显示，全部静音才标记静音，调节时统一写入。

写入使用设备标识和分组编号。相邻两次枚举中，设备、分组键相同且至少有一个共同的会话实例才沿用编号。拖动时后台继续枚举，旧手势可以调节连续组的当前全部成员。成员全部替换、组消失后再出现或重连时分配新编号，拒绝旧手势。界面丢弃早于本地操作的回读，列表变化时按目标保留键盘选中项和电平回落，目标消失后按键不能改动总音量。

[资源线程](../apps/space-tome/view/panel/space_sound/worker/assets.rs)异步提取本地会话图标和程序图标，解析本地 DLL 等文件的间接显示名。图标按路径缓存，失败也记到窗口收起。请求队列满时下一帧再试。收起时断开编辑通道，音频线程处理剩余操作并释放接口。再次打开时回收已退出的线程，销毁窗口时总共最多等待 180 毫秒，不无限等待异常驱动或文件读取。应用名称和音量均不写入个人资料。

主程序的消息只用于唤醒。托盘菜单返回时以及桌面线程自检时，顺带读取面板请求、机况提醒、服务回执和输入状态。系统弹窗期间由内部循环接收的唤醒消息可在外层循环恢复后补处理。面板的输入汇总收到结果或发送端断开后才释放请求，空队列继续等待，查询失败时标记错误并保留上次汇总。

窗序经原启动动作恢复最小化的面板。见[界面分工](native-ui.md#窗序的应用)。每个窗序窗口按需启动一个图标读取线程，最多同时保留 16 个请求。线程只接收程序路径，不持有窗口句柄。窗口按路径接收当前页面仍需要的结果，关闭后断开队列。添加和重新记录由[窗口列表](../apps/space-layout/selection.rs)处理，列表只在当前页面持有窗口句柄，刷新和提交都会重新核对窗口身份。

打开「机况与任务栏」时，[读数开关](../apps/space-tome/view/panel/editor/readout.rs)读取一次机况显示快照，保持可见时约每 2.5 秒经同一设置管道刷新。机况只返回上轮显示方式、让位情况和取色状态，不因查询另行测量、连接或读屏。轮显由实际容纳行数决定，已让位也可能轮显。只有组件明确回报实测边距与上次设置不符时显示「边距被改动」。边距写入失败、托盘网格查找超时和没有有效回执分别表示，不能据此推断修改方。断线显示未连接，关闭后停止查询。诊断不写入配置、统计库或日志。

SpaceData 与 SpaceMonitor 用继承的匿名管道传递初始快照、运行状态与小批汇总。[写入端](../apps/space-data/monitor/vault.rs)对设置和提醒日期直接提交数据库事务。[机况提交线程](../crates/monitor-core/book.rs)在发送前固定增量序号和内容。数据服务按继承管道分配会话，以会话、序号和内容摘要组成批号，先写 `Runtime/SpaceMonitor.pending`，再在同一事务中写入增量和最新收据。提交后尝试清理暂存，再回传序号和结果。下次启动机况前先重放唯一暂存，旧式编号仍按原收据识别。新版暂存另核对内容摘要。

[机况](../apps/space-monitor/worker.rs)只认对应序号的成功回执。明确失败保留原批，断线、回执缺失或错号按结果未知处理。通道仍可用时先重交原批，已提交的同号同内容直接确认，同号改内容、跳号或过期均拒绝。每次只允许一个待确认批，最新收据仅覆盖正常顺序下的重放。不要单独恢复其他会话的旧暂存。**数据服务与机况需配套升级和回退**，两者的内部请求和回执一起变更，库表和暂存外层格式沿用原版。

[机况](../apps/space-monitor/runtime.rs)与[数据服务](../apps/space-data/monitor/mod.rs)共享一个仅用于唤醒的自动重置事件。事件名随机生成，传给本次启动的子进程。双方更新状态后发信号，机况心跳线程醒来再通过原管道交互，事件本身不携带数据。稳定时每轮响应后等约 3 秒，管道读超时保持 12 秒。今日读数缓存变化、机况设置与订阅变化、采样开始、应用流量状态变化和退出均可提前唤醒。共享事件不可用时有订阅约 1 秒联系一次，无订阅约 2 秒。机况启动失败时，数据服务在重试期限和退出通知间等待。

[服务入口](../apps/space-data/main.rs)取得独占统计锁、打开主库并创建 `SpaceInput` 管道后，依次调用 [monitor::start](../apps/space-data/monitor/mod.rs) 和[声音历史服务](../apps/space-data/space_sound/mod.rs)的启动入口，随后分别启动键鼠接收和网页监听任务。日用时，只有主机已启用机况、数据服务受父进程管理且窗口站可交互，才会启动机况采样。机况没有单独的启动项。退出时通知管道和网页停止，等待机况、声音历史及后台任务收尾，最后关闭 SQLite 写入通道。

迹录资源独立放在 `Modules/Jilu`。首页缺失返回 HTTP 503。[网页监听](../apps/space-data/web_listener.rs)单独运行，机况的启动握手不依赖它。首次绑定或发布失败、监听损坏或任务意外结束时，撤下地址并结束本轮标签等待，按 1、2、4、8 秒退避，单轮尝试历时满 30 秒则下次从 1 秒重新计时。退出可打断退避。优先复用 `browser.port`，被占时另选端口，每次重新发布都更换监听标识。请求仍检查 Host 和 Origin。网页中断时继续接收键鼠、机况和声音历史，网页、面板统计和历史流量查询可暂时不可用。只有数据服务进程退出，本体才需要重启服务。

[透明读数](../apps/space-monitor/display.rs)使用独立、不激活的顶层工具窗，不与 Explorer 共享父子窗口关系。只有有读数的行接收点击，轮显空行仍穿透。左键切换应用网络，右键打开机况设置。两个操作通过独立的 MonitorClick 管道发往本体，核对同安装目录的双方程序，只允许这两种操作，收到确认前断开也不重发切换指令。读数窗在不激活窗口、不调整所有者顺序的前提下置顶。右键按下时，任务栏可能先于托盘菜单升到文字前方。为立即修复层级，机况在读数窗存续期间订阅任务栏线程的前台切换与开始捕获事件（`EVENT_SYSTEM_FOREGROUND`、`EVENT_SYSTEM_CAPTURESTART`）。进程外回调只向本线程投递消息，消息循环确认来源是当前任务栏或其子窗后，立即检查位置、置顶标志和相对层级。修复时沿用现有文字，不取色、不访问采样状态。同一任务栏内调整读数位置与尺寸会复用窗口和有效订阅，换任务栏时重新绑定，普通点击无需重测图标。普通弹窗交由系统自然叠放。仅移动读数时保持层级，恢复显示或层级时优先插到置顶任务栏正上方，已有菜单仍在读数上方。读数四角被遮挡时暂停自动取色。仅当前台窗口或读数中心命中的应用窗口的客户区覆盖任务栏所在显示器的完整屏幕时，才整体隐藏读数。检测排除桌面、最小化窗口及任务栏。窗口和字体等资源按平台层约定管理。UI Automation 在单独的 MTA 读取主任务栏实际按钮位置，机况计时并向硬件线程派发需要的测量，键鼠管道和网页查询均不等待硬件响应。

[采样线程](../apps/space-monitor/runtime.rs)按上次采样开始时刻和当前间隔计算剩余等待时间。修改间隔时唤醒并重算，退出时唤醒、采最后一帧并提交。采样、设置、显示开关、活动读数或按钮测量结果变化时，工作线程向显示线程发消息。显示循环合并消息，根据轮显、取色、布局与自动让位各自的到期时间等待，最长约 2 秒复核一次位置和层级。 [绘制](../apps/space-monitor/paint.rs)对照上次成功提交的可见行、标签、字号、字体、粗细、颜色、位置和页码。相同就复用现有图层，仍单独维护窗口位置、层级和自动取色。新建窗口、替换画布和全屏避让后的延后绘制都会重新提交。

[读数窗口](../apps/space-monitor/display.rs)按任务栏上方的可见窗口恢复层级，跳过隐藏的辅助窗口，保持在已打开的菜单下方。排列过程中参照窗口消失时，先单独恢复位置和显示，下次复核层级。非全屏状态下，即使已找到空位、绘制已成功，只要读数窗口仍隐藏，就报告 `WindowUnavailable`。

[活动读数](../apps/space-data/monitor/activity.rs)只在有选中项目时读取。键鼠批次、清风月报和写作保存通过 `Store::write_activity` 在 SQLite 提交成功后唤醒读数任务，事务失败不通知。新写入途径需沿用此入口。订阅变化、跨日、评分延迟到期或读取失败重试也会触发刷新。每分钟复核本地日期，接近午夜时缩短等待，日期未变且无新数据时跳过数据库。心跳仍通过原管道传送缓存结果。

选中打字数时，[清风月报监听](../apps/space-data/monitor/activity/reports.rs)先订阅统计目录的文件名、大小、写入时间变化，再核对文件清单。目录订阅在同一路径的连续写入间复用，监听和重试等待均由异步任务负责。读取路径和文件清单时才借用工作线程。连续写入与替换合并 500 毫秒，持续输入期间限制为约每 10 秒同步一次。无变化时每 2 分钟复核来源位置和目录，订阅不可用、采集繁忙或需确认采集结果时约 10 秒复查。隐藏读数、移除打字数或机况退出时释放监听。

[侧栏定位](../apps/space-monitor/layout.rs)以主屏竖栏的托盘上沿为基准，应用按钮下沿只限制可用高度。菜单打开期间保留同一托盘最近确认的按钮边界，丢弃菜单期间和旧窗口迟到的测量。平时连续两次确认边界变化，稳定结果跨普通维护周期复用。收到变化或发起重测后，旧结果还有至多 6 秒的容错期，重复失败不延期。按钮位置和让位依据分别确认，菜单期间另行保护。换屏、缩放改变或托盘重建时重新定位。剩余空间不足时分组轮显，只有明确选择固定顶部才使用开始按钮上方的空位。

[自动配色](../apps/space-monitor/paint/contrast.rs)在绘制前复用位图取得当前读数范围的底色。内缩后的区域分为九格，每格在上一帧透明位置中选择靠近中心的一点，只保留位置。至少五个有效点才计算亮度中位数。初次以 122 为分界，之后降到 112 或升到 132，间隔至少 500 毫秒再确认才切换。任务栏、前台菜单或邻近的系统弹出菜单会冻结已确认的字色，读数仍按原间隔更新。取样失败会取消待确认的变化。手选颜色跳过屏幕取色，但仍保存上一帧的透明取样点，切回自动时避开旧字迹。稳态每 3 秒检查底色，明暗变化待确认或首次取样受阻时 500 毫秒后复测，连续取样失败改回 3 秒。画布跟随读数窗口复用，最多缓存 96 个字体句柄。字号先估算再按实际宽度校正。[读数显示](../apps/space-monitor/display.rs)与任务栏外观共用 XAML 宿主全屏判断。即使预览窗口的客户区铺满屏幕，任务栏线程上的宿主或裁剪后仅覆盖局部区域的宿主也不会触发全屏隐藏。机况仍按原频率更新，弹窗覆盖部分由系统合成。全屏隐藏期间跳过文字格式化、取色、绘制和图层提交，退出时先绘制最新数据。

[自动让位](../apps/space-monitor/layout/space.rs)参考 [TrafficMonitor PR #2454](https://github.com/zhongyang219/TrafficMonitor/pull/2454) 的通知区外边距方案。[按钮读取](../crates/monitor-win/buttons.rs)只缓存 UIA 矩形，区分最后一个应用底边、TrayNotifyWnd 外框和首个实际托盘按钮。外框会随间距移动，读数底边以实际托盘按钮为准。在主屏右侧竖栏，居中按钮组增长一项时，下沿预计移动半个按钮高度。机况用开始按钮高度估算该位移。余量小于该值时，按当前字号、行距和上下留白提前申请边距。首次估算扣除拥挤状态下的估计空隙（57 DIP）与托盘自身留白。连续两次确认才调整，行数始终按实际按钮边界计算，预留不足时继续补齐缺口。限于开始按钮上方可用高度、任务栏高度的四分之一和 360 个物理像素。首次未申请间距时记录实际托盘按钮与外框的原始偏移，后续比较净位移，允许 3 个物理像素舍入误差。恢复居中且仍能多放一个按钮时归还托盘边距。同一托盘的开始按钮移动或外框按本次申请移动时，若整页仍放得下，最长复用 350 毫秒的定位结果等候实测。尚未让位时先按居中位置估算按钮底边，实测返回后立即使用实测值。预留期间整页高度限制在最低高度加一个物理像素内，避免按钮移除动画使读数上下跳动。托盘、宽度或 DPI 变化时重新测量。[读数事件](../apps/space-monitor/layout/events.rs)仅对已确认的任务栏线程订阅位置变化。前台切换或移动、调整大小结束后约 60 毫秒复核全屏，任务栏及其子窗显隐、重排和移动按 150 毫秒合并。没有相应通知的同一窗口全屏切换，靠显示刷新和已有的维护周期复核，正常最长约 2 秒。首次确认新增预留和刚启动连接时，约 60 毫秒后复测，连接尚未就绪则恢复正常间隔。重排期失效的测量也可在这段限时内提前复核。其他间距调整中约 400 毫秒复测，两类任务栏订阅有效且结果稳定时约 30 秒复核一次。订阅不完整或自动让位依据不全时约 3.75 秒复测。等待测量结果另设 2 秒期限，过期回复丢弃。有让位请求时最迟约 700 毫秒续期，续期本身无需发起新的按钮测量。读数窗口属性 `SpaceMonitor.Probes` 记录测量请求次数，`SpaceMonitor.Frames` 记录实际提交成功次数，两者不含读数。配置字段和 place 编号保持兼容。

[构建脚本](../scripts/layout.py)用[独立 Cargo 工程](../crates/monitor-win/xaml/Cargo.toml)生成无第三方依赖的 cdylib。组件源码修订号和 DLL 的 SHA-256 分开校验。控制端与组件共享修订号，SpaceMonitor 的 PE 段 `.layout` 记录由 64 个十六进制字符表示的 SHA-256 摘要。[交付校验](../scripts/editions.py)读取该段并核对 Cargo 输出目录中的 DLL，桌面包保留同一文件。运行时只读校验同目录文件，保持句柄到连接完成，缺失或不匹配时提示并退回当前空间。组件在 Explorer 会话期间常驻，控制端检查进程、任务栏所属线程、协议和源码版本。发现不兼容的旧组件时不接管，待下次登录或资源管理器自然重启。

[后台连接](../crates/monitor-win/xaml/mod.rs)只接受系统 Explorer 的主任务栏。缺少已知 XAML 宿主时跳过连接。单轮最多尝试 256 个候选端点，同一进程、任务栏和宿主连续两轮都未找到后停止搜索。连接中断或第一次未收到界面通知不视为永久不支持。布局申请失败时等待 30 秒，期间按可用空间轮显。

外观和让位按需发起连接，先连接的一方同时为另一方准备消息窗口。宿主在锁内复核当前任务栏线程，避免并发建立两次连接。[共用的 XAML 订阅](../crates/monitor-win/xaml/tap_core.rs)使用 Windows 敏捷引用跨线程传递 COM 服务，在初始化 WinRT 的工作线程订阅。任务栏线程在首次回调里同时建立两个消息窗口，分别查找 SystemTrayFrameGrid 和任务栏背景、分隔线。两项查找都完成后停止订阅，先匹配的一项可以立即工作。只缓存弱引用，按各自租约决定是否改动界面。查找最多等待 6 秒，退出时解除查找占用。对象被移出界面或弱引用失效时，尝试还原旧对象并丢弃它对应的边距，当前租约至多再查一次。新对象只使用自己的原始边距。[间距处理](../crates/monitor-win/xaml/layout.rs)在申请变化时立即更新，持有间距时每 500 毫秒检查状态。正常退出或隐藏时显式归还，心跳中断 1.8 秒后在下一次检查恢复并停表。发现其他程序已经改写边距时不覆盖。

[采样与提醒](../apps/space-monitor/runtime.rs)读取所选接口、系统 CPU 和内存，以及[传感器](../crates/monitor-win/hardware.rs)最近的有效读数。[汇总](../crates/monitor-core/book.rs)按本地日期和小时累计，跨整点按时长分配，保留整数余量。长间隔的有效字节只进日总量。每项只统计实际有读数的时长、加权和和峰值。监控使用原有 Store 单写事务，收到提交确认才丢弃内存增量。备份游标包含独立的监控修订号。

[硬件需求](../crates/monitor-core/config.rs)合并可见任务栏项目、温度提醒、分组历史和机况概览。只有机况页的 `Dashboard` 续约 6 秒，摘要和外观页不唤醒额外硬件。进入机况时立即取代尚在等待的摘要请求。新旧设置默认保留全部硬件历史，变更只影响以后的累计。CPU 温度、显卡、硬盘温度独立决定，显卡负载和温度也可单独读取。无需求即停止对应查询，全部停止时关闭请求通道。[采样协调](../crates/monitor-win/hardware/sampler.rs)复用机况节拍，稳定时 CPU 温度和显卡最快 2 秒一次，盘温最快 10 秒一次。一次只允许一项采集请求在途，不追赶错过的节拍，超过 20 秒的结果失效。硬件线程拥有并释放驱动接口，关闭时有限等待，驱动超时不阻挡汇总提交。

[机况采样线程](../apps/space-monitor/runtime/sensors.rs)保留下一次常规计量的绝对时间。需求变化和驱动完成都会唤醒它。只为硬件而醒时，按最新需求逐项保留有效读数，只在任务栏用到的值变化时通知文字窗口，不额外读取网卡、记历史或运行提醒。重复续约只延长到期时间。额外需求到期时单独收回，多项需求同时存在时继续供给仍在使用的部分。

[设置通道](../crates/transport/lib.rs)先验证调用程序和消息长度。命令仍按顺序处理，只有需要新硬件读数的首次概览回复可以单独异步等待。驱动完成后立即取值，最多等约 600 毫秒，超时先回已有数值，迟到的数据由可见面板约 2 秒一次的正常刷新取得。缺少相应传感器时仍显示空缺。慢驱动不会占着设置锁或阻止下一条命令。

[网卡选择](../apps/space-monitor/meter/network.rs)依据 [MIB_IF_ROW2](https://learn.microsoft.com/windows/win32/api/netioapi/ns-netioapi-mib_if_row2) 的连接状态和硬件、过滤层标记筛选物理接口。多张候选卡按默认路由与接口代价之和排序，同等条件优先沿用当前接口，再比较累计字节。手选仍以 LUID 为准。断连、切换和计数回退均放弃跨界速率。驱动描述为 Meta Tunnel 的虚拟接口 在应用记录开启时作为单独的虚拟网卡对照，显示固定标签，不保存自定义接口名。

[进程统计](../crates/monitor-win/process_network.rs)按当前用户的查询权限动态探测 Windows 的 `ProcessNetworkIoCounters` 和 [PROCESS_NETWORK_COUNTERS](https://ntdoc.m417z.com/process_network_counters)。这是随系统版本变化的原生接口，返回状态或结构长度不符时停止使用该次计数，无法支持时单独标记应用统计不可用。应用按规范化路径的摘要分组，持有句柄识别退出和 PID 重用。仅缓存明确的权限拒绝，PID 消失立即清除，最长约 15 秒后重试。两次采样间同号复用仍可能短时间漏计。启动、恢复、超长间隔重新取基准。进程名匹配的代理及明确识别的虚拟网卡单列，均不参与整机汇总。历史只包含 [小时增量](../crates/monitor-core/apps.rs)，不保存 PID、完整路径、网络地址、端口和报文。

[采样线程](../apps/space-monitor/runtime.rs)在每次常规采样后检查提交期限，计时满 15 秒或本地日期变化就通知提交线程并重新计时。队列长度为 1，只合并唤醒通知。提交线程在锁内取走待写批次，释放锁后再等待 SpaceData 确认。写入期间新采样另行累积，旧批确认后再取。最后一次采样结束时关闭唤醒端，提交线程依序收尾，失败再试一次。故障持续到退出时，重启只能恢复已暂存或已入账的数据，内存中未暂存的损失可能覆盖整个故障时段。机况窗口按通知与维护期限读取快照，遇到锁忙约 50 毫秒后重试。设置请求串行校验，保存、枚举网卡在共享锁外执行。心跳和写入仍共用匿名管道。[离线备份与在线快照](../apps/space-data/maintenance.rs)共用 SQLite 备份与完整性校验。离线备份、迁移写入前若发现 Runtime/SpaceMonitor.pending，保留原件并停止操作，交由正常服务按收据重放。在线定时备份只读取快照中已提交的记录，未提交批次仍由原写入流程处理。写入端只取得本次新建临时文件的清理权。重命名成功后，清理责任转交给提交和重放流程。

主面板的[历史汇总](../apps/space-data/devices/view/panel_cache.rs)按服务实例保存。每次读取当天数据和来源修订，跨日、历史修订或来源重置后重算。涉及外来设备时继续使用原有合并查询。缓存不写入数据库。

[本机扩展 v1](../apps/space-data/monitor/schema.sql)随 v4 库备份，未扩展的旧库仍能校验与恢复。`monitor_history` 按来源分开保存日基数、独立版增量和无法分时的字节。`monitor_hours`、`monitor_metrics` 按小时保存新增记录。[应用扩展](../apps/space-data/monitor/application.sql)的 `monitor_app_coverage` 和 `monitor_apps` 随同一小时事务提交，共用批次收据。已观测的零流量小时只记覆盖时长。`monitor_days` 按日合并，没有有效网卡读数时流量字段为空。`monitor_meta` 保存设置、通知日期、导入校验、独立修订号和最后提交时间。详见[交接步骤](jilu.md#机况)。设备文件和评分口径保持原样。

### 词云刷新和导出

点「刷新」或按 F5 时，网页通过 `POST /api/words/refresh` 提交独立任务。服务合并正在进行的请求。带 `wait=1` 时先等最多 250 毫秒，慢任务改用最长 5 秒的状态长轮询，结束即返回。导出确认也会调用 [words::sync](../apps/space-data/words.rs)。普通页面读取、定时备份、检查目录和导出预览都不执行分词。

已显式关联清风的日用版先只读检查 `pending_segments` 的批次编号，释放句柄后经 [扩展桥接](../apps/space-data/words/bridge.rs) 启动固定程序。每日词云 1.0 使用 `daily-wordcloud.exe worker`，匿名管道只传处理命令和有限长度的协议 2 回执，空闲 60 秒退出。旧 0.3.0 仍用 `runtime/python.exe` 执行 `main.py process`。命令路径固定，禁止目录联接，不经过命令解释器。清风扩展按原日期分词，事务内更新 `daily_words` 和相应的待处理记录。迹录核对回执或旧进程退出状态以及原批次是否处理完毕，随后重新打开源库。[增量同步](../apps/space-data/words/incremental.rs) 读取同一快照中的来源、修订号和日期标记。首次、来源变化、修订回退或标记缺失时全量核对，平时只替换变动日期。日期随机标记能识别相同修订号的不同分支。副本与游标同一事务提交，游标不导出。旧扩展仍走全量同步。新批次保留到下次刷新。失败时使用上次成功副本，页面区分分词和同步失败。

## 两个独立窗口

空格＋F2、F3 和 F7 经 [native.rs](../apps/space-tome/native.rs) 查找同路径的窗口，已有窗口接收切换消息，否则启动配套程序。布局还核对窗口上的模式属性，缺失或不匹配时跳过。改动属性、窗口类或消息编号时，同时核对主程序和[布局窗口](../apps/space-layout/main.rs)，否则再次按 F7 可能找不到已有窗口。

### 便笺的标签、栏和文件

[工作区](../apps/space-notes/workspace.rs)里的 `active_tab` 指当前标签，`active_pane` 指该标签中的当前栏。两者写入旧会话格式时仍然分别使用 `active`。窗口是否处于前台由 `window_active` 单独表示。

| 想改什么 | 先看哪里 |
| --- | --- |
| 关闭标签、替换栏、共享文档 | `Session::plan_tab_close` 先算出失去最后一个引用的文件和关闭后的目标标签。[文档管理](../apps/space-notes/documents.rs)负责确认、加载和切换。取消、选择保存但写入未完成，或目标无法打开时，原标签仍在。 |
| 顶栏与指针 | [窗口排版](../apps/space-notes/frame.rs)移动编辑器后清空旧区域。点击早于重绘时，按当前尺寸和 RichEdit 实际行位重建[顶栏与标签](../apps/space-notes/toolbar.rs)、段号、滚动条、查找栏或速查页的点击区域。重建与绘制共用排版过程。[指针](../apps/space-notes/pointer.rs)处理悬停、捕获与拖动，[滚动条](../apps/space-notes/scroll.rs)将原生滚动范围映射到各栏的自绘滑块。 |
| 菜单与快捷操作 | [菜单](../apps/space-notes/menus.rs)管理文件、自由标签、分栏、字号、背景、更多选项和正文右键。[操作分派](../apps/space-notes/actions.rs)处理保存、切换、查找和翻页。[速查页](../apps/space-notes/guide.rs)与正文使用各自的滚动位置。 |
| 保存与恢复 | Ctrl＋S 只保存当前栏。多个标签引用同一文件时共享一个编辑器和撤销记录。[主窗口](../apps/space-notes/main.rs)排队并处理写入结果，[写入线程](../apps/space-notes/store.rs)按原始字节检查磁盘冲突。草稿用于中断恢复，会话保存标签和阅读位置。 |
| 正文与表格定位 | [编辑控件](../apps/space-notes/edit.rs)、[段落格式](../apps/space-notes/paragraph.rs)与[表格](../apps/space-notes/grid.rs)共用 RichEdit 的 UTF-16 偏移。[纸张与行内底纹](../apps/space-notes/canvas.rs)只影响显示。 |

### 布局的启动与复核

安装版主程序的[启动布局](../apps/space-tome/host/launch.rs)与自动归位独立。首次启动按当前 WTS 会话和登录时间写入 Runtime/layout-session，未开启方案时也记录，重启不重复拉起。实际执行在后台线程中等待工作区稳定并逐项启动。手动启动时，面板先保存选择，主程序核对编辑器窗口类、程序路径、运行模式和一次性窗口属性，从本机配置重读方案并校验内容标记。消息不接受可执行路径或参数。普通窗口直接按路径和窗口类匹配，OneCommander 仅对特定 WPF 窗口类末尾的 GUID 做归一化。

工作线程按窗口身份复核可见矩形。最小化前将屏幕坐标转换到 WINDOWPLACEMENT 工作区坐标。只剩待还原窗口时等待事件，首次还原后重算边框，拖动或销毁时取消。Runtime/layout-result 保存最近一轮方案标记和逐项结果，不写入窗口标题、路径和启动参数。关闭面板不影响复核。再次启动布局会终止上一轮。测试由 [layout_station.py](../tests/layout_station.py) 在隔离日用窗口站执行。

### 布局的匹配与移动

[窗口枚举](../crates/layout-core/native.rs)取得候选，[匹配逻辑](../crates/layout-core/model.rs)生成恢复计划。先解决所有重名选择，再移动和核验，取消选择不会移动窗口。[配置读写](../crates/layout-core/store.rs)保留 v1 INI 兼容，示例和真实布局分文件保存。可选的 Precise、Edges、Auto 缺失时分别为旧外框、无贴边和关闭。Edges 的左、右、上、下位值为 1、2、4、8。

布局保存时若启用的记录变化，按路径、窗口类和桌面标记通知本体。RELOAD_LAYOUT 不携带路径，本体只重读自己资料目录的配置。[自动归位](../apps/space-tome/host/placement.rs)与主消息循环同线程，只在存在启用项时订阅窗口创建、销毁、显示和开始移动事件。定时器只在等待新窗口稳定和复核期间工作。程序路径和窗口类均须匹配，自动归位不激活窗口。

## 设备来源和迁移

桌面程序和网页分别写到 `target/Desktop/` 与 `web/dist/Desktop/`。运行专项测试和打包前，[构建检查](../scripts/editions.py)核对 PE 的 `.space` 段、网页和无脚本渲染模块。键盘默认使用标准 108 键，显式导入的[配列](../crates/storage/keyboard.rs)仅对本机生效。若修改按键行为，请同时检查[快捷键状态机](../crates/core/engine.rs)、[窗口](../apps/space-tome/view.rs)、[原始采集](../crates/core/aggregate.rs)和[网页显示](../web/src/shared/device-profile.js)。

- [设备扩展 v1](../apps/space-data/devices/schema.sql) 和原 v4 表在同一 SQLite 库。主机启用时把规范化的历史记录固定在 `anchor` 下，原采集表保留。键鼠和空格在主机本地包含基准，分开看时取差额，全部查看时原表只读一次。新电脑仅包含统计历史，采集表为空。`app_state.device_replica` 区分资料组角色，与程序版本无关。每台电脑使用独立随机编号，当前本地记录的所有者由 `device_workspace.local` 决定。
- [records.rs](../apps/space-data/devices/records.rs) 生成每日或每周统计与摘要。[view.rs](../apps/space-data/devices/view.rs) 按日期和设备读取分项，[combine.rs](../apps/space-data/devices/combine.rs) 汇总原始指标并应用冲突决定。网页、无脚本摘要、预览共用相同规则。导入、撤销、更名和冲突选择会失效旧版增量游标。
- [exchange.rs](../apps/space-data/devices/exchange.rs) 管理有体积限制的 `.jilu`，校验版本、规范化内容、日期范围、资料组、修订链与压缩内容。不同日期或分类独立修订。相同设备编号的同日分叉需要核对，撤销仅改变批次有效性。摘要用于检查传输损坏，文件没有密码或数字签名，只接收本人生成的文件。
- [window.rs](../apps/space-data/devices/window.rs) 负责控件、文件选择和人工确认。[后台任务](../apps/space-data/devices/window/task.rs)串行处理预览、刷新、导入导出和写入。进度与结果经通道返回，窗口消息只负责唤醒。窗口线程继续处理绘制和查询，忽略重复操作及关闭请求，完成后只恢复操作前可用的控件。
- `space_platform::window` 的资源守卫在创建窗口或子控件失败时也负责收尾。窗口先于字体和窗口类销毁，成功初始化的 COM 在同一线程释放。窗口资源释放后才显示启动错误或返回取消退出码。身份处理已经提交、常驻服务恢复未确认时保留专门提示。
- [runtime.rs](../apps/space-data/devices/runtime.rs) 只控制同一安装目录的常驻程序。主程序收到过期的 `STOP_FOR_TRANSFER` 会忽略它。正常退出后再取服务锁，异常退出或存在待提交记录时中止迁移。操作完成或发生错误后，先释放服务锁，按原暂停状态恢复原先在运行的主程序，再通过对应资料的记录管道确认写入就绪。恢复检查最多等 7 秒，探测前后均核对本体存活、桌面标志和两项暂停状态。已完成写入但无法确认重启时单独提示。
- 预览使用回滚事务，正式操作经 [maintenance.rs](../apps/space-data/devices/maintenance.rs) 备份、重新计算预览并核对、检查完整性后提交。使用说明见[设备迁移](devices.md)。

## 程序包与设备初始化

[构建入口](../build.ps1)将程序、网页和许可文件交给[打包脚本](../scripts/pack.py)。[程序包生成器](../scripts/portable.py)从校验过的清单中选取文件，将本体和两个辅助工具放在根目录，其余程序按模块放入 `Modules/`。同一份 ZIP 用于安装和更新，仅带一次性请求和使用说明，不含个人资料。普通打包入口不接受数据库参数。

在「新电脑」中确认后，主机把已核对的统计写入新建的临时目录，创建空白个人设置，校验后再以独占方式将目录命名为 `Profile`。新电脑第一次启用时，服务先在事务内生成新的设备编号，再开始记账。机器识别标记只保存在本机。已使用过的资料目录不作分发模板。[快照工具](../scripts/device_snapshot.py)供隔离测试和离线校验使用。

[设备测试](../tests/SpaceData/devices.py)在独立目录生成合成的主库、词频与初始历史。[迁移实窗](../tests/transfer_station.py)在隔离站内验证新电脑资料生成和导入撤销。测试只使用运行目录内的合成副本，不依赖任何用户的既有归档。旧磁盘格式的同名应用按[离线迁移规则](../scripts/migration/README.md#同名应用)处理。

## 改动从哪里验证

先看[构建说明](../README.md)、[隔离约定](../AGENTS.md)和[测试指南](../tests/README.md)。在 Rust 工程内通过 [build.ps1](../build.ps1) 的 `-Test` 运行常规验证。实窗使用合成资料，剪贴板用例在非交互窗口站串行执行。日用资料和归档均不得用作测试目录。

| 改动 | 优先对照的源码和测试 |
| --- | --- |
| 快捷键和 F1 | [操作表](../apps/space-tome/view/guide.rs)、[视图入口](../apps/space-tome/view.rs)、[左右空格与模式回放](../tests/shortcuts.rs)、[隔离日用联测](../tests/daily_station.py) |
| 成对标点、便笺编辑、表格 | [选区验证](../tests/pairs_station.py)、[便笺实窗](../tests/space_notes_desktop.py)、[表格与粘贴](../tests/grid_station.py) |
| 窗序 | [窗序实窗测试](../apps/space-layout/tests.rs)和匹配、配置模块内的单元测试 |
| 统计入账、写作和网页 | [入账与断线重试](../tests/SpaceData/navigation.py)、[写作冲突与备份](../tests/SpaceData/storage.py)、[增量刷新](../web/tests/incremental.mjs)、[浏览器联测](../tests/SpaceData/chrome.py) |
| 查询范围和性能 | [查询实现](../apps/space-data/queries.rs)、[合成数据性能对照](../tests/SpaceData/performance.py)，由 `-Performance` 选项启用 |
| 离线资料转换 | [目录与库名迁移](../scripts/migration/space_profile.py)、[历史应用标识](../scripts/migration/names.py)、[离线格式转换](../scripts/migration/convert_profile.py)、[离线副本与 WAL 验证](../tests/SpaceData/frozen.py) |

## 声音活动

[SpaceData](../apps/space-data/space_sound/mod.rs) 在日用交互环境由主程序拉起后维护单独的只读 MTA 线程，复用 Core Audio 封装，混音弹窗仍按需创建和释放自己的接口。每 10 秒检查锁屏状态、默认输出与总电平，仅在有信号时枚举会话，为有声且未静音的会话解析进程。每轮释放会话接口。通过配置代数丢弃过期采样。暂停或锁屏释放设备，不创建音频流。

[时段聚合](../apps/space-data/space_sound/tracker.rs)以本地日和半开秒区间表示。连续发声采样跨度达到 10 秒后才展示和保存。同一应用后续在 30 秒内再次发声，更新至本次采样时刻，期间保留空隙时长，末尾不外推。两轮相距超过采样周期加两秒容差时断开观测。SpaceData.db 新增 sound_spans 和 sound_options。空应用名代表有效观测区间。每分钟、换日与正常退出时通过现有写队列提交，以日期、程序名、起秒为键延长结束时间。提交失败保留待写数据重试，积压达到 4096 段时暂停采样。sound_update 纳入备份变化判断。仅本机查询，不参与设备交换、输入明细或评分。分时对照复用已有按键和清风汇总，无逐键关联。[使用口径](jilu.md#声音活动)。

## 剪藏

[本体](../apps/space-tome/clip/mod.rs)提供统一入口和可配置键位。日用主机首次明确开启后才创建剪贴板监听器。键控线程只匹配缓存的前台程序和组合键，以有界消息向后台提交动作。监听线程读取 Windows 已发布的格式，随即释放剪贴板。文件读取、缩略图、检索与回放在工作线程执行，暂停时关闭监听。

格式快照、私密标志判断、分阶段复制合并和格式指纹复用了 [QcClip 的 Apache-2.0 代码](../vendor/qcclip/ORIGIN.md)。SpaceTome 按本机显示与回放需要转换内容。原图和富文本走带长度限制的二进制帧，通过双方核验可执行路径的专用命名管道传给 [SpaceData](../apps/space-data/clip.rs)。不走网页接口。每次写入在独立 SQLite 连接上提交后应答，内容库不可用时只向剪藏报告失败。主库、键迹队列与旧数据库结构均保持独立。

[表情与符号](../vendor/qcclip/PICKER.md)取自同一版本的 QcClip，生成后编入本体。表情按需解码可见字形，输入时经过目标窗口和进程核验，沿用键控的 Unicode 输入。工作线程管理两组最近使用的字符。文匣作为剪藏的收藏区，SpaceNotes 的旧日用入口只做转发。手动复制走剪藏自己的发布窗口，避免把取用的内容再录入历史。

[文件列表](../apps/space-tome/clip/files.rs)保存一份路径清单和检索文本，取用时重建 CF_HDROP 及 Unicode 文本，不还原移动操作。图片文件的快照单独保存。[图片存储](../apps/space-data/clip/packed.rs)参照 [QcClip 的无损压缩规则](https://github.com/mosheng1/QcClip/blob/68163743b7f9a6fbd327d832106668656af0954e/src/services/storage/raw_blob.rs)，保留原始编码，4 KiB 以上的图片格式尝试 Zstandard 级别 3。含校验头仍更小时，以带版本前缀的格式名写入同一个 SQLite 库，取用时限制解压长度并校验 SHA-256。剪贴板中的 PNG 按原编码保留。

[收藏存储](../apps/space-data/clip/collection.rs)将旧文匣的标签编号、顺序、星标和全文一次性导入。迁移标记与导入在同一事务内提交，保留旧文件。合并设置中的标签索引 `SpaceClipTags.json` 只发布编号、名称和条数，启动器保留原有项目标识。剪藏历史、收藏、分组与独立位置分别解除引用，无其他引用后才能回收正文。手写短语变更不会修改独立位置存入时的快照。

[多选](../apps/space-tome/clip/ui/batch.rs)使用内容编号。工作线程按当前筛选顺序准备一次粘贴或[拖放](../crates/platform/com/drag.rs)，窗口线程在放开内部借用后进入系统拖放或文件夹选择。导出只读取本机已保存的 PNG，新文件以独占创建避免覆盖。

内容库位于 `Profile/Data/SpaceData/SpaceData.Clipboard.db`，包括原文索引、格式字节、缩略图、历史位置、收藏、分组、独立位置及取用信息。列表按页返回元数据与缩略图，详情和粘贴取单条原文。剪藏尚未向迹录传递长期活动统计。功能边界和数据限制见[剪藏说明](space-clip.md)。

[剪藏清理](../apps/space-data/clip/retention.rs)遵循[常驻开销与事件驱动](../AGENTS.md#常驻开销与事件驱动)。普通历史只计格式与缩略图，文匣、固定位置和分组不计入。文件路径与链接、富文本一起按文字计量。[连接内计数](../apps/space-data/clip/retention/budget.rs)用 SQLite 临时视图与两行临时表，首次启用时核算，之后随增删、类型和保护关系变化在原事务内更新，回滚也同步撤销。外部修订或计数异常时重新核算。无持久化结构变化。设置成功保存后经剪藏管道通知服务重读，启动与实际清理前也校验本地规则。

[待办合并与让出](../apps/space-data/clip/retention/queue.rs)使用单个异步接收端，没有待办时只等通知或退出。达到上限后，剪藏连续空闲 5 秒才执行，连续请求最多推迟 60 秒，到期仍先完成正在处理的请求。读取、搜索和预览只影响已有待办的空闲时间。前台与后台删除共用单写连接，在每个小批次前检查停止信号及请求代次，遇到新请求先让出。图片和文字分别保留单轮剩余额度，按最近复制顺序从旧到新整条删除，同一事务移除对应全文索引。未超限时不再排队。可中断的文件压缩使用独立连接并释放前台锁。[备份](../apps/space-data/clip/backup.rs)另有自己的调度和连接。

## 资料占用与维护

[数据管理](../apps/space-data/inventory.rs)仅在展开总览「本地数据来源」时统计文件。当前 SQLite 未编入 dbstat，主库不超过 64 MiB 时，在单个读事务中串行获取内存快照，按 [SQLite 指针映射](https://www.sqlite.org/fileformat2.html#ptrmap)归集表、索引和溢出页。不支持页映射或超出内存预算时显示总量和记录数，各分类字节数留空。预览和导出仅允许固定查询与列，排除词语、备注、路径及原始载荷。主库变化读取本地完整快照目录。合并设置后额外汇总剪藏、便笺、设置的容量和各类备份版本数，个人版本库的物理大小已包含在备份目录中。

[回执整理](../apps/space-data/receipts.rs)由日用服务启动和原有半小时维护任务触发，每个本地日期至多成功一次。与输入提交共用事务队列，按批次日期保留当日和前一天。排除 Pending 内的 json 及未完成改名文件。归并早期回执时只连接连续的序号，归并与删除、当天标记同事务提交。接收端先查完整摘要，已归档序号因无法验证旧字节而拒绝再次入账，不伪造确认。未被归并的空位仍可补交。恢复前核对已归档的回执区间。

[离线维护](../apps/space-data/maintenance.rs)只有在明确要求移除截图且已停写并验证备份后才调用。通过有序原图哈希集合的 SHA-256 核对目标，在单个事务中清空 PNG 内容、保留外键、写入移除标记并验证。未登记的图片继续严格核验原始字节摘要。正常启动、网页和定期整理不会触发图片删除。
