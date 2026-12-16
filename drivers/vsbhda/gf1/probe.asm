; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 0
dw word_test, irq7, status, timer, timer_old, await_irq, seen, resident_sleep
word_test:
mov dx,343h
mov al,4ch
out dx,al
inc dx
mov ax,0700h
out dx,ax
in ax,dx
cmp ax,0100h
jne fail
mov ax,0700h
out dx,ax
in ax,dx
cmp ax,0700h
jne fail
mov ax,4755h
retf
fail:
xor ax,ax
retf

irq7:
    push ax
    push dx
    mov dx,344h
    in ax,dx
    mov [cs:status],ax
    inc byte [cs:seen]
    cmp word [cs:timer_old+2],0
    je .return
    mov al,67h
    mov dx,33eh
    out dx,al
.return:
    pop dx
    pop ax
    iret
status dw 0

seen db 0
timer_old dw 0,0
timer:
    push ax
    push dx
    cmp byte [cs:resident_sleep],0
    jne .chain
    mov dx,33eh
    in al,dx
    cmp al,0a7h
    jne .chain
    int 0fh
.chain:
    pop dx
    pop ax
    jmp far [cs:timer_old]

; Never reads the device or calls its vector. Wait for four BIOS ticks.
await_irq:
    xor ax,ax
    mov es,ax
    mov bx,[es:46ch]
    mov cx,4096
    xor dx,dx
    sti
.wait:
    mov ax,[es:46ch]
    sub ax,bx
    cmp ax,4
    jae .done
    dec dx
    jne .wait
    loop .wait
    xor ax,ax
    retf
.done:
    mov ax,4755h
    retf

resident_sleep db 0
