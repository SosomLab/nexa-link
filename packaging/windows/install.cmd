@echo off
rem Installs Nexa Link: copies the program to Program Files and registers the boot-time task,
rem the firewall rule and the device-wide settings folder. Run as administrator.
setlocal
net session >nul 2>&1
if errorlevel 1 (
  echo Run this as administrator: right-click install.cmd, "Run as administrator".
  exit /b 1
)
set "DEST=%ProgramFiles%\Nexa Link"
rem Upgrade: stop the running agent so its program file can be replaced.
schtasks /End /TN "Nexa Link (system)" >nul 2>&1
taskkill /F /IM nexa-link.exe >nul 2>&1
if not exist "%DEST%" mkdir "%DEST%"
copy /Y "%~dp0nexa-link.exe" "%DEST%\nexa-link.exe" >nul || exit /b 1
copy /Y "%~dp0uninstall.cmd" "%DEST%\uninstall.cmd" >nul
copy /Y "%~dp0LICENSE.md" "%DEST%\LICENSE.md" >nul
copy /Y "%~dp0README.md" "%DEST%\README.md" >nul
rem The program prints the registration commands for its own installed path; run them as they are.
"%DEST%\nexa-link.exe" autostart --system > "%TEMP%\nexa-link-register.cmd" || exit /b 1
findstr /B /C:"schtasks /Create" "%TEMP%\nexa-link-register.cmd" >nul || (
  echo The install path cannot be written safely in a scheduled task command.
  exit /b 1
)
call "%TEMP%\nexa-link-register.cmd" >nul
del "%TEMP%\nexa-link-register.cmd"
schtasks /Query /TN "Nexa Link (system)" >nul 2>&1 || (
  echo The boot-time task was not created.
  exit /b 1
)
schtasks /Run /TN "Nexa Link (system)" >nul
echo Nexa Link is installed in "%DEST%" and its agent is running.
echo Nobody can connect until you allow a device (in an administrator prompt):
echo   "%DEST%\nexa-link.exe" --system id
echo   "%DEST%\nexa-link.exe" --system allow ^<peer-id^> ^<service^>
exit /b 0
