$keys = @(
  "HKCU:\Software\Classes\*\shell\ShareWithDrop",
  "HKCU:\Software\Classes\Directory\shell\ShareWithDrop",
  "HKCU:\Software\Classes\Directory\Background\shell\ShareWithDrop"
)

foreach ($key in $keys) {
  if (Test-Path $key) {
    Remove-Item -Path $key -Recurse -Force
  }
}

$sendTo = Join-Path $env:APPDATA "Microsoft\Windows\SendTo\Drop.lnk"
if (Test-Path $sendTo) {
  Remove-Item -Path $sendTo -Force
}

Write-Host "Removed 'Share with Drop' from Windows File Explorer." -ForegroundColor Yellow
