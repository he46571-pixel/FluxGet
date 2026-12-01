@echo off
chcp 65001 >nul
echo ========================================================
echo   FluxGet 極流下載器 — Windows 10/11 一鍵更新與打包腳本
echo ========================================================
cd /d "%~dp0\.."

echo [1/5] 安裝與更新前端套件...
call npm install
if %errorlevel% neq 0 exit /b %errorlevel%

echo [2/5] 執行 Rust 核心引擎自動化測試...
cargo test -p fluxget-core
if %errorlevel% neq 0 exit /b %errorlevel%

echo [3/5] 編譯瀏覽器橋接器與 MCP 伺服器 (fluxget-native-host.exe / fluxget-daemon.exe)...
cargo build --release -p fluxget-daemon --bin fluxget-native-host --bin fluxget-daemon
if %errorlevel% neq 0 exit /b %errorlevel%

echo [4/5] 打包 Windows 10/11 正式版安裝程式 (NSIS setup.exe 與 MSI)...
call npx tauri build
if %errorlevel% neq 0 exit /b %errorlevel%

echo [5/5] 封裝可攜版 Portable ZIP (含 WebView2Loader.dll) 與 SHA256SUMS.txt...
powershell -NoProfile -ExecutionPolicy Bypass -Command "$s='target\release\portable-stage'; Remove-Item -Recurse -Force $s -ErrorAction SilentlyContinue; New-Item -ItemType Directory -Force -Path $s | Out-Null; Copy-Item 'target\release\fluxget-desktop.exe' (Join-Path $s 'FluxGet.exe'); Copy-Item 'target\release\fluxget-native-host.exe' (Join-Path $s 'fluxget-native-host.exe'); if (Test-Path 'target\release\fluxget-daemon.exe') { Copy-Item 'target\release\fluxget-daemon.exe' (Join-Path $s 'fluxget-daemon.exe') }; if (Test-Path 'target\release\WebView2Loader.dll') { Copy-Item 'target\release\WebView2Loader.dll' (Join-Path $s 'WebView2Loader.dll') }; Copy-Item -Recurse 'browser-extension' (Join-Path $s 'browser-extension'); New-Item -ItemType File -Force -Path (Join-Path $s '.portable') | Out-Null; $z='target\release\FluxGet-Windows-x64-portable.zip'; Remove-Item -Force $z -ErrorAction SilentlyContinue; Compress-Archive -Path \"$s\*\" -DestinationPath $z -Force"
if %errorlevel% neq 0 exit /b %errorlevel%

echo.
echo ✅ 打包完成！安裝檔位於: target\release\bundle\nsis\ ，可攜版位於: target\release\FluxGet-Windows-x64-portable.zip
pause
