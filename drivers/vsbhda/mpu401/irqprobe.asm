; SPDX-License-Identifier: GPL-2.0-only
; Disposable V86 clients. The host copies this blob into a DOS paragraph.
bits 16
org 0
dw arm, irq9, seen, request, wait_guest, timer, old_timer, witnessed, active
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
    mov al, bl       ; delay supplied by the test mode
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
    mov al, [cs:active]
    mov [cs:witnessed], al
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

; Run foreground instructions until the IRQ handler changes memory. This
; client never touches the MPU or timer gateway ports while it waits.
wait_guest:
    mov byte [cs:active], 1
    mov bx, 1024
    xor cx, cx
.wait:
    cmp byte [cs:seen], 0
    jne .seen
    loop .wait
    dec bx
    jnz .wait
    xor ax, ax
    jmp .done
.seen:
    mov ax, 4D41h
.done:
    mov byte [cs:active], 0
    retf

; BIOS calls INT 1Ch from the actual timer path. Do not reprogram the
; PIT, send physical PIC EOIs or invoke DOS. The test gateway advances
; the virtual clock; then V86 invokes the guest vector from this handler.
timer:
    pushf
    push ax
    push dx
    cmp byte [cs:active], 1
    jne .chain
    cmp byte [cs:seen], 0
    jne .chain
    mov dx, 332h
    in al, dx
    cmp al, 1
    jne .chain
    int 71h
    mov al, 1
    out dx, al          ; fixture-only virtual EOI transaction
.chain:
    pop dx
    pop ax
    popf
    jmp far [cs:old_timer]

old_timer dd 0
active db 0
witnessed db 0
