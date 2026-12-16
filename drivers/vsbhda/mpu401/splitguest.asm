; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 100h
    push cs
    pop ds
    xor ax,ax
    mov es,ax
    mov dx,332h
%ifndef MPU_STREAM_QUERY
    mov al,12
    out dx,al
    in al,dx
    cmp al,55h
    jne fail
%endif
    mov bp,[es:46ch]
%ifndef MPU_STREAM_QUERY
    mov al,11
    out dx,al
%endif
    mov bx,8192
    xor cx,cx
wait_window:
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,12
    jae sample
    loop wait_window
    dec bx
    jnz wait_window
    jmp fail
sample:
    mov al,12
    out dx,al
    in al,dx
    cmp al,5ch
    jne fail
    mov dx,passed
    mov ah,9
    int 21h
    mov ax,4c00h
    int 21h
fail:
    mov dx,failed
    mov ah,9
    int 21h
    mov ax,4c01h
    int 21h
passed db 'MPUSPLIT: scratch synthesis reached all exact PCM frame deadlines PASS',13,10,'$'
failed db 'MPUSPLIT: idle or frame-deadline guard failed',13,10,'$'
