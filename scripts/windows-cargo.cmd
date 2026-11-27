@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "VSCMD_SKIP_SENDTELEMETRY=1"
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" (
  >&2 echo Visual Studio Installer was not found. Install Build Tools with Desktop development with C++.
  exit /b 1
)
set "VSROOT="
for /f "usebackq tokens=*" %%I in (`"%VSWHERE%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSROOT=%%I"
if not defined VSROOT (
  >&2 echo Visual C++ x64 build tools were not found.
  exit /b 1
)
set "SDKARG="
if exist "%ProgramFiles(x86)%\Windows Kits\10\Include\10.0.22621.0\shared\specstrings_strict.h" set "SDKARG=-winsdk=10.0.22621.0"
call "%VSROOT%\Common7\Tools\VsDevCmd.bat" -no_logo -arch=x64 -host_arch=x64 %SDKARG%
if errorlevel 1 exit /b 1
if exist "%USERPROFILE%\.cargo\bin\cargo.exe" set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
pushd "%~dp0.."
if errorlevel 1 exit /b 1
if "%~1"=="" (
  cargo test --lib
) else (
  cargo %*
)
set "CARGO_RESULT=%ERRORLEVEL%"
popd
exit /b %CARGO_RESULT%
