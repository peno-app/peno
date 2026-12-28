@echo off
rem Offline npm fixture. Do not dispatch to the real package manager.
if not "%~1"=="install" exit /b 1
if not "%~2"=="--global" exit /b 1
if not "%~3"=="--prefix" exit /b 1
if /i not "%~f4"=="%CD%" exit /b 1
if defined NODE_OPTIONS exit /b 1
if defined NPM_CONFIG_REGISTRY exit /b 1
if not defined SystemRoot exit /b 1
if exist "%USERPROFILE%\no-bin" exit /b 0
if exist "%USERPROFILE%\hold" (
  echo started>"%USERPROFILE%\started"
  ping.exe -n 31 127.0.0.1 >nul
  exit /b 1
)
mkdir node_modules
echo fixture-version>node_modules\version.txt
echo @type "%%~dp0node_modules\version.txt">codex.cmd
exit /b 0
