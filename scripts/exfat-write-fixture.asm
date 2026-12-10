; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 0x100
    xor di,di
    mov es,di
    mov ax,0x1684
    mov bx,0xfd0c
    int 0x2f
    mov [entry],di
    mov [entry+2],es
    mov ax,es
    or ax,di
    jz fail
    mov bx,1          ; Wrong slot must refuse without consuming the fixture.
    call create
    test ax,ax
    jnz fail
    mov bx,2
    call create
    cmp ax,1
    jne fail
    mov bx,2          ; Same boot may not perform this mutation twice.
    call create
    test ax,ax
    jnz fail
    mov dx,success
    mov ah,9
    int 0x21
    mov ax,0x4c00
    int 0x21
fail:
    mov ax,0x4c01
    int 0x21
create:
    xor di,di
    mov es,di
    xor dx,dx
    mov ax,0x71
    call far [entry]
    push cs
    pop ds
    ret
entry: dd 0
success: db 'EXFAT FIXTURE: create flushed; wrong slot and replay refused',13,10,'$'
