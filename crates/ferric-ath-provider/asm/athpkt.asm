; Query this JLM's ownership/connected state before probing INT 60h.
; Does not install, register, send, or alter any packet-driver vector.
cpu 386
bits 16
org 0x100
start:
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
 mov ax,0x2c
 call far [entry]
 jc .not_ready
 cmp bx,0x5758
 jne .not_ready
 mov [pic_a1],cl
 mov byte [pic_a1_ok],1
 cmp ax,1
 jne .not_ready
 mov ax,0x3560
 int 0x21
 cmp bx,0xfff4
 ja .bad
 cmp dword [es:bx+3],0x20544b50
 jne .bad
 cmp dword [es:bx+7],0x52565244
 jne .bad
 mov ax,0x01ff                     ; driver_info via real-mode stub
 int 0x60
 jc .bad
 cmp al,2
 jne .bad
 cmp cx,0x100
 jne .bad
 push cs
 pop ds
 push cs
 pop es
 mov di,addr
 xor bx,bx
 mov cx,6
 mov ax,0x0600                     ; get_address, handle 0
 int 0x60
 jc .bad
 cmp cx,6
 jne .bad
 mov ax,[addr]
 or ax,[addr+2]
 or ax,[addr+4]
 jz .bad
 test byte [addr],1
 jnz .bad
 xor al,al
 jmp .report
.missing:
 mov al,9
 jmp .report
.not_ready:
 mov al,5
 jmp .report
.bad:
 mov al,1
.report:
 push cs
 pop ds
 mov [status],al
 mov dx,msg
 mov ah,9
 int 0x21
 mov dl,[status]
 add dl,'0'
 mov ah,2
 int 0x21
 cmp byte [pic_a1_ok],1
 jne .no_a1
 mov dx,msg_a1
 mov ah,9
 int 0x21
 mov dl,[pic_a1]
 shr dl,4
 call .print_hex_nibble
 mov dl,[pic_a1]
 call .print_hex_nibble
.no_a1:
 mov dx,crlf
 mov ah,9
 int 0x21
 mov al,[status]
 mov ah,0x4c
 int 0x21
.print_hex_nibble:
 and dl,0x0f
 add dl,'0'
 cmp dl,'9'
 jbe .emit_hex
 add dl,7
.emit_hex:
 mov ah,2
 int 0x21
 ret
entry: dd 0
addr: times 6 db 0
status: db 0
pic_a1: db 0
pic_a1_ok: db 0
msg: db 'ATHPKT: status=$'
msg_a1: db ' a1=$'
crlf: db 13,10,'$'
