; SPDX-License-Identifier: GPL-2.0-only
; A read-only backing disk must propagate write fault at the DOS close.
bits 16
org 0x100
    mov dx,path
    xor cx,cx
    mov ah,0x3c
    int 0x21
    jc fail
    mov bx,ax
    mov dx,payload
    mov cx,payload_end-payload
    mov ah,0x40
    int 0x21
    jc fail
    cmp ax,payload_end-payload
    jne fail
    mov ah,0x3e
    int 0x21
    jnc fail
    cmp ax,29
    jne fail
    mov dx,path
    mov ax,0x3d00
    int 0x21
    jnc fail
    mov dx,ok
    mov ah,9
    int 0x21
    mov ax,0x4c00
    int 0x21
fail:
    mov ax,0x4c01
    int 0x21
path db 'D:\NEW.BIN',0
payload db 'This file must not be stored.'
payload_end:
ok db 'EXFAT DOS CLOSE: write fault reported; file not accessible',13,10,'$'
