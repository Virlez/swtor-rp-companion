@echo off
if not exist "%~dp0nexus-desktop.exe" (
    echo Executable introuvable : "%~dp0nexus-desktop.exe"
    echo Le lanceur et l'executable doivent etre dans le meme dossier.
    pause
    exit /b 1
)
start "Nexus RP Demo" /D "%~dp0." "%~dp0nexus-desktop.exe" --demo
