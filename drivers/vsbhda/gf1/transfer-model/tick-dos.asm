; SPDX-License-Identifier: GPL-2.0-only
; Disposable INT 1Ch service trampoline; never asserts a device IRQ or EOI.
bits 16
org 0
dw clock, previous
previous dd 0
clock:
    pushf
    push ax
    push dx
    mov dx,33dh
    in al,dx
    cmp al,0a7h
    jne .chain
    int 0fh                     ; virtual IRQ7; no hardware assertion
.chain:
    pop dx
    pop ax
    popf
    jmp far [cs:previous]
