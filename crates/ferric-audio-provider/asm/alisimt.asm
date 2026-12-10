; SPDX-License-Identifier: GPL-2.0-only
; Direct real-mode rehearsal check. Exit 0 only for model success, not sound.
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
 jz .none
 mov [entry],di
 mov [entry+2],es
 mov ax,0x4d00
 call far [entry]
 push cs
 pop ds
 jc .refused
 cmp ax,0x0100
 jne .bad
 cmp bx,0xfd0d
 jne .bad
 cmp dx,0x4d54
 jne .bad
 cmp cx,1
 jne .bad
 mov ax,0x4d01
 mov cx,0xffff ; provider must overwrite, not echo a token
 call far [entry]
 push cs
 pop ds
 jc .bad
 test ax,ax
 jnz .bad
 cmp bx,0xfd0d
 jne .bad
 cmp dx,0x4d54
 jne .bad
 test cx,cx
 jnz .bad
 ; Also prove native codec prepare isn't exposed by the rehearsal image.
 mov ax,3
 mov cx,0x5345
 call far [entry]
 jnc .bad
 cmp ax,4
 jne .bad
 test cx,cx
 jnz .bad
 xor al,al
 jmp .done
.none:
 mov al,9
 jmp .done
.refused:
 mov al,4
 jmp .done
.bad:
 mov al,8
.done:
 mov ah,0x4c
 int 21h
entry dd 0
