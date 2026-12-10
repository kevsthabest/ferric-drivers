; Unstarted OHCI prepare/release only. Keep the DOS arena on an unknown return.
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
 jz .missing
 mov [entry],di
 mov [entry+2],es
 xor ax,ax
 call far [entry]
 jc .refuse
 cmp ax,1
 jne .refuse
 cmp bx,0xfd0c
 jne .refuse
 mov bx,cs
 add bx,((arena-$$)+0x100)/16
 jc .refuse
 mov ax,2
 call far [entry]
 pushf
 push cs
 pop ds
 popf
 jc .retain
 cmp dx,0x5550
 jne .retain
 cmp ax,5
 ja .retain
 jmp .exit
.missing:
 mov ax,9
 jmp .exit
.refuse:
 mov ax,5
 jmp .exit
.retain:
 mov al,7
 call report
 mov dx,((program_end-$$)+0x100+15)/16
 mov ax,0x3107
 int 0x21
.exit:
 push ax
 call report
 pop ax
 mov ah,0x4c
 int 0x21
report:
 push ax
 mov dx,msg
 mov ah,9
 int 0x21
 pop ax
 mov dl,al
 add dl,'0'
 mov ah,2
 int 0x21
 mov dx,crlf
 mov ah,9
 int 0x21
 ret
entry: dd 0
msg: db 'USBPREP: status=','$'
crlf: db 13,10,'$'
align 16, db 0
arena: times 16384 db 0
program_end:
