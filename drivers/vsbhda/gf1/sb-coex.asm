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
    mov dx,33dh
    in al,dx
    cmp al,0a7h
    jne failed_unowned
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
    mov dx,33ah
    in al,dx
    mov [dma3_addr],al
    inc dx
    in al,dx
    mov [dma3_addr+1],al
    inc dx
    in al,dx
    mov [dma3_page],al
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
    mov al,4bh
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
    mov dx,33dh
    mov al,51h
    out dx,al
    in al,dx
    cmp al,5ah
    jne failure
    mov dx,344h
    in ax,dx
    test ax,4000h
    jz failure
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
    call sb_restore
    mov dx,passed
    mov ah,9
    int 21h
    mov ax,4c00h
    int 21h
failure:
    call sb_restore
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

dma3_addr dw 0
dma3_page db 0
passed db 'GUSSB: GF1 upload during stock SB16 DMA, then IRQ5 PASS',13,10,'$'
fail_text db 'GUSSB: FAIL stage='
stage db '0',13,10,'$'
%include "sb-coex-voice.inc"
