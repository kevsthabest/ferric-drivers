bits 16
org 100h
; Read-only prerequisite check. No PCI access, port writes or allocation.
mov ax,1600h
int 2fh
and al,7fh
jnz windows
mov ax,160ah
int 2fh
test ax,ax
jz windows
mov ax,3306h
xor bx,bx
int 21h
cmp bx,0a07h
jne wrong
mov ax,1687h
int 2fh
test ax,ax
jz dpmi
mov ax,4300h
int 2fh
cmp al,80h
jne memory
mov ax,4310h
int 2fh
mov [api],bx
mov [api+2],es
xor ah,ah
call far [api]
cmp ax,300h
jb memory
mov ah,88h
xor ebx,ebx
call far [api]
test bl,bl
jnz memory
; Two separate 32 MiB allocations plus loader headroom.
cmp eax,32772 ; payload plus the mandatory 4 KiB mapping gap
jb memory
cmp edx,98304
jb memory
mov dx,ok
xor al,al
jmp report
windows:
mov dx,win
mov al,2
jmp report
wrong:
mov dx,dos
mov al,3
jmp report
dpmi:
mov dx,host
mov al,4
jmp report
memory:
mov dx,ram
mov al,5
report:
push ax
mov ah,9
int 21h
pop ax
mov ah,4ch
int 21h
api dd 0
ok db 'DOS 7.10 and XMS checks passed. JemmEx must be verified separately.',13,10,'$'
win db 'Refused: Windows is active. Use a dedicated DOS boot.',13,10,'$'
dos db 'Refused: requires MS-DOS 7.10.',13,10,'$'
host db 'Refused: a DPMI host is already present.',13,10,'$'
ram db 'Refused: need XMS 3, 96 MiB free and a 32772 KiB block.',13,10,'$'
