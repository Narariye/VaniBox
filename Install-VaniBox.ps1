$ErrorActionPreference = "Stop"

$sourceDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$installDir = Join-Path $env:LOCALAPPDATA "Programs\VaniBox"

Write-Host "=== VaniBox Setup ===" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $installDir | Out-Null

$exeSrc = Join-Path $sourceDir "VaniBox.exe"
$dllSrc = Join-Path $sourceDir "WebView2Loader.dll"

if (-not (Test-Path $exeSrc)) {
  Write-Error "VaniBox.exe was not found in $sourceDir"
  exit 1
}

Copy-Item -Force $exeSrc (Join-Path $installDir "VaniBox.exe")
if (Test-Path $dllSrc) {
  Copy-Item -Force $dllSrc (Join-Path $installDir "WebView2Loader.dll")
}

# Create Desktop & Start Menu shortcuts
$ws = New-Object -ComObject WScript.Shell
$exeDst = Join-Path $installDir "VaniBox.exe"

foreach ($scPath in @(
  (Join-Path ([Environment]::GetFolderPath("Desktop")) "VaniBox.lnk"),
  (Join-Path ([Environment]::GetFolderPath("StartMenu")) "Programs\VaniBox.lnk")
)) {
  $sc = $ws.CreateShortcut($scPath)
  $sc.TargetPath = $exeDst
  $sc.WorkingDirectory = $installDir
  $sc.Save()
}

Write-Host "[OK] VaniBox installed to $installDir" -ForegroundColor Green

# Check if VB-Cable is already installed
$hasVbCable = Get-CimInstance Win32_SoundDevice | Where-Object { $_.Name -match "VB-Audio|CABLE" }
if ($hasVbCable) {
  Write-Host "[OK] VB-Audio Virtual Cable is already installed." -ForegroundColor Green
} else {
  $vbSetup = Join-Path $sourceDir "VBCABLE_Setup_x64.exe"
  if (Test-Path $vbSetup) {
    Write-Host "Running VBCABLE_Setup_x64.exe (Administrator permission required)..." -ForegroundColor Yellow
    Start-Process -FilePath $vbSetup -Verb RunAs -Wait
  } else {
    Write-Host "VB-Audio Virtual Cable not detected. Opening official download page..." -ForegroundColor Yellow
    Start-Process "https://vb-audio.com/Cable/"
  }
}

Write-Host "Launching VaniBox..." -ForegroundColor Cyan
Start-Process -FilePath $exeDst
