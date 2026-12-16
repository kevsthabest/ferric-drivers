; SPDX-License-Identifier: GPL-2.0-only
; Disposable V86 clients. The host copies this blob into a DOS paragraph.
bits 16
org 0
dw arm, irq9, seen, request
arm:
    mov dx, 331h
    mov al, 0FFh
    out dx, al
    dec dx
    in al, dx
    cmp al, 0FEh
    jne .fail
    inc dx
    mov al, 0ECh
    out dx, al
    dec dx
    in al, dx
    cmp al, 0FEh
    jne .fail
    mov al, 1
    out dx, al
    inc dx
    mov al, 8
    out dx, al
    dec dx
    in al, dx
    cmp al, 0FEh
    jne .fail
    in al, dx
    cmp al, 0F0h
    jne .fail
    mov al, 2
    out dx, al
    mov al, 90h
    out dx, al
    mov al, 60
    out dx, al
    mov al, 100
    out dx, al
    mov ax, 4D50h
    retf
.fail:
    xor ax, ax
    retf

irq9:
    push ax
    push dx
    inc byte [cs:seen]
    mov dx, 330h
    in al, dx
    mov [cs:request], al
    ; Int 31h 0300h is the fixture's simulated delivery. No physical PIC
    ; EOI is appropriate here; the host separately closes virtual service.
    pop dx
    pop ax
    iret
seen db 0
request db 0
