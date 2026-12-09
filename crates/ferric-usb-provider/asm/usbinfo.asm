; Read-only bus-0 inventory from USBHOST.JLM. Refuse unknown replies.
cpu 386
bits 16
org 0x100
 cld
 push cs
 pop ds
 mov ax,0x1684
 mov bx,0xfd0c
 xor di,di
 mov es,di
 int 0x2f
 push cs
 pop ds
 mov ax,es
 or ax,di
 jz missing
 mov [entry],di
 mov [entry+2],es
 xor ax,ax
 call far [entry]
 jc unknown
 cmp ax,1
 jne unknown
 cmp bx,0xfd0c
 jne unknown
 mov ax,1
 call far [entry]
 jc unknown
 test ax,ax
 jnz unknown
 cmp dx,0x5549
 jne unknown
 cmp bx,256
 ja unknown
 mov [ohci],bx
 shr ebx,16
 cmp bx,256
 ja unknown
 mov [ehci],bx
 mov dx,ok
 call puts
 mov ax,[ohci]
 call hex16
 mov dx,second
 call puts
 mov ax,[ehci]
 call hex16
 mov dx,crlf
 call puts
 mov ax,0x4c00
 int 0x21
missing:
 mov dx,absent
 call puts
 mov ax,0x4c09
 int 0x21
unknown:
 mov dx,refuse
 call puts
 mov ax,0x4c05
 int 0x21
puts:
 mov ah,9
 int 0x21
 ret
hex16:
 mov bx,ax
 mov cx,4
.next:
 rol bx,4
 mov dl,bl
 and dl,15
 add dl,'0'
 cmp dl,'9'
 jbe .emit
 add dl,7
.emit:
 push bx
 push cx
 mov ah,2
 int 0x21
 pop cx
 pop bx
 loop .next
 ret
entry: dd 0
ohci: dw 0
ehci: dw 0
ok: db 'USBINFO: status=0 ohci=','$'
second: db ' ehci=','$'
crlf: db 13,10,'$'
absent: db 'USBINFO: status=9 (module not loaded)',13,10,'$'
refuse: db 'USBINFO: status=5 (inventory refused)',13,10,'$'
