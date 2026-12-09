; Logical disconnect only. Never falls back to ATHSTOP or unloading.
cpu 386
bits 16
org 0x100
 push cs
 pop ds
 mov ax,0x1684
 mov bx,0xfd0a
 xor di,di
 mov es,di
 int 0x2f
 mov [entry],di
 mov [entry+2],es
 mov ax,es
 or ax,di
 jz .missing
 mov ax,0x27
 call far [entry]
 jc .unsupported
 cmp bx,0x5744
 jne .unsupported
 cmp ax,0
 je .report
 cmp ax,2
 je .report
 cmp ax,7
 je .report
.unsupported:
 mov ax,5
 jmp .report
.missing:
 mov ax,9
.report:
 mov [status],ax
 mov dx,msg
 mov ah,9
 int 0x21
 mov dl,[status]
 add dl,'0'
 mov ah,2
 int 0x21
 mov dx,crlf
 mov ah,9
 int 0x21
 mov ax,[status]
 mov ah,0x4c
 int 0x21
entry: dd 0
status: dw 0
msg: db 'ATHDISC: status=$'
crlf: db 13,10,'$'
