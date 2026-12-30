param(
  [string]$ExePath = "$env:LOCALAPPDATA\Programs\Drop\drop-desktop.exe"
)

if (-not (Test-Path $ExePath)) {
  Write-Error "Drop executable not found at '$ExePath'. Pass -ExePath <path-to-drop-desktop.exe>."
  exit 1
}

$entries = @(
  @{ Key = "HKCU:\Software\Classes\*\shell\ShareWithDrop"; Label = "Share with Drop"; Arg = "%1" },
  @{ Key = "HKCU:\Software\Classes\Directory\shell\ShareWithDrop"; Label = "Share with Drop"; Arg = "%1" },
  @{ Key = "HKCU:\Software\Classes\Directory\Background\shell\ShareWithDrop"; Label = "Share folder with Drop"; Arg = "%V" }
)

foreach ($entry in $entries) {
  New-Item -Path $entry.Key -Force | Out-Null
  Set-ItemProperty -Path $entry.Key -Name "(Default)" -Value $entry.Label
  Set-ItemProperty -Path $entry.Key -Name "Icon" -Value "$ExePath,0"
  $cmdKey = "$($entry.Key)\command"
  New-Item -Path $cmdKey -Force | Out-Null
  Set-ItemProperty -Path $cmdKey -Name "(Default)" -Value "`"$ExePath`" --share `"$($entry.Arg)`""
}

# Create SendTo shortcut for convenient multi-file selection
$sendTo = Join-Path $env:APPDATA "Microsoft\Windows\SendTo\Drop.lnk"
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($sendTo)
$shortcut.TargetPath = $ExePath
$shortcut.Arguments = "--share"
$shortcut.IconLocation = "$ExePath,0"
$shortcut.Save()

Write-Host "Installed 'Share with Drop' in Windows File Explorer context menu and SendTo!" -ForegroundColor Green
Write-Host "Note: On Windows 11, click 'Show more options' (or press Shift+F10) when right-clicking."
