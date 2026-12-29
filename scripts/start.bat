@echo off
chcp 65001 >nul
setlocal enabledelayedexpansion

set "ROOT_DIR=%~dp0.."
set "BACKEND_DIR=%ROOT_DIR%\backend"
set "FRONTEND_DIR=%ROOT_DIR%\frontend"

echo === Smart Finder — Local AI File Organizer (Windows) ===

if not exist "%BACKEND_DIR%\.venv\Scripts\python.exe" (
    echo [1/3] Python 가상환경 생성 및 백엔드 설치...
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

if "%TIDY_AI_HOST%"=="" set "TIDY_AI_HOST=127.0.0.1"
if "%TIDY_AI_PORT%"=="" set "TIDY_AI_PORT=8742"

echo [3/3] 서버 실행: http://%TIDY_AI_HOST%:%TIDY_AI_PORT%
"%BACKEND_DIR%\.venv\Scripts\tidy-ai.exe" serve --host %TIDY_AI_HOST% --port %TIDY_AI_PORT% --open
