@ECHO OFF
IF "%1"=="" GOTO LIST
IF NOT EXIST .\VSBHDA.EXE GOTO MISSING
.\VSBHDA.EXE /FLOAD:C:\SF2\%1
GOTO END
:LIST
DIR C:\SF2\*.SF2 /B
ECHO Usage: ALIFONT NAME.SF2 from the staged driver directory
GOTO END
:MISSING
ECHO Run ALIFONT from the staged driver directory.
:END
