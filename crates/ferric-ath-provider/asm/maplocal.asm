; Fixed-board MMIO control. No commands to start or power CardBus.
cpu 386
bits 16
org 100h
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
 jz .bad
 xor ax,ax
 call far [entry]
 cmp bx,0xfd0a
 jne .bad
 cmp ax,1
 jne .bad
 push cs
 pop es
 mov di,record
 mov ax,0x12
 call far [entry]
 jc .bad
 test ax,ax
 jnz .bad
 mov dx,msg
 mov ah,9
 int 21h
 mov si,record
 mov cx,128
.next:
 lodsb
 mov bl,al
 shr al,4
 call nibble
 mov al,bl
 and al,15
 call nibble
 loop .next
 mov dx,crlf
 mov ah,9
 int 21h
 mov al,[record+4]
 mov ah,0x4c
 ; Status 8/9/10: bounded observation refused, no retained mapping.
 ; Coordinator still verifies restoration, preserving the raw record.
 cmp al,8
 jb .exit
 cmp al,10
 ja .exit
 xor al,al
.exit:
 int 21h
.bad:
 mov ax,0x4c09
 int 21h
nibble:
 add al,'0'
 cmp al,'9'
 jbe .digit
 add al,7
.digit:
 push ax
 push bx
 push cx
 push si
 mov dl,al
 mov ah,2
 int 21h
 pop si
 pop cx
 pop bx
 pop ax
 ret
entry: dd 0
record: times 128 db 0
msg: db 'MAPLOCAL: record=$'
crlf: db 13,10,'$'
