; SPDX-License-Identifier: GPL-2.0-only
; Disposable FreeDOS-only TSR: no port I/O, grant, or writes beyond its vector.
bits 16
org 100h
jmp install
previous dd 0
mux:
    cmp ax,1684h
    jne .chain
    cmp bx,0fd0dh
    jne .chain
    push cs
    pop es
    mov di,entry
    iret
.chain:
    jmp far [cs:previous]
entry:
    cmp ax,0
    je .identity
    cmp ax,8
    jne .unsupported
    cmp cx,5052h
    jne .unsupported
    test di,di
    jnz .unsupported
    mov dx,414ch
    test si,si
    jz .abi
    cmp si,5
    jne .unsupported
    xor bx,bx
    mov ax,7
    clc
    retf
.abi:
    mov bx,4
    xor ax,ax
    clc
    retf
.identity:
    mov ax,0101h
    mov bx,0fd0dh
    mov cx,484ch
    mov dx,414ch
    clc
    retf
.unsupported:
    mov ax,4
    xor bx,bx
    stc
    retf
install:
    mov ax,352fh
    int 21h
    mov [previous],bx
    mov [previous+2],es
    mov dx,mux
    mov ax,252fh
    int 21h
    mov dx,(install-$$+100h+15)/16
    mov ax,3100h
    int 21h
