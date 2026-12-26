@echo off
set "EXE=%LOCALAPPDATA%\Programs\MorniBoard\MorniBoard.exe"
if not exist "%EXE%" set "EXE=%~dp0MorniBoard.exe"
echo Suche nach einer neuen Version. Sounds und Einstellungen bleiben erhalten.
start "" /wait "%EXE%" --update
