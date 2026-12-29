; 可选的旧入口。开机快捷方式直接启动原生程序。
DetectHiddenWindows true
WinSetTitle("SpaceTome Launcher", "ahk_id " A_ScriptHwnd)
bin := A_ScriptDir
profile := A_ScriptDir "\Profile"
if !FileExist(profile "\.space-rust-daily-v1") || !FileExist(bin "\SpaceTome.exe") || !FileExist(A_ScriptDir "\Modules\SpaceData\SpaceData.exe") {
    MsgBox("未找到 Rust 日用资料或程序，已停止启动以保护已有数据。", "SpaceTome")
    ExitApp 1
}
Run('"' bin '\SpaceTome.exe" --daily', bin, "Hide")
ExitApp
