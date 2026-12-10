; Unstarted OHCI prepare/release only. Keep the DOS arena on an unknown return.
cpu 386
bits 16
org 0x100
%ifdef USB_EMU
%define VERB 3
%define MARKER 0x5545
%else
%define VERB 2
%define MARKER 0x5550
%endif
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
 mov ax,VERB
 call far [entry]
 pushf
 push cs
 pop ds
 popf
 jc .retain
 cmp dx,MARKER
 jne .retain
%ifdef USB_EMU
 mov [classes],cl
 test al,al
 jz .keep_success
 cmp al,5
 ja .retain
%else
 cmp ax,5
 ja .retain
%endif
 jmp .exit
.missing:
 mov ax,9
 jmp .exit
.refuse:
 mov ax,5
 jmp .exit
.retain:
%ifdef USB_EMU
 mov ax,7
.keep_success:
 push ax
 call report
 mov dx,((program_end-$$)+0x100+15)/16
 pop ax
 mov ah,0x31
%else
 mov al,7
 call report
 mov dx,((program_end-$$)+0x100+15)/16
 mov ax,0x3107
%endif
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
%ifdef USB_EMU
 push ax
%endif
 mov ah,2
 int 0x21
%ifdef USB_EMU
 pop ax
 test al,al
 jnz .eol
 mov [count],ah
 mov dx,dev_msg
 mov ah,9
 int 0x21
 mov dl,[count]
 shr dl,4
 call hex
 mov dl,[count]
 and dl,15
 call hex
 mov dx,classes_msg
 mov ah,9
 int 0x21
 mov dl,[classes]
 shr dl,4
 call hex
 mov dl,[classes]
 and dl,15
 call hex
.eol:
%endif
 mov dx,crlf
 mov ah,9
 int 0x21
 ret
entry: dd 0
%ifdef USB_EMU
hex:
 add dl,'0'
 cmp dl,'9'
 jbe .print
 add dl,7
.print:
 mov ah,2
 int 0x21
 ret
count: db 0
classes: db 0
dev_msg: db ' devices=','$'
classes_msg: db ' classes=','$'
msg: db 'USBRUN: status=','$'
%else
msg: db 'USBPREP: status=','$'
%endif
crlf: db 13,10,'$'
align 16, db 0
arena: times 16384 db 0
program_end:
