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
copy /Y "%~dp0PRIVACY.md" "%DEST%\PRIVACY.md" >nul
copy /Y "%~dp0THIRD-PARTY.txt" "%DEST%\THIRD-PARTY.txt" >nul
rem The program prints the registration commands for its own installed path; run them as they are.
rem They are written next to the program (only administrators can write there), never to a temp folder:
rem this prompt runs them elevated, and anyone who could swap the file in between would run as administrator.
set "REG=%DEST%\register.cmd"
"%DEST%\nexa-link.exe" autostart --system > "%REG%" || exit /b 1
findstr /C:"schtasks /Create" "%REG%" >nul || (
  del "%REG%"
  echo The install path cannot be written safely in a scheduled task command.
  exit /b 1
)
rem Drop the task of an earlier install first, so the check below sees only what this run registered
rem (registration is skipped when the settings folder cannot be made safe).
schtasks /Delete /TN "Nexa Link (system)" /F >nul 2>&1
call "%REG%" >nul
del "%REG%"
if exist "%ProgramData%\nexa-link.untrusted-*" (
  echo Note: a settings folder that was not made by an administrator was set aside, not used:
  dir /B /AD "%ProgramData%\nexa-link.untrusted-*"
)
schtasks /Query /TN "Nexa Link (system)" >nul 2>&1 || (
  echo The boot-time task was not created ^(could the settings folder in ProgramData be made safe?^).
  exit /b 1
)
schtasks /Run /TN "Nexa Link (system)" >nul
echo Nexa Link is installed in "%DEST%" and its agent is running.
echo Nobody can connect until you allow a device (in an administrator prompt):
echo   "%DEST%\nexa-link.exe" --system id
echo   "%DEST%\nexa-link.exe" --system allow ^<peer-id^> ^<service^>
exit /b 0
