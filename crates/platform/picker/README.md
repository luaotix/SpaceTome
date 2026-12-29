# Windows 取色模块

[mod.rs](mod.rs) 移植自 [JFLib 0.2.2 的 Windows 实现](https://github.com/JFLibrary/JFLib/blob/61fa5c0aabc9e193f12676f84ac3d5b935fa57e1/lib/plat/win_screen.rs)，取用提交 `61fa5c0aabc9e193f12676f84ac3d5b935fa57e1`，上游文件的 Git blob 为 `0530d339b280be69c30e76338f17a739fb201d6a`。作者 Jakob Freund。本项目选用 [MIT 许可](LICENSE-MIT)，交付时由 [pack.py](../../../scripts/pack.py) 附入 Shared/licenses/JFLib-MIT.txt。

| 上游代码 | 这里的处理 |
| --- | --- |
| [Dib 与 virtual_rect](https://github.com/JFLibrary/JFLib/blob/61fa5c0aabc9e193f12676f84ac3d5b935fa57e1/lib/plat/win_screen.rs#L199-L286) | 保留自上而下的 32 位 DIB、抓取、BGR 读值与释放过程。改用 windows-sys 声明，补充尺寸、选入位图检查和抓取后的 GDI 同步。 |
| [Overlay 和 pick_start](https://github.com/JFLibrary/JFLib/blob/61fa5c0aabc9e193f12676f84ac3d5b935fa57e1/lib/plat/win_screen.rs#L320-L414) | 由本体现有的窗口线程分派消息。用线程局部存储代替 JFLib 的全局锁，结果交给本体的复制回调，取消时不复制。 |
| [mag_rect、paint 与 moved](https://github.com/JFLibrary/JFLib/blob/61fa5c0aabc9e193f12676f84ac3d5b935fa57e1/lib/plat/win_screen.rs#L416-L495) | 保留九乘九放大、旧区和新区失效。加入像素网格和中央白框，下方紧接小色样、色值和 X、Y 坐标，按显示器缩放和靠边翻转，复用位图、阴影、裁剪区域和字体。 |
| [pick_proc](https://github.com/JFLibrary/JFLib/blob/61fa5c0aabc9e193f12676f84ac3d5b935fa57e1/lib/plat/win_screen.rs#L497-L570) | 保留系统十字光标、鼠标与方向键处理、Enter、Esc、关闭清理。空格留给键控，保留原工具的 Tab 格式切换和滚轮调节。 |

[本体](../../../apps/space-tome/view/picker.rs)负责主面板收起、请求取色和写剪贴板。显示与复制共用本模块的 value 函数。坐标由截屏内的像素位置加上虚拟桌面原点得到，允许负值，不写入剪贴板。更新上游时按表中范围比较实现。无需 JFLib 的运行时、外部程序或新增托盘。

用 `cargo test --offline --locked --target-dir target/Desktop -p space-platform --lib picker::` 核对合成图中央、四角、负坐标与四档放大倍率下的文字宽度，临时绘制 jflib-picker-*.bmp、grid-*.bmp 和 coords-small-*.bmp。用 `./build.ps1 -TestPanel` 检查隔离窗口站下的输入、剪贴板与反复打开。性能数据取 60 次预热后的 600 次同步移动及绘制，包含跨进程消息往返，未计入硬件鼠标和显示合成延迟。
