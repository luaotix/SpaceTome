# 选区包裹

按住空格并触发对应快捷键时，已有选区会被成对符号包住，空选区则插入整对符号并把光标留在中间。遇到无法识别的选区或焦点切换，工具会中止操作，避免替换错误的文字。

| 键位 | G | 9 | [ | ] | U | ' | 反引号 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 符号 | “” | （） | 【】 | 『』 | 「」 | ‘’ | &#96;&#96; |

例如，选中「测试」后按空格＋反引号，结果为 `` `测试` ``。按住反引号不放只包裹一次。写 Markdown 时，选区里的换行和已有标点会原样保留。

## 两条调用路径

- 练习框通过 UI 线程调用 `pairs::preview(edit, pair)`。它只接受本线程的 RichEdit50W 和多行 EDIT，使用控件消息直接操作文本，完全不访问剪贴板，不发送全局按键。
- 桌面快捷键在单独的 STA 线程调用 `pairs::wrap(target, pair, valid)`。主程序用输入版本判断是否有后续按键、鼠标点击或停用操作。执行前复查前台窗口、进程、焦点、选区和时限。超过 1.5 秒后不再发起编辑，该时限无法强行打断已进入的第三方 COM 调用。

[入口](../crates/keys/pairs.rs)按编辑器选择读取方式。Obsidian 的 CodeMirror 可能只把当前段落暴露成对象占位符。[MSAA 和 IAccessible2](../crates/keys/pairs/accessible.rs)先找到获焦编辑器，再核对节点身份、选区端点及行内内容。遇到 Markdown 格式或跨行内容时，只有已确认非空的选区才允许请求编辑器复制原文。遇到空选区绝不试探性复制，避免触发编辑器的整行复制行为。

普通 Edit 与 RichEdit 使用 32 位选区偏移。普通多行 EDIT 的原生撤销可能在替换后清掉整段文字，所以此处分两次在边界插入，正文始终保留。该控件的单步撤销只撤掉最后插入的左符号。RichEdit 和普通单行 Edit 使用一次原生替换。Scintilla 使用自身的窗口消息，遇到多选、矩形选择或只读状态会停止。其余编辑器使用 [UI Automation](../crates/keys/pairs/automation.rs) 的 TextPattern，要求存在一段明确选区或一个确定的光标位置。

[剪贴板处理](../crates/keys/pairs/clipboard.rs)在内存中保存可复制的原格式。复制操作需要新的序号和目标进程的发布窗口，粘贴前再次检查序号。临时粘贴文本带有 Windows 剪贴板历史排除标记。操作中若有其他程序写入剪贴板，优先保留新内容。遇到无法安全复制的私有格式、所有者绘制格式、旧式图元文件或剪贴板忙时会中止。应用自身响应复制命令产生的数据仍由应用及系统管理。

## 在隔离环境复验

在项目根目录内运行以下命令。前两项只依赖项目工具链和 Python，Obsidian 测试还需要已安装的客户端及 Python 的 `websocket-client`。最后两项依次执行，避免同一非交互窗口站上并发使用剪贴板。

```powershell
. ./env.ps1
cargo test --locked --offline -p space-keys --target-dir target/Desktop --lib pairs
python -B tests/pairs_station.py
$env:OBSIDIAN_BINARY = Join-Path $env:LOCALAPPDATA 'Programs/Obsidian/Obsidian.exe'
$env:OBSIDIAN_ASAR = Join-Path $env:APPDATA 'obsidian/obsidian-1.15.1.asar'
python -B tests/pairs_obsidian.py
```

`OBSIDIAN_BINARY` 按本机安装目录填写。`OBSIDIAN_ASAR` 可省略，填写时只复制指定程序包。测试在 `.artifacts/runs/<编号>/.artifacts/pairs-*/` 内创建独立配置、合成库和日志。Python 启动器拒绝可交互窗口站，Rust 测试还会复核窗口站和桌面名称。普通 `cargo test` 自动跳过这两个实窗测试。

## 2026年12月14日反引号验证

标准配列和双空格配列的按键回放均包含反引号和长按。主机隔离练习窗口逐一检查七对符号的选区、空光标和撤销。原生 Edit 和 RichEdit 另测反引号包裹，RichEdit 还通过 UI Automation 读取中文选区并粘贴，核对剪贴板恢复。独立 Obsidian 窗口验证英文、中文选区和空光标，写回仍由测试程序通过 CDP 投递。未在 GitHub 和 Codex 的实际输入框发送按键。

## 2026年12月12日验证结果

- 常规测试 3 项通过，覆盖符号解析、文本与换行保真、未知或失效选区拒绝输出。
- 私有窗口站测试通过。真实单行和多行 Edit、RichEdit50W 覆盖六对符号、空光标、撤销、7 万字偏移、容量上限、取消和密码、只读保护。练习框覆盖跨行、表情符号和剪贴板序号不变。另测 RichEdit 的 UIA 取值与写回、异步复制、旧剪贴板、竞争写入、HTML、RTF、自定义二进制、文件列表和带透明通道的 DIB 恢复。
- 独立 Obsidian 客户端与 1.15.1 程序包使用合成库通过 12 个场景，覆盖全部六对符号、单行和多行 Markdown、中文、反向选区、空光标、等待时切换选区及逐次还原剪贴板。

Obsidian 测试由 Rust 读取和复核真实选区，最后的复制、粘贴与空输入由测试代码通过本机 CDP 投递到隔离实例。此项没有验证日用桌面的全局钩子、实体键盘或 SendInput。Scintilla 只用私有窗口模拟消息协议，尚未在实际 Scintilla 编辑器上验证。不同编辑器对粘贴、富文本样式、撤销及多光标的行为仍须分别确认。
