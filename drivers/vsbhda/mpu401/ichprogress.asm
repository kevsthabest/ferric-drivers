; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 100h
    push cs
    pop ds
    xor ax,ax
    mov es,ax
    mov dx,332h
    mov bp,[es:46ch]
    mov al,7
    out dx,al
    in al,dx
    cmp al,0a6h
    jne fail
    mov bx,8192
    xor cx,cx
wait_window:
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,3
    jae sample
    loop wait_window
    dec bx
    jnz wait_window
    jmp fail
sample:
    mov al,8
    out dx,al
    in al,dx
    cmp al,5bh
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
passed db 'MPUPROG: ICH qualified IOC and no-lap descriptor progress PASS',13,10,'$'
failed db 'MPUPROG: ICH progress unavailable or ambiguous',13,10,'$'
