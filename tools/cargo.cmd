@echo off
REM Runs cargo with the MSVC toolchain on PATH. Usage: tools\cargo.cmd test --lib
REM Kept ASCII-only: cmd.exe reads .cmd files with the ANSI code page.
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>&1
if errorlevel 1 (
  echo failed to initialise the MSVC environment
  exit /b 1
)
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
cargo %*
exit /b %errorlevel%
