; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 100h
    push cs
    pop ds
    ; Confirm the old physical timer chain still advances before reading
    ; the fixture receipt. This is not the application-facing executable.
    xor ax, ax
    mov es, ax
    mov bp, [es:46ch]
    mov bx, 8192
    xor cx, cx
wait_tick:
    mov ax, [es:46ch]
    sub ax, bp
    cmp ax, 2
    jae receipt
    loop wait_tick
    dec bx
    jnz wait_tick
    jmp fail
receipt:
    mov dx, 332h
    mov al, 5
    out dx, al
    in al, dx
    cmp al, 5ah
    jne fail
    mov dx, passed
    mov ah, 9
    int 21h
    mov ax, 4c00h
    int 21h
fail:
    mov dx, failed
    mov ah, 9
    int 21h
    mov ax, 4c01h
    int 21h
passed db 'MPUPIC: both specific virtual EOIs and BIOS clock PASS',13,10,'$'
failed db 'MPUPIC: virtual EOI or BIOS clock FAIL',13,10,'$'
