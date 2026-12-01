@echo off
REM Starts `tauri dev` with the MSVC toolchain on PATH (needed to link the crate).
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>&1
if errorlevel 1 (
  echo failed to initialise the MSVC environment
  exit /b 1
)
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
corepack pnpm tauri dev
exit /b %errorlevel%
