@echo off
chcp 65001 >nul
setlocal enabledelayedexpansion

set "ROOT_DIR=%~dp0.."
set "BACKEND_DIR=%ROOT_DIR%\backend"
set "FRONTEND_DIR=%ROOT_DIR%\frontend"
set "DESKTOP_DIR=%ROOT_DIR%\desktop"

echo === Smart Finder — Local AI Finder Desktop App (Windows) ===

if not exist "%BACKEND_DIR%\.venv\Scripts\python.exe" (
    echo [1/3] Python 백엔드 가상환경 설치...
    python -m venv "%BACKEND_DIR%\.venv"
    "%BACKEND_DIR%\.venv\Scripts\python.exe" -m pip install --upgrade pip
    "%BACKEND_DIR%\.venv\Scripts\pip.exe" install -e "%BACKEND_DIR%[hwp]"
)

if not exist "%FRONTEND_DIR%\dist\index.html" (
    echo [2/3] 프론트엔드 UI 빌드...
    pushd "%FRONTEND_DIR%"
    call npm install
    call npm run build
    popd
)

if not exist "%DESKTOP_DIR%\node_modules\electron" (
    echo [3/3] Electron 데스크탑 런타임 설치...
    pushd "%DESKTOP_DIR%"
    call npm install
    popd
)

echo Smart Finder 데스크탑 앱 실행...
pushd "%DESKTOP_DIR%"
call npm start
popd
