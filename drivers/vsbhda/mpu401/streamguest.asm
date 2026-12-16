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
%ifdef MPU_STREAM_LIVE
    xor ax,ax
    mov es,ax
    mov bp,[es:46ch]
    inc dx
    call track_data
    cmp al,0f0h
    jne fail
    mov bl,72
    call send_off
    call track_data
    cmp al,0f1h
    jne fail
    mov bl,84
    call send_off
%endif
    mov dx,pass_msg
    mov ah,9
    int 21h
    mov ax,4c00h
    int 21h
%ifdef MPU_STREAM_LIVE
track_data:
    mov si,8192
    xor cx,cx
.wait:
    in al,dx
    test al,80h
    jz .read
    loop .wait
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,9
    jae fail
    dec si
    jnz .wait
    jmp fail
.read:
    dec dx
    in al,dx
    inc dx
    ret
send_off:
    dec dx
    mov al,12
    out dx,al
    mov al,80h
    out dx,al
    mov al,bl
    out dx,al
    xor al,al
    out dx,al
    inc dx
    ret
%endif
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
%ifdef MPU_STREAM_LIVE
pass_msg db 'MPULIVE: both standard track requests refilled during audio playback PASS',13,10,'$'
%else
pass_msg db 'MPUSTRM: two complete timed track events via ordinary MPU ports PASS',13,10,'$'
%endif
fail_msg db 'MPUSTRM: standard MPU port transcript FAIL',13,10,'$'
