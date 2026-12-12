; Report only whether FERRIC's FD01 V86 API is resident. Do not call
; that API or initialize JLOAD: a core-free boot may have neither.
cpu 386
bits 16
org 0x100

    mov ax, 0x1684
    mov bx, 0xfd01
    xor di, di
    mov es, di
    int 0x2f

    push cs
    pop ds
    mov ax, es
    or ax, di
    jnz .resident
    mov dx, absent
    mov bl, 0
    jmp .report
.resident:
    mov dx, present
    mov bl, 1
.report:
    push bx
    mov ah, 9
    int 0x21
    pop ax
    mov ah, 0x4c
    int 0x21

absent:  db 'FD01CHK: resident=0', 13, 10, '$'
present: db 'FD01CHK: resident=1', 13, 10, '$'
