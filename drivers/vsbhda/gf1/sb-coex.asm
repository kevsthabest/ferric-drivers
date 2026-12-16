; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 100h
%define SB_SAMPLE_COUNT 12288
    push cs
    pop ds
    cmp byte [82h],'C'
    jne combined
    jmp sb_control
combined:
    mov byte [stage],'1'
    mov ax,350fh
    int 21h
    mov [gus_old],bx
    mov [gus_old+2],es
    mov ax,250fh
    mov dx,gus_irq
    int 21h
    mov byte [gus_hooked],1
    mov byte [stage],'2'
    call sb_begin
    jc failure
    mov byte [stage],'3'
    ; Start GUS after stock SB has consumed, but not finished, its 12 KiB.
    xor ax,ax
    mov es,ax
    mov bp,[es:46ch]
    mov bx,4096
    xor cx,cx
.await_sb:
    xor al,al
    out 0ch,al
    in al,03h
    mov ah,al
    in al,03h
    xchg al,ah
    cmp byte [sb_done],0
    jne failure
    cmp ax,SB_SAMPLE_COUNT-1
    jb .advanced
    loop .await_sb
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,8
    jae failure
    dec bx
    jnz .await_sb
    jmp failure
.advanced:
    mov byte [stage],'4'
    ; Standard 8237 address/page from this DOS client's own sample bytes.
    mov ax,cs
    xor dx,dx
    shl ax,1
    rcl dx,1
    shl ax,1
    rcl dx,1
    shl ax,1
    rcl dx,1
    shl ax,1
    rcl dx,1
    add ax,gus_sample
    adc dx,0
    mov [dma3_addr],ax
    mov [dma3_page],dl
    mov al,7
    out 0ah,al
    xor al,al
    out 0ch,al
    mov al,[dma3_addr]
    out 06h,al
    mov al,[dma3_addr+1]
    out 06h,al
    mov al,2
    out 07h,al
    xor al,al
    out 07h,al
    mov al,[dma3_page]
    out 82h,al
    mov al,5bh ; unsupported auto-init, must refuse
    out 0bh,al
    mov al,3
    out 0ah,al
    mov bl,4ch
    mov ax,0700h
    call reg_out
    mov ax,0700h
    call reg_out
    mov bl,42h
    mov ax,20h
    call reg_out
    mov bl,41h
    mov ax,2100h
    call reg_out
    mov dx,344h
    in ax,dx
    test ax,4100h
    jnz failure
    cmp byte [gus_seen],0
    jne failure
    xor al,al
    out 0ch,al
    in al,07h
    mov ah,al
    in al,07h
    xchg al,ah
    cmp ax,2
    jne failure
    mov al,4bh
    out 0bh,al
    mov bl,41h
    mov ax,2100h
    call reg_out
    mov byte [stage],'7'
    xor ax,ax
    mov es,ax
    mov bp,[es:46ch]
    mov bx,4096
    xor cx,cx
.wait_gus:
    cmp byte [gus_seen],0
    jne .gus_done
    loop .wait_gus
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,6
    jae failure
    dec bx
    jnz .wait_gus
    jmp failure
.gus_done:
    cmp byte [gus_seen],1
    jne failure
    test word [gus_status],4000h
    jz failure
    cmp byte [gus_sb_done],0
    jne failure
    mov ax,[gus_sb_count]
    or ax,ax
    jz failure
    cmp ax,SB_SAMPLE_COUNT-1
    jae failure
    mov dx,33eh
    in al,dx
    cmp al,5ah
    jne failure
    mov byte [stage],'5'
    mov bl,02h
    mov ax,4
    call reg_out
    mov bl,04h
    mov ax,4
    call reg_out
    mov bl,05h
    mov ax,0600h
    call reg_out
    mov bl,0ah
    mov ax,4
    call reg_out
    mov bl,01h
    mov ax,0020h
    call reg_out
    mov bl,0ch
    mov ax,0f00h
    call reg_out
    mov bl,09h
    mov ax,0fff0h
    call reg_out
    mov bl,0
    mov ax,0800h
    call reg_out
    cmp byte [sb_done],0
    jne failure
    mov byte [stage],'6'
    call sb_wait
    jc failure
    cmp byte [sb_done],1
    jne failure
    cmp byte [gus_seen],1
    jne failure
    call sb_restore
    call gus_restore
    mov dx,passed
    mov ah,9
    int 21h
    mov ax,4c00h
    int 21h
failure:
    call sb_restore
    call gus_restore
failed_unowned:
    mov dx,fail_text
    mov ah,9
    int 21h
    mov ax,4c01h
    int 21h
reg_out:
    push ax
    mov dx,343h
    mov al,bl
    out dx,al
    inc dx
    pop ax
    out dx,ax
    ret

gus_restore:
    cmp byte [gus_hooked],0
    je .done
    push ds
    lds dx,[gus_old]
    mov ax,250fh
    int 21h
    pop ds
    mov byte [gus_hooked],0
.done:
    ret
gus_irq:
    push ax
    push dx
    mov dx,343h
    mov al,41h
    out dx,al
    inc dx
    in ax,dx
    mov [cs:gus_status],ax
    mov al,[cs:sb_done]
    mov [cs:gus_sb_done],al
    xor al,al
    out 0ch,al
    in al,03h
    mov ah,al
    in al,03h
    xchg al,ah
    mov [cs:gus_sb_count],ax
    inc byte [cs:gus_seen]
    mov dx,33eh
    mov al,67h
    out dx,al
    pop dx
    pop ax
    iret

gus_old dd 0
gus_hooked db 0
gus_seen db 0
gus_status dw 0
gus_sb_done db 0ffh
gus_sb_count dw 0ffffh
gus_sample db 18h,0e8h,28h
dma3_addr dw 0
dma3_page db 0
passed db 'GUSSB: normal GF1 DMA triggered IRQ7 during stock SB16 DMA, then IRQ5 PASS',13,10,'$'
fail_text db 'GUSSB: FAIL stage='
stage db '0',13,10,'$'
%include "sb-coex-voice.inc"
