; Shared-link emulator-only TSR. Handler matches the independently verified
; USBM33 implementation; SHRFAT already owns and armed the routed mouse.
cpu 386
bits 16
org 0x100
    push cs
    pop ds
    mov ax,0x3533
    int 0x21
    mov ax,es
    or ax,bx
    jz available
    cmp byte [es:bx],0xcf
    jne refusal
available:
    mov ax,0x1684
    mov bx,0xfd0e
    xor di,di
    mov es,di
    int 0x2f
    push cs
    pop ds
    mov ax,es
    or ax,di
    jz refusal
    mov [entry],di
    mov [entry+2],es
    mov ax,0x1b                 ; dedicated fixture marker, no event consumed
    call far [entry]
    jc refusal
    cmp eax,0x5333334d          ; "M33S"
    jne refusal
    push cs
    pop ds
    mov dx,int33_handler
    mov ax,0x2533
    int 0x21
    mov dx,ok
    mov ah,9
    int 0x21
    mov dx,((resident_end-$$)+0x100+15)/16
    mov ax,0x3100
    int 0x21
refusal:
    push cs
    pop ds
    mov dx,failed
    mov ah,9
    int 0x21
    mov ax,0x4c05
    int 0x21
ok: db 'SHRM33: status=0',13,10,'$'
failed: db 'SHRM33: status=5',13,10,'$'

; Deliberately limited fixture: detection, state, consumable mickeys.
; No cursor rendering, callback, or production replacement of DOS mouse drivers.
int33_handler:
 cmp ax,0
 je .detect
 cmp ax,3
 je .status
 cmp ax,4
 je .position
 cmp ax,7
 je .horizontal
 cmp ax,8
 je .vertical
 cmp ax,0x0b
 je .mickeys
 cmp ax,0x31
 je .bounds
 iret
.detect:
 push ds
 push cs
 pop ds
 call int33_collect
 mov word [mickey_x],0
 mov word [mickey_y],0
 mov word [min_x],0
 mov word [min_y],0
 mov word [max_x],639
 mov word [max_y],199
 mov word [mouse_x],320
 mov word [mouse_y],100
 pop ds
 mov ax,0xffff
 mov bx,3
 iret
.bounds:
 push ds
 push cs
 pop ds
 mov ax,[min_x]
 mov bx,[min_y]
 mov cx,[max_x]
 mov dx,[max_y]
 pop ds
 iret
.position:
 push ds
 push cs
 pop ds
 call int33_collect
 mov [mouse_x],cx
 mov [mouse_y],dx
 call int33_clamp
 pop ds
 iret
.horizontal:
 push ds
 push cs
 pop ds
 cmp cx,dx
 jg .preserve
 mov [min_x],cx
 mov [max_x],dx
 jmp .range_set
.vertical:
 push ds
 push cs
 pop ds
 cmp cx,dx
 jg .preserve
 mov [min_y],cx
 mov [max_y],dx
.range_set:
 call int33_clamp
.preserve:
 pop ds
 iret
.status:
 push ds
 push cs
 pop ds
 call int33_collect
 mov bx,[button_state]
 mov cx,[mouse_x]
 mov dx,[mouse_y]
 pop ds
 iret
.mickeys:
 push ds
 push cs
 pop ds
 call int33_collect
 mov cx,[mickey_x]
 mov dx,[mickey_y]
 mov word [mickey_x],0
 mov word [mickey_y],0
 pop ds
 iret
int33_collect:
 pushad
 push es
 mov ax,0x1d
 call far [entry]
 push cs
 pop ds
 test eax,0x0100_0000
 jz .done
 movsx bx,al
 movsx cx,ah
 add [mickey_x],bx
 add [mickey_y],cx
 ; Add in 32 bits first: signed 16-bit application limits can
 ; include either end point, so do not wrap inside the clamp.
 movsx edx,word [mouse_x]
 movsx esi,bx
 add edx,esi
 movsx esi,word [min_x]
 cmp edx,esi
 jge .x_low
 mov edx,esi
.x_low:
 movsx esi,word [max_x]
 cmp edx,esi
 jle .x_done
 mov edx,esi
.x_done:
 mov [mouse_x],dx
 movsx edx,word [mouse_y]
 movsx esi,cx
 add edx,esi
 movsx esi,word [min_y]
 cmp edx,esi
 jge .y_low
 mov edx,esi
.y_low:
 movsx esi,word [max_y]
 cmp edx,esi
 jle .y_done
 mov edx,esi
.y_done:
 mov [mouse_y],dx
 shr eax,16
 and ax,7
 mov [button_state],ax
.done:
 pop es
 popad
 ret
int33_clamp:
 push ax
 mov ax,[mouse_x]
 cmp ax,[min_x]
 jge .x_min
 mov ax,[min_x]
.x_min:
 cmp ax,[max_x]
 jle .clamped_x
 mov ax,[max_x]
.clamped_x:
 mov [mouse_x],ax
 mov ax,[mouse_y]
 cmp ax,[min_y]
 jge .y_min
 mov ax,[min_y]
.y_min:
 cmp ax,[max_y]
 jle .clamped_y
 mov ax,[max_y]
.clamped_y:
 mov [mouse_y],ax
 pop ax
 ret
min_x: dw 0
min_y: dw 0
max_x: dw 639
max_y: dw 199
button_state: dw 0
mickey_x: dw 0
mickey_y: dw 0
mouse_x: dw 320
mouse_y: dw 100
entry: dd 0
resident_end:
