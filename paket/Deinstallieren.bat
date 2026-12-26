@echo off
set "EXE=%LOCALAPPDATA%\Programs\MorniBoard\MorniBoard.exe"
if not exist "%EXE%" set "EXE=%~dp0MorniBoard.exe"
start "" /wait "%EXE%" --deinstallieren
