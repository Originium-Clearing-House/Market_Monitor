@echo off
REM Release build: frontend bundle + Rust release + NSIS installer.
REM NSIS archives are pre-seeded in %LOCALAPPDATA%\tauri\NSIS so the download is
REM skipped; see docs/RELEASE.md for the hashes.
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>&1
if errorlevel 1 (
  echo failed to initialise the MSVC environment
  exit /b 1
)
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
corepack pnpm tauri build
exit /b %errorlevel%
