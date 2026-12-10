; SPDX-License-Identifier: GPL-2.0-only
; Empty: inventory. /G: check ABI grade. /P or /S: legacy refusals.
cpu 386
bits 16
org 100h
 cld
 push cs
 pop ds
 xor cx,cx
 mov cl,[80h]
 mov si,81h
 mov bp,1
.leading:
 jcxz .claimed_arg
 lodsb
 dec cx
 cmp al,' '
 je .leading
 cmp al,9
 je .leading
 cmp al,'/'
 jne .bad
 test cx,cx
 jz .bad
 lodsb
 dec cx
 cmp al,'P'
 je .prep_arg
 cmp al,'S'
 je .status_arg
 cmp al,'G'
 jne .bad
 mov bp,2
 jmp .trailing
.status_arg:
 mov bp,0x22
 jmp .trailing
.prep_arg:
 mov bp,0x2b
.trailing:
 jcxz .claimed_arg
 lodsb
 dec cx
 cmp al,' '
 je .trailing
 cmp al,9
 je .trailing
 jmp .bad
.claimed_arg:
 mov si,bp
.lookup:
 mov [verb],si
 mov ax,1684h
 mov bx,0fd0dh
 xor di,di
 mov es,di
 int 2fh
 push cs
 pop ds
 mov ax,es
 or ax,di
 jz .missing
 mov [entry],di
 mov [entry+2],es
 xor ax,ax
 call far [entry]
 jc .bad
 cmp ax,0100h
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 cmp dx,414ch
 jne .bad
 mov ax,[verb]
 call far [entry]
 pushf
 push cs
 pop ds
 popf
 jc .unsupported
 cmp word [verb],2
 je .grade
 cmp word [verb],1
 jne .bad
 cmp dx,414ch
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 cmp ax,3
 ja .bad
 jmp .exit
.unsupported:
 cmp word [verb],2
 je .bad
 cmp word [verb],1
 je .bad
 cmp ax,4
 jne .bad
 cmp dx,414ch
 jne .bad
 cmp bx,0fd0dh
 jne .bad
 jmp .exit
.grade:
 cmp ax,1
 jne .bad
 test bx,bx
 jnz .bad
 test cx,cx
 jnz .bad
 cmp dx,414ch
 jne .bad
 mov dx,only_inventory
 mov ah,9
 int 21h
 mov ax,4c00h
 int 21h
.bad:
 mov ax,8
 jmp .exit
.missing:
 mov ax,9
.exit:
 push ax
 mov ah,9
 mov dx,msg
 int 21h
 pop ax
 push ax
 mov dl,al
 add dl,'0'
 mov ah,2
 int 21h
 mov dx,eol
 mov ah,9
 int 21h
 pop ax
 mov ah,4ch
 int 21h
entry dd 0
verb dw 0
msg db 'ALIINFO: status=','$'
only_inventory db 'ALIINFO: inventory only; no setup or playback lease',13,10,'$'
eol db 13,10,'$'
