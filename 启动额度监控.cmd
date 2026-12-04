@echo off
setlocal
set "widget=%~dp0target\release\quota-usage.exe"
if not exist "%widget%" (
    echo Release executable missing: "%widget%"
    pause
    exit /b 1
)
start "" /D "%~dp0target\release" "%widget%"
