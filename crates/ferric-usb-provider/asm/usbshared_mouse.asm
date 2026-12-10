; Disposable shared-link proof. This is a report client, not an INT 33h TSR.
cpu 386
bits 16
org 0x100
    push cs
    pop ds
    mov ax,0x1684
    mov bx,0xfd0e
    xor di,di
    mov es,di
    int 0x2f
    push cs
    pop ds
    mov ax,es
    or ax,di
    jz .bad
    mov [entry],di
    mov [entry+2],es
    mov dx,await_msg
    mov ah,9
    int 0x21
    mov ah,0
    int 0x1a
    mov [start_tick],dx
.poll:
    mov ax,0x1c
    call far [entry]
    push cs
    pop ds
    cmp eax,0x0101f90d
    je .ok
    mov ah,0
    int 0x1a
    sub dx,[start_tick]
    cmp dx,91
    jb .poll
.bad:
    mov ax,0x4c08
    int 0x21
.ok:
    mov dx,ok_msg
    mov ah,9
    int 0x21
    mov ax,0x4c00
    int 0x21
entry: dd 0
start_tick: dw 0
await_msg: db 'SHRMSE: awaiting',13,10,'$'
ok_msg: db 'SHRMSE: button=1 relative=13,-7 verified',13,10,'$'
