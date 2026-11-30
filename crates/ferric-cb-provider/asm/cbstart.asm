; CBSTART: standalone CardBus provider, no override of resource gates.
cpu 386
bits 16
org 0x100
 push cs
 pop ds
 cld
 mov ax,0x1684
 mov bx,0xfd09
 xor di,di
 mov es,di
 int 0x2f
 mov [entry],di
 mov [entry+2],es
 mov ax,es
 or ax,di
 jnz .found
 mov ax,9
 jmp .report
.found:
 ; Exact DOS tail " /R" (case insensitive); reject every other argument.
 xor bx,bx
 mov ax,0x0b
 cmp byte [0x80],0
 je .invoke
 cmp byte [0x80],3
 jne .badarg
 cmp word [0x81],0x2f20
 jne .badarg
 mov al,[0x83]
 and al,0xdf
 cmp al,'R'
 jne .badarg
 mov ax,0x0f
.invoke:
 call far [entry]
 jnc .report
 mov ax,8
 jmp .report
.badarg:
 mov ax,1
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
 ; Read-only trace query, never replaces the original exit status.
 mov ax,[entry+2]
 or ax,[entry]
 jz .exit
 push cs
 pop es
 mov di,trace
 mov ax,0x0e
 call far [entry]
 jc .exit
 test ax,ax
 jnz .exit
 mov dx,trace_msg
 mov ah,9
 int 0x21
 mov si,trace
 mov cx,24
.hex:
 lodsb
 mov bl,al
 shr al,4
 call nibble
 mov al,bl
 and al,15
 call nibble
 loop .hex
 mov dx,crlf
 mov ah,9
 int 0x21
.exit:
 mov ax,[status]
 mov ah,0x4c
 int 0x21
nibble:
 add al,'0'
 cmp al,'9'
 jbe .digit
 add al,7
.digit:
 mov dl,al
 mov ah,2
 int 0x21
 ret
entry: dd 0
trace: times 24 db 0
trace_msg: db 'CBSTART: trace_hex=$'
status: dw 0
msg: db 'CBSTART: status=$'
crlf: db 13,10,'$'
