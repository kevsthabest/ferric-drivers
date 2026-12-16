; SPDX-License-Identifier: GPL-2.0-only
; Independent FreeDOS COM client, paired with the test-only /FMPURESID.
bits 16
org 100h
    push cs
    pop ds
%ifdef MPU_SB_TEST
    ; CI invokes this same binary as "MPUSB.COM /C" in the no-MPU boot.
    cmp word [81h], 2f20h
    jne .with_mpu
    cmp byte [83h], 'C'
    je sb_control
    cmp byte [83h], 'W'
    je capture_tail
.with_mpu:
%endif
%ifdef MPU_STANDARD_TEST
    cmp word [81h], 2f20h
    jne .normal
    cmp byte [83h], 'N'
    je stock_probe
.normal:
%else
    mov dx, 332h
    in al, dx
    cmp al, 0a7h
    jne failed_unowned
%endif
    mov byte [stage], '1'
    mov ax, 3571h
    int 21h
    mov [old_offset], bx
    mov [old_segment], es
    mov ax, 2571h
    mov dx, irq9
    int 21h

    mov byte [stage], '2'
%ifdef MPU_MASK_TEST
    call mask_hold
    jc failed
%endif
%ifdef MPU_STANDARD_TEST
    call sb_begin
    jc failed
%endif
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
    mov byte [stage], '3'
%ifndef MPU_STANDARD_TEST
%ifdef MPU_SB_TEST
    call sb_begin
    jc failed
%endif
    mov dx, 332h
    mov al, 2
    out dx, al
%endif
%ifdef MPU_MASK_TEST
    mov byte [stage], 'M'
    call mask_release_in_order
    jc failed
%endif
    ; Do not read the MPU while waiting. Only the real-mode ISR can
    ; set 'seen', while this independent program remains active.
    mov byte [stage], '4'
    push es
    xor ax, ax
    mov es, ax
    mov bp, [es:46ch]
    sti
    mov bx, 8192
    xor cx, cx
.wait:
    cmp byte [seen], 0
    jne .ready
    loop .wait
    mov ax, [es:46ch]
    sub ax, bp
    cmp ax, 36
    jae .expired
    dec bx
    jnz .wait
.expired:
    pop es
    jmp failed
.ready:
    pop es
    mov byte [stage], '5'
    cmp byte [seen], 1
    jne failed
    cmp byte [reply], 0f0h
    jne failed
%ifndef MPU_STANDARD_TEST
    mov dx, 332h
    mov byte [stage], '6'
    mov al, 5
    out dx, al
    in al, dx
    cmp al, 5ah
    jne failed
%endif
    call restore
%ifdef MPU_SB_TEST
    mov byte [stage], '7'
    ; Check SB completion only after the MPU IRQ. Passing requires that
    ; the digital DMA hadn't completed at the point MPU was delivered.
    cmp byte [sb_at_mpu], 0
    jne .sb_bad
    mov byte [stage], '8'
    mov ax, [sb_dma_at_mpu]
    or ax, ax
    jz .sb_bad
    cmp ax, 12287     ; strictly below the programmed starting count
    jae .sb_bad
    mov byte [stage], '9'
    call sb_wait
    jc .sb_bad
    call sb_restore
    jmp .sb_ok
.sb_bad:
    call sb_restore
    jmp failed_unowned
.sb_ok:
%endif
    mov dx, pass_msg
    mov ah, 9
    int 21h
    mov ax, 4c00h
    int 21h
failed:
%ifdef MPU_SB_TEST
    call sb_restore
%endif
    call restore
failed_unowned:
    mov dx, fail_msg
    mov ah, 9
    int 21h
    mov ax, 4c01h
    int 21h

restore:
%ifdef MPU_MASK_TEST
    call mask_restore
%endif
%ifndef MPU_STANDARD_TEST
    mov dx, 332h
    mov al, 3
    out dx, al
%endif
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
%ifdef MPU_SB_TEST
    mov al, [cs:sb_done]
    mov [cs:sb_at_mpu], al
    xor al, al
    out 0ch, al
    in al, 03h
    mov ah, al
    in al, 03h
    xchg al, ah
    mov [cs:sb_dma_at_mpu], ax
%endif
%ifdef MPU_PIC_TEST
    ; Real, specific PIC commands. There is no private gate call in this client.
%ifdef MPU_PIC_REVERSED
    mov al, 62h
    out 20h, al
    mov al, 61h
    out 0a0h, al
%else
    mov al, 61h
    out 0a0h, al
    mov al, 62h
    out 20h, al
%endif
%endif
    inc byte [cs:seen]
    pop dx
    pop ax
    iret

old_offset dw 0
old_segment dw 0
seen db 0
reply db 0
%ifdef MPU_MASK_TEST
mask_hold:
    in al, 21h
    mov [saved_master], al
    or al, 4
    out 21h, al
    in al, 0a1h
    mov [saved_slave], al
    or al, 2
    out 0a1h, al
    mov byte [mask_hooked], 1
    in al, 21h
    test al, 4
    jz mask_bad
    in al, 0a1h
    test al, 2
    jz mask_bad
    clc
    ret

mask_release_in_order:
    mov di, 3
    call mask_wait
    jc mask_bad
    in al, 21h
    and al, 0fbh
    out 21h, al
    in al, 21h
    test al, 4
    jnz mask_bad
    mov di, 2
    call mask_wait
    jc mask_bad
    in al, 0a1h
    and al, 0fdh
    out 0a1h, al
    in al, 0a1h
    test al, 2
    jnz mask_bad
    clc
    ret

mask_wait:
    push es
    xor ax, ax
    mov es, ax
    mov bp, [es:46ch]
    mov bx, 8192
    xor cx, cx
    sti
.wait:
    cmp byte [seen], 0
    jne .bad
    mov ax, [es:46ch]
    sub ax, bp
    cmp ax, di
    jae .good
    loop .wait
    dec bx
    jnz .wait
.bad:
    pop es
    stc
    ret
.good:
    pop es
    clc
    ret

mask_restore:
    cmp byte [mask_hooked], 0
    je .done
    mov al, [saved_slave]
    out 0a1h, al
    mov al, [saved_master]
    out 21h, al
    mov byte [mask_hooked], 0
.done:
    ret

mask_bad:
    stc
    ret

mask_hooked db 0
saved_slave db 0
saved_master db 0
%endif

%ifdef MPU_STANDARD_TEST
pass_msg db 'MPUSTD: standard MPU ports, timed IRQ9 during SB DMA, then IRQ5 PASS',13,10,'$'
stock_probe:
    mov dx, 331h
    in al, dx
    cmp al, 0ffh
    jne failed_unowned
    mov dx, stock_msg
    mov ah, 9
    int 21h
    mov ax, 4c00h
    int 21h
stock_msg db 'MPUSTD: stock MPU port unowned PASS',13,10,'$'
%elifdef MPU_SB_TEST
pass_msg db 'MPUSB: timed IRQ9 during SB16 DMA, followed by IRQ5 PASS',13,10,'$'
%else
pass_msg db 'MPUGUEST: separate DOS program received timed IRQ9 PASS',13,10,'$'
%endif
fail_msg db 'MPUGUEST: FAIL stage='
stage db '0',13,10,'$'

%ifdef MPU_SB_TEST
capture_tail:
    ; Leave time for the queued sample to reach the WAV sink after SB DMA
    ; finishes. Wait on BIOS time only; do not touch MPU or DSP ports.
    xor ax, ax
    mov es, ax
    mov bp, [es:46ch]
    mov bx, 8192
    xor cx, cx
    sti
.wait:
    mov ax, [es:46ch]
    sub ax, bp
    cmp ax, 18
    jae .ok
    loop .wait
    dec bx
    jne .wait
    mov ax, 4c01h
    int 21h
.ok:
    mov ax, 4c00h
    int 21h

%include "sbvoice.inc"
%endif
