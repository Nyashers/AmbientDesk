@echo off
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0AmbientDesk_Diag.ps1"
echo.
echo Готово! Отчёт сохранён в файл AmbientDesk_Diag_Report.txt рядом со скриптом.
pause
