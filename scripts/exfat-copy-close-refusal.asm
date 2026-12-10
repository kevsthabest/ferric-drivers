; SPDX-License-Identifier: GPL-2.0-only
; A read-only backing disk must propagate write fault at the DOS close.
bits 16
org 0x100
    mov dx,path
    xor cx,cx
    mov ah,0x3c
    int 0x21
%ifdef DUPLICATE_TEST
    jnc fail
    cmp ax,5
    jne fail
    jmp success
%else
    jc fail
    mov bx,ax
    mov dx,payload
    mov cx,payload_end-payload
    mov ah,0x40
    int 0x21
    jc fail
    cmp ax,payload_end-payload
    jne fail
%ifdef OVERSIZE_TEST
    mov ax,0x4200
    xor cx,cx
    mov dx,16385
    int 0x21
    jc fail
    xor cx,cx
    mov ah,0x40
    int 0x21
    jnc fail
    cmp ax,29
    jne fail
%endif
    mov ah,0x3e
    int 0x21
    jnc fail
    cmp ax,29
    jne fail
    mov dx,path
    mov ax,0x3d00
    int 0x21
    jnc fail
%endif
success:
    mov dx,ok
    mov ah,9
    int 0x21
    mov ax,0x4c00
    int 0x21
fail:
    mov ax,0x4c01
    int 0x21
%ifdef DUPLICATE_TEST
path db 'D:\GAME_01.SAV',0
%else
path db 'D:\NEW.BIN',0
%endif
payload db 'This file must not be stored.'
payload_end:
%ifdef DUPLICATE_TEST
ok db 'EXFAT duplicate filename refused',13,10,'$'
%elifdef OVERSIZE_TEST
ok db 'EXFAT oversized create refused; buffered prefix not published',13,10,'$'
%else
ok db 'EXFAT DOS CLOSE: write fault reported; file not accessible',13,10,'$'
%endif
