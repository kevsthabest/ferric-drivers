; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 100h
    push cs
    pop ds
    mov al,[83h]
    mov [case_name],al
    mov byte [tempo],60
    mov byte [delay],64
    cmp al,'S'
    je setup
    mov byte [tempo],180
    cmp al,'F'
    je setup
    mov byte [tempo],100
    mov byte [delay],1
    cmp al,'A'
    je setup
    mov byte [delay],2
    cmp al,'B'
    jne fail
setup:
    mov dx,331h
    mov al,0ffh
    call command
    jne fail
    mov al,0c5h
    call command
    jne fail
    mov al,0e0h
    call command
    jne fail
    dec dx
    mov al,[tempo]
    out dx,al
    inc dx
    mov al,0ech
    call command
    jne fail
    dec dx
    mov al,1
    out dx,al
    inc dx
    mov al,8
    call command
    jne fail
    dec dx
    in al,dx
    cmp al,0f0h
    jne fail
    mov al,[delay]
    out dx,al
    mov al,90h
    out dx,al
    mov al,60
    out dx,al
    xor ax,ax
    mov es,ax
    mov bp,[es:46ch]
    mov al,100
    out dx,al
    inc dx
    mov bx,8192
    xor cx,cx
wait_reply:
    in al,dx
    test al,80h
    jz got_reply
    loop wait_reply
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,25
    jae fail
    dec bx
    jnz wait_reply
    jmp fail
got_reply:
    dec dx
    in al,dx
    cmp al,0f0h
    jne fail
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,25
    jae fail
    aam
    add ax,3030h
    mov [digits],ah
    mov [digits+1],al
    mov dx,message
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
    mov dx,error
    mov ah,9
    int 21h
    mov ax,4c01h
    int 21h
tempo db 0
delay db 0
message db 'MPUCLOCK: case='
case_name db '?'
db ' BIOS ticks='
digits db '??',13,10,'$'
error db 'MPUCLOCK: standard-port polling failed',13,10,'$'
