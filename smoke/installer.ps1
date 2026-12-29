# The installer as a person gets it: install without questions, start the program, see its window, remove it.
#     powershell -File smoke/installer.ps1 <the .exe of the installer> <folder for the pictures>
param([Parameter(Mandatory)][string]$Installer, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$run = Start-Process $Installer -ArgumentList "/S" -PassThru -Wait
if ($run.ExitCode -ne 0) { throw "the installer ended with code $($run.ExitCode)" }
$dir = Join-Path $env:LOCALAPPDATA "GridPin Desktop"
$exe = Join-Path $dir "gridpin-desktop.exe"
foreach ($f in $exe, (Join-Path $dir "LICENSE"), (Join-Path $dir "LIBRARIES.txt"), (Join-Path $dir "uninstall.exe")) {
  if (-not (Test-Path $f)) { Get-ChildItem $dir -Recurse -ErrorAction SilentlyContinue | Select-Object FullName; throw "not installed: $f" }
}
"installed: {0:N1} MB in {1}" -f ((Get-ChildItem $dir -Recurse | Measure-Object Length -Sum).Sum / 1MB), $dir
$links = Get-ChildItem (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs") -Recurse -Filter "GridPin Desktop*.lnk"
if (-not $links) { throw "no line in the Start menu" }
$app = Start-Process $exe -PassThru
for ($i = 0; $i -lt 60 -and -not $app.HasExited -and $app.MainWindowTitle -ne "GridPin Desktop"; $i++) { Start-Sleep -Milliseconds 500; $app.Refresh() }
# a window with a title can still be empty: wait until its screens are drawn, and it must stand inside the screen
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Trial -Name Win -MemberDefinition @"
[StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, out RECT r);
"@
$picture = Join-Path (Resolve-Path $Out) "00-installed.png"
$r = New-Object Trial.Win+RECT
$colours = 0
for ($i = 0; $i -lt 45 -and -not $app.HasExited; $i++) {
  Start-Sleep -Seconds 2
  & (Join-Path $PSScriptRoot "picture.ps1") $picture
  [void][Trial.Win]::GetWindowRect($app.MainWindowHandle, [ref]$r)
  $b = New-Object System.Drawing.Bitmap $picture
  $set = New-Object System.Collections.Generic.HashSet[int]
  # below the title, away from the shadow of the frame
  for ($x = [Math]::Max(0, $r.Left + 20); $x -lt [Math]::Min($b.Width, $r.Right - 20); $x += 5) {
    for ($y = [Math]::Max(0, $r.Top + 50); $y -lt [Math]::Min($b.Height, $r.Bottom - 60); $y += 5) { [void]$set.Add($b.GetPixel($x, $y).ToArgb()) }
  }
  $b.Dispose()
  $colours = $set.Count
  if ($colours -gt 20) { break }
}
"drawn after about $(2 * ($i + 1)) s, colours: $colours"
$area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
"window: $($r.Left),$($r.Top) - $($r.Right),$($r.Bottom); free part of the screen: $($area.Width) x $($area.Height)"
if ($colours -le 20) { throw "the window of the installed program stays empty" }
# the frame of a window has an unseen edge of about 8 pixels on the left, the right and below
if ($r.Top -lt $area.Top - 2 -or $r.Bottom -gt $area.Bottom + 12 -or $r.Left -lt $area.Left - 12 -or $r.Right -gt $area.Right + 12) { throw "the window is larger than the free part of the screen" }
$app.Refresh()
if ($app.HasExited) { throw "the program ended by itself with code $($app.ExitCode)" }
if ($app.MainWindowTitle -ne "GridPin Desktop") { throw "no window: '$($app.MainWindowTitle)'" }
"the window of the installed program: $($app.MainWindowTitle)"
$app.CloseMainWindow() | Out-Null
if (-not $app.WaitForExit(15000)) { throw "the program did not close with its window" }
Start-Process (Join-Path $dir "uninstall.exe") -ArgumentList "/S" -Wait
for ($i = 0; $i -lt 30 -and (Test-Path $exe); $i++) { Start-Sleep -Seconds 1 }
if (Test-Path $exe) { throw "the program is still there after it was removed" }
"removed"
