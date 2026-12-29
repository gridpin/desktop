# A picture of the whole screen of the Windows machine: smoke/run.mjs and smoke/installer.ps1 call it.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$s = [System.Windows.Forms.SystemInformation]::VirtualScreen
$b = New-Object System.Drawing.Bitmap $s.Width, $s.Height
$g = [System.Drawing.Graphics]::FromImage($b)
$g.CopyFromScreen($s.Left, $s.Top, 0, 0, $b.Size)
$b.Save($File, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $b.Dispose()
