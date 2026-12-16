; SPDX-License-Identifier: GPL-2.0-only
; Disposable independent DOS client. Never touches the physical PIC.
bits 16
org 100h
    push cs
    pop ds
    mov byte [stage],'1'
    xor cx,cx
    mov cl,[80h]
    mov si,81h
.skip:
    or cx,cx
    jz near fail
    lodsb
    dec cx
    cmp al,' '
    je .skip
    cmp al,9
    je .skip
    cmp al,'1'
    je .number
    cmp al,'2'
    jne fail
.number:
    mov [ordinal],al
    mov [pass_msg+9],al
    mov byte [stage],'2'
    mov dx,33dh
    in al,dx
    cmp al,0a7h
    jne fail
    mov byte [stage],'3'
    mov ax,350fh
    int 21h
    mov [previous],bx
    mov [previous+2],es
    mov ax,250fh
    mov dx,irq7
    int 21h
    mov dx,33dh
    mov al,51h
    out dx,al
    mov dx,33ah
    in al,dx
    mov [source_offset],al
    inc dx
    in al,dx
    mov [source_offset+1],al
    inc dx
    in al,dx
    mov [source_page],al
    mov al,7
    out 0ah,al
    xor al,al
    out 0ch,al
    mov al,[source_offset]
    out 06h,al
    mov al,[source_offset+1]
    out 06h,al
    mov al,2
    out 07h,al
    xor al,al
    out 07h,al
    mov al,[source_page]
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
    xor ax,ax
    mov es,ax
    mov bp,[es:46ch]
    mov bx,4096
    xor cx,cx
    mov byte [stage],'4'
    sti
.wait:
    cmp byte [seen],0
    jne .received
    loop .wait
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,36
    jae bad
    dec bx
    jnz .wait
    jmp bad
.received:
    mov byte [stage],'5'
    ; Leave several ticks for a duplicate IRQ to become visible.
    mov bp,[es:46ch]
    mov bx,4096
    xor cx,cx
.observe:
    mov ax,[es:46ch]
    sub ax,bp
    cmp ax,4
    jae .check
    loop .observe
    dec bx
    jnz .observe
    jmp bad
.check:
    mov byte [stage],'6'
    cmp byte [seen],1
    jne bad
    mov byte [stage],'7'
    cmp word [status],6000h
    jne bad
    mov dx,33dh
    in al,dx
    mov ah,[ordinal]
    add ah,20h
    cmp al,ah
    jne bad
    call restore
    mov dx,pass_msg
    mov ah,9
    int 21h
    mov ax,4c00h
    int 21h
bad:
    call restore
fail:
    mov dx,fail_msg
    mov ah,9
    int 21h
    mov ax,4c01h
    int 21h
restore:
    push ds
    lds dx,[previous]
    mov ax,250fh
    int 21h
    pop ds
    ret
reg_out:
    push ax
    mov dx,343h
    mov al,bl
    out dx,al
    inc dx
    pop ax
    out dx,ax
    ret
irq7:
    push ax
    push dx
    mov dx,344h
    in ax,dx
    mov [cs:status],ax
    inc byte [cs:seen]
    mov dx,33eh
    mov al,67h
    out dx,al
    pop dx
    pop ax
    iret
previous dd 0
source_offset dw 0
source_page db 0
ordinal db 0
seen db 0
status dw 0
pass_msg db 'GUSGUEST ?: independent IRQ7 PASS',13,10,'$'
fail_msg db 'GUSGUEST: independent IRQ7 FAIL stage='
stage db '0',13,10,'$'
