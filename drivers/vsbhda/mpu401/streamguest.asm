; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 100h
    push cs
    pop ds
    mov dx,331h
    mov al,0ffh
    call command
    jne fail
    mov al,0c5h
    call command
    jne fail
    mov al,0ech
    call command
    jne fail
    dec dx
    mov al,3
    out dx,al
    inc dx
    mov al,8
    call command
    jne fail
    dec dx
    in al,dx
    cmp al,0f0h
    jne fail
    mov al,1
    out dx,al
    mov al,90h
    out dx,al
    mov al,72
    out dx,al
    mov al,110
    out dx,al
    in al,dx
    cmp al,0f1h
    jne fail
    mov al,2
    out dx,al
    mov al,90h
    out dx,al
    mov al,84
    out dx,al
    mov al,110
    out dx,al
    mov dx,pass_msg
    mov ah,9
    int 21h
    mov ax,4c00h
    int 21h
command:
    out dx,al
    dec dx
    in al,dx
    inc dx
    cmp al,0feh
    ret
fail:
    mov dx,fail_msg
    mov ah,9
    int 21h
    mov ax,4c01h
    int 21h
pass_msg db 'MPUSTRM: two complete timed track events via ordinary MPU ports PASS',13,10,'$'
fail_msg db 'MPUSTRM: standard MPU port transcript FAIL',13,10,'$'
