; SPDX-License-Identifier: GPL-2.0-only
; Separate post-run observer, never part of the upstream app command stream.
bits 16
org 100h
    push cs
    pop ds
    mov dx,33eh
    in al,dx
    mov ah,al
    and al,0fh
    call digit
    mov [value+1],al
    mov al,ah
    shr al,4
    call digit
    mov [value],al
    mov dx,msg
    mov ah,9
    int 21h
    mov ax,4c00h
    int 21h
digit:
    add al,'0'
    cmp al,'9'
    jbe .done
    add al,7
.done:
    ret
msg db 'GUSSTAT: first voice start diagnostics='
value db '??',13,10,'$'
