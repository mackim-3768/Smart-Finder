$ErrorActionPreference = "Stop"

$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$BackendDir = Join-Path $RootDir "backend"
$FrontendDir = Join-Path $RootDir "frontend"

Write-Host "=== Smart Finder — Local AI File Organizer (Windows PowerShell) ==="

$VenvPython = Join-Path $BackendDir ".venv\Scripts\python.exe"
$VenvTidy = Join-Path $BackendDir ".venv\Scripts\tidy-ai.exe"

if (-not (Test-Path $VenvPython)) {
    Write-Host "[1/3] Python 가상환경 생성 및 백엔드 설치..."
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

$HostAddr = if ($env:TIDY_AI_HOST) { $env:TIDY_AI_HOST } else { "127.0.0.1" }
$PortNum = if ($env:TIDY_AI_PORT) { $env:TIDY_AI_PORT } else { "8742" }

Write-Host "[3/3] 서버 실행: http://${HostAddr}:${PortNum}"
& $VenvTidy serve --host $HostAddr --port $PortNum --open
