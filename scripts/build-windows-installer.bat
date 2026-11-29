@echo off
chcp 65001 >nul
echo ========================================================
echo   FluxGet 極流下載器 — Windows 10/11 一鍵更新與打包腳本
echo ========================================================
cd /d "%~dp0\.."

echo [1/4] 安裝與更新前端套件...
call npm install
if %errorlevel% neq 0 exit /b %errorlevel%

echo [2/4] 執行 Rust 核心引擎自動化測試...
cargo test -p fluxget-core
if %errorlevel% neq 0 exit /b %errorlevel%

echo [3/4] 編譯瀏覽器自動接管橋接器 (fluxget-native-host.exe)...
cargo build --release -p fluxget-daemon --bin fluxget-native-host
if %errorlevel% neq 0 exit /b %errorlevel%

echo [4/4] 打包 Windows 10/11 正式版安裝程式 (NSIS setup.exe 與 MSI)...
call npx tauri build
if %errorlevel% neq 0 exit /b %errorlevel%

echo.
echo ✅ 打包完成！安裝檔位於: target\release\bundle\nsis\
pause
