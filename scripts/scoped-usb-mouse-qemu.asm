; SPDX-License-Identifier: GPL-2.0-only
; Actual QEMU OHCI-to-INT33 leg, independent of the mocked callback tests.
cpu 386
bits 16
org 0x100
cell equ 2 * (80 * 12 + 40)
    push cs
    pop ds
    xor ax,ax
    int 0x33
    cmp ax,0xffff
    jne fail
    mov ax,0xb800
    mov es,ax
    mov ax,[es:cell]
    mov [saved],ax
    mov word [es:cell],0x0758
    mov ax,1
    int 0x33
    mov ax,1
    int 0x33
    cmp word [es:cell],0x7058
    jne restore
    mov ax,2
    int 0x33
    cmp word [es:cell],0x0758
    jne restore
    mov ax,[saved]
    mov [es:cell],ax
    mov dx,await_press
    call say
    mov bp,0xffff
.press:
    mov ax,5
    xor bx,bx
    int 0x33
    test bx,bx
    jnz .pressed
    dec bp
    jnz .press
    jmp fail
.pressed:
    cmp bx,1
    jne fail
    test ax,1
    jz fail
    mov dx,await_release
    call say
    mov bp,0xffff
.release:
    mov ax,6
    xor bx,bx
    int 0x33
    test bx,bx
    jnz .released
    dec bp
    jnz .release
    jmp fail
.released:
    cmp bx,1
    jne fail
    test ax,1
    jnz fail
    mov dx,ok
    call say
    mov ax,0x4c00
    int 0x21
restore:
    mov ax,[saved]
    mov [es:cell],ax
fail:
    mov ax,0x4c01
    int 0x21
say:
    mov ah,9
    int 0x21
    ret
await_press db 'M33TEST: awaiting OHCI button press',13,10,'$'
await_release db 'M33TEST: release awaiting OHCI button',13,10,'$'
ok db 'M33TEST: OHCI press/release and DOS cursor PASS',13,10,'$'
saved dw 0
