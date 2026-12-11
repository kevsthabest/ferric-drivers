; SPDX-License-Identifier: GPL-2.0-only
; FreeDOS regression only. Not distributed in the observation package.
cpu 386
bits 16
org 100h
 cld
 push cs
 pop ds
 mov ax,1684h
 mov bx,0xfd0d
 xor di,di
 mov es,di
 int 2fh
 push cs
 pop ds
 mov ax,es
 or ax,di
 jz .bad
 mov [entry],di
 mov [entry+2],es
 xor ax,ax
 call far [entry]
 jc .bad
 cmp ax,0x0102
 jne .bad
 cmp bx,0xfd0d
 jne .bad
 cmp cx,0x4556
 jne .bad
 cmp dx,0x414c
 jne .bad
 mov ax,3
 mov cx,0x5345
 call far [entry]
 jnc .bad
 cmp ax,4
 jne .bad
 cmp dx,0x414c
 jne .bad
 mov ax,4
 mov cx,0x504c
 call far [entry]
 jnc .bad
 cmp ax,4
 jne .bad
 cmp dx,0x414c
 jne .bad
 push cs
 pop ds
 mov ah,9
 mov dx,pass
 int 21h
 mov ax,4c00h
 int 21h
.bad:
 mov ax,4c01h
 int 21h
entry dd 0
pass db 'ALIEVID-REFUSALS-PASS',13,10,'$'
