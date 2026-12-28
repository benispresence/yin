@echo off
rem Starts Yin and opens its pages in the browser. Closing the window stops it.
title Yin
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0start.ps1" %*
if errorlevel 1 pause
