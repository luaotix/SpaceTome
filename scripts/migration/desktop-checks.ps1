# The test fixture sets $bin and $daily.
function Get-Tools {
    $programs = @('SpaceNotes','SpaceLayout','SpaceData','SpaceMonitor') |
        ForEach-Object { Join-Path $bin "$_\$_.exe" }
    $programs += Join-Path (Split-Path -Parent $bin) "SpaceTome.exe"
    Get-CimInstance Win32_Process -Filter "Name LIKE 'Space%.exe'" |
        Where-Object { $_.ExecutablePath -in $programs }
}
function Get-Endpoint([string]$Folder,[uint32]$Owner) {
    $meta=[IO.File]::ReadAllText((Join-Path $Folder 'Runtime\activity.json')) | ConvertFrom-Json
    $id=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Folder.ToUpperInvariant()))).Substring(0,16)
    if ($meta.url -notmatch '^http://127\.0\.0\.1:[1-9][0-9]{3,4}$' -or $meta.profile -ne $id -or $meta.pid -ne $Owner) {throw 'Incorrect activity endpoint'}
    $health=Invoke-RestMethod -NoProxy -Uri "$($meta.url)/health" -TimeoutSec 3 -MaximumRedirection 0
    if ($health.pid -ne $Owner -or $health.profile -ne $id -or ($Folder -eq $daily -and $health.engine -ne 'rust')) {throw 'Incorrect activity identity'}
    return $meta
}
function Save-CurrentTotals([string]$Origin) {
    $receipt=Invoke-RestMethod -NoProxy -Uri "$Origin/api/activity/checkpoint" -Method Post -Headers @{Origin=$Origin} -ContentType 'application/json' -Body '{}' -MaximumRedirection 0 -TimeoutSec 5
    if ($receipt.confirmed -isnot [bool] -or !$receipt.confirmed) {throw 'No durable flush confirmation'}
}

Add-Type -TypeDefinition @"
using System.Runtime.InteropServices;
public static class SpaceDesktopSwitch {
    [DllImport("kernel32.dll",SetLastError=true)] public static extern bool GetExitCodeProcess(nint h, out uint code);
    [DllImport("user32.dll",SetLastError=true)] public static extern bool PostThreadMessageW(uint id,uint m,nuint w,nint l);
    [DllImport("user32.dll",SetLastError=true)] public static extern bool PostMessageW(nint hwnd,uint m,nuint w,nint l);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern nint FindWindowExW(nint parent,nint after,string cls,nint title);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(nint hwnd,out uint id);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern nint GetPropW(nint hwnd,string name);
}
"@
function Get-DesktopWindow([uint32]$ProcessId) {
    [IntPtr]$hwnd=0
    do {
        $hwnd=[SpaceDesktopSwitch]::FindWindowExW(0,$hwnd,'SpaceTome.Host',0)
        if ($hwnd -eq [IntPtr]::Zero) {return [IntPtr]0}
        [uint32]$owner=0
        [void][SpaceDesktopSwitch]::GetWindowThreadProcessId($hwnd,[ref]$owner)
        if ($owner -eq $ProcessId -and [SpaceDesktopSwitch]::GetPropW($hwnd,'SpaceTome.Desktop.Enabled') -ne [IntPtr]::Zero) {return $hwnd}
    } while ($hwnd -ne [IntPtr]::Zero)
}
function Confirm-Current([System.Diagnostics.Process]$Started) {
    $deadline=(Get-Date).AddSeconds(20)
    $lastCheck='Initial startup'
    do {
        Start-Sleep -Milliseconds 220
        if ($Started.HasExited) {throw "Resident exited $($Started.ExitCode)"}
        try {
            if ((Get-DesktopWindow $Started.Id) -eq [IntPtr]::Zero) {continue}
            $all=@(Get-Tools)
            $service=@($all | Where-Object { $_.ExecutablePath -eq "$bin\SpaceData\SpaceData.exe" -and $_.ParentProcessId -eq $Started.Id })
            if ($service.Count -ne 1) {continue}
            $meta=Get-Endpoint $daily $service[0].ProcessId
            Save-CurrentTotals $meta.url
            $response=Invoke-WebRequest -NoProxy -Uri "$($meta.url)/" -MaximumRedirection 0 -TimeoutSec 4
            if ($response.StatusCode -ne 200 -or !$response.Content.Contains('迹录')) {throw 'Missing statistics home page'}
            $status=Invoke-RestMethod -NoProxy -Uri "$($meta.url)/api/activity/status" -MaximumRedirection 0 -TimeoutSec 4
            if ($status.collectionError) {throw 'Service reported a collection error'}
            return $meta
        } catch {$lastCheck=$_.Exception.Message}
    } while ((Get-Date) -lt $deadline)
    throw "New resident did not pass startup checks. $lastCheck"
}
