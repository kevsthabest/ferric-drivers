; SPDX-License-Identifier: GPL-2.0-only
; Independent FreeDOS COM client, paired with the test-only /FMPURESID.
bits 16
org 100h
    push cs
    pop ds
    mov dx, 332h
    in al, dx
    cmp al, 0a7h
    jne failed_unowned
    mov ax, 3571h
    int 21h
    mov [old_offset], bx
    mov [old_segment], es
    mov ax, 2571h
    mov dx, irq9
    int 21h

    mov dx, 331h
    mov al, 0ffh
    out dx, al
    dec dx
    in al, dx
    cmp al, 0feh
    jne failed
    inc dx
    mov al, 0ech
    out dx, al
    dec dx
    in al, dx
    cmp al, 0feh
    jne failed
    mov al, 1
    out dx, al
    inc dx
    mov al, 08h
    out dx, al
    dec dx
    in al, dx
    cmp al, 0feh
    jne failed
    in al, dx
    cmp al, 0f0h
    jne failed
    mov al, 12
    out dx, al
    mov al, 90h
    out dx, al
    mov al, 60
    out dx, al
    mov al, 100
    out dx, al
    mov dx, 332h
    mov al, 2
    out dx, al
    ; Do not read the MPU while waiting. Only the real-mode ISR can
    ; set 'seen', while this independent program remains active.
    mov bx, 1024
    xor cx, cx
.wait:
    cmp byte [seen], 0
    jne .ready
    loop .wait
    dec bx
    jnz .wait
    jmp failed
.ready:
    cmp byte [seen], 1
    jne failed
    cmp byte [reply], 0f0h
    jne failed
    mov dx, 332h
    mov al, 5
    out dx, al
    in al, dx
    cmp al, 5ah
    jne failed
    call restore
    mov dx, pass_msg
    mov ah, 9
    int 21h
    mov ax, 4c00h
    int 21h
failed:
    call restore
failed_unowned:
    mov dx, fail_msg
    mov ah, 9
    int 21h
    mov ax, 4c01h
    int 21h

restore:
    mov dx, 332h
    mov al, 3
    out dx, al
    push ds
    lds dx, [old_offset]
    mov ax, 2571h
    int 21h
    pop ds
    ret

irq9:
    push ax
    push dx
    mov dx, 330h
    in al, dx
    mov [cs:reply], al
    inc byte [cs:seen]
    pop dx
    pop ax
    iret

old_offset dw 0
old_segment dw 0
seen db 0
reply db 0
pass_msg db 'MPUGUEST: separate DOS program received timed IRQ9 PASS',13,10,'$'
fail_msg db 'MPUGUEST: FAIL',13,10,'$'
