; SPDX-License-Identifier: GPL-2.0-only
; Source-only scratch VM test. The VM has a PCI audio device but no ISA
; SB card, so all these accesses must be serviced by resident VSBHDA.
%define SB_SAMPLE_COUNT 12288
sb_control:
    mov byte [stage], '3'
    call sb_begin
    jc .bad
    mov byte [stage], '9'
    call sb_wait
    jc .bad
    call sb_restore
    mov dx, sb_control_msg
    mov ah, 9
    int 21h
    mov ax, 4c00h
    int 21h
.bad:
    call sb_restore
    jmp failed_unowned

sb_begin:
    mov dx, 226h
    mov al, 1
    out dx, al
    ; SB reset protocol: hold reset for several I/O cycles.
    mov cx, 64
.reset_delay:
    in al, dx
    loop .reset_delay
    xor al, al
    out dx, al
    mov dx, 22eh
    xor cx, cx
.wait_reset:
    in al, dx
    test al, 80h
    jnz .reset_ready
    loop .wait_reset
    stc
    ret
.reset_ready:
    mov dx, 22ah
    in al, dx
    cmp al, 0aah
    jne .fail

    mov ax, 350dh
    int 21h
    mov [sb_old_offset], bx
    mov [sb_old_segment], es
    mov ax, 250dh
    mov dx, sb_irq
    int 21h
    mov byte [sb_hooked], 1

    ; Choose a 16 KiB physical boundary within the statically allocated
    ; buffer so 12 KiB never crosses the 8237's 64 KiB rollover.
    mov ax, cs
    add ax, (sample_space-$$+100h+15)/16
    add ax, 03ffh
    and ax, 0fc00h
    mov es, ax
    xor di, di
    mov cx, SB_SAMPLE_COUNT
    cld
.samples:
    mov al, 20h
    test cl, 16
    jz .store
    mov al, 0e0h
.store:
    stosb
    loop .samples

    mov al, 5
    out 0ah, al
    xor al, al
    out 0ch, al
    mov ax, es
    mov bx, ax
    shl ax, 4
    out 02h, al
    mov al, ah
    out 02h, al
    mov ax, bx
    shr ax, 12
    out 83h, al
    mov ax, SB_SAMPLE_COUNT-1
    out 03h, al
    mov al, ah
    out 03h, al
    mov al, 49h      ; single, memory to device, increment, DMA 1
    out 0bh, al
    mov al, 1
    out 0ah, al

    mov si, sb_commands
.command:
    lodsb
    call sb_send
    jc .fail
    cmp si, sb_commands_end
    jne .command
    clc
    ret
.fail:
    stc
    ret

sb_commands:
    db 0d1h, 41h, 56h, 22h, 0c0h, 0
    dw SB_SAMPLE_COUNT-1
sb_commands_end:

sb_send:
    push ax
    mov dx, 22ch
    xor cx, cx
.wait_write:
    in al, dx
    test al, 80h
    jz .ready_write
    loop .wait_write
    pop ax
    stc
    ret
.ready_write:
    pop ax
    out dx, al
    clc
    ret

sb_wait:
    push es
    xor ax, ax
    mov es, ax
    mov bp, [es:46ch]
    mov bx, 8192
    xor cx, cx
.wait:
    cmp byte [sb_done], 1
    je .ok
    loop .wait
    mov ax, [es:46ch]
    sub ax, bp
    cmp ax, 54
    jae .expired
    dec bx
    jnz .wait
.expired:
    pop es
    stc
    ret
.ok:
    pop es
    clc
    ret

sb_restore:
    cmp byte [sb_hooked], 0
    je .done
    mov al, 0d0h
    call sb_send
    mov al, 5
    out 0ah, al
    push ds
    lds dx, [sb_old_offset]
    mov ax, 250dh
    int 21h
    pop ds
    mov byte [sb_hooked], 0
.done:
    ret

sb_irq:
    push ax
    push dx
    mov dx, 22eh
    in al, dx
    inc byte [cs:sb_done]
    mov al, 20h
    out 20h, al
    pop dx
    pop ax
    iret

sb_old_offset dw 0
sb_old_segment dw 0
sb_hooked db 0
sb_done db 0
sb_at_mpu db 0ffh
sb_dma_at_mpu dw 0ffffh
sb_control_msg db 'MPUSB: SB16-only DMA and IRQ5 PASS',13,10,'$'
sample_space:
    times (16384 + SB_SAMPLE_COUNT) db 0
