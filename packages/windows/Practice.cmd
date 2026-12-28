@echo off
rem Starts a practice network on this computer only, with coins to play with. It
rem forgets everything when it stops.
call "%~dp0Yin.cmd" --dev %*
