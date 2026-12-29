$ErrorActionPreference = "Stop"

$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$BackendDir = Join-Path $RootDir "backend"
$FrontendDir = Join-Path $RootDir "frontend"
$DesktopDir = Join-Path $RootDir "desktop"

Write-Host "=== Smart Finder — Local AI Finder Desktop App (Windows PowerShell) ==="

$VenvPython = Join-Path $BackendDir ".venv\Scripts\python.exe"
if (-not (Test-Path $VenvPython)) {
    Write-Host "[1/3] Python 백엔드 가상환경 설치..."
    python -m venv (Join-Path $BackendDir ".venv")
    & $VenvPython -m pip install --upgrade pip
    & (Join-Path $BackendDir ".venv\Scripts\pip.exe") install -e "${BackendDir}[hwp]"
}

if (-not (Test-Path (Join-Path $FrontendDir "dist\index.html"))) {
    Write-Host "[2/3] 프론트엔드 UI 빌드..."
    Push-Location $FrontendDir
    npm install
    npm run build
    Pop-Location
}

if (-not (Test-Path (Join-Path $DesktopDir "node_modules\electron"))) {
    Write-Host "[3/3] Electron 데스크탑 런타임 설치..."
    Push-Location $DesktopDir
    npm install
    Pop-Location
}

Write-Host "Smart Finder 데스크탑 앱 실행..."
Push-Location $DesktopDir
npm start
Pop-Location
