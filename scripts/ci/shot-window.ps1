# CI 러너(Windows)에서 제목으로 창을 찾아 그 창만 그림으로 남긴다 — 다른 창에 가려져 있어도 찍힌다.
# 쓰는 곳: .github/workflows/ci.yml의 ui 작업("open the window for real"). 개인 PC에서 돌리는 것이 아니다.
#   powershell -NoProfile -File scripts/ci/shot-window.ps1 -Title "Nexa Link" -Out window-windows.png
# 창을 찾지 못하면 그 사실을 적고 코드 1로 끝난다(그림은 사람이 보는 것 — 판정은 부르는 쪽이 정한다).
param(
    [Parameter(Mandatory = $true)][string]$Title,
    [Parameter(Mandatory = $true)][string]$Out
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class NlinkShot {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
}
"@

# 클래스 이름 자리에 $null을 주면 PowerShell이 빈 문자열로 바꿔 넘긴다(그러면 늘 못 찾는다) — 진짜 null을 준다.
$h = [NlinkShot]::FindWindowW([NullString]::Value, $Title)
if ($h -eq [IntPtr]::Zero) {
    Write-Output "window '$Title': not found. windows that have a title:"
    Get-Process | Where-Object { $_.MainWindowHandle -ne 0 } | ForEach-Object {
        Write-Output ("  {0} (pid {1}) handle={2} title='{3}'" -f $_.ProcessName, $_.Id, $_.MainWindowHandle, $_.MainWindowTitle)
    }
    Get-Process -Name 'nexa-link-ui' -ErrorAction SilentlyContinue | ForEach-Object {
        Write-Output ("  nexa-link-ui pid {0}: MainWindowHandle={1} title='{2}' session={3}" -f $_.Id, $_.MainWindowHandle, $_.MainWindowTitle, $_.SessionId)
    }
    exit 1
}
$r = New-Object NlinkShot+RECT
[void][NlinkShot]::GetWindowRect($h, [ref]$r)
$w = $r.Right - $r.Left
$ht = $r.Bottom - $r.Top
Write-Output ("window '{0}': visible={1} minimized={2} at {3},{4} size {5}x{6}" -f `
    $Title, [NlinkShot]::IsWindowVisible($h), [NlinkShot]::IsIconic($h), $r.Left, $r.Top, $w, $ht)
if ($w -le 0 -or $ht -le 0) { exit 1 }

$bmp = New-Object System.Drawing.Bitmap $w, $ht
$g = [System.Drawing.Graphics]::FromImage($bmp)
$dc = $g.GetHdc()
# 2 = PW_RENDERFULLCONTENT(화면에 합성되는 내용까지).
$ok = [NlinkShot]::PrintWindow($h, $dc, 2)
$g.ReleaseHdc($dc)
$g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "PrintWindow=$ok saved=$Out"
