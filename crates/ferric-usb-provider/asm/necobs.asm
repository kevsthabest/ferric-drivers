; Fixed client only: no INT 33h install, residency, or direct hardware I/O.
cpu 386
bits 16
org 0x100
%ifdef USB_NEC_RELEASE
%define OBS_REPLY 0x4e52
%define OBS_NAME "NECREL"
%define OBS_VERB 0x2f
%elifdef USB_NEC_FLAGS
%define OBS_REPLY 0x4e46
%define OBS_NAME "NECFLAG"
%else
%define OBS_REPLY 0x4e4f
%define OBS_NAME "NECOBS"
%endif
%ifndef USB_NEC_RELEASE
%define OBS_VERB 0x2e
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
 jz missing
 mov [entry],di
 mov [entry+2],es
 xor ax,ax
 call far [entry]
 push cs
 pop ds
 jc unknown
 cmp ax,1
 jne unknown
 cmp bx,0xfd0c
 jne unknown
 cmp dx,OBS_REPLY
 jne unknown
 mov ax,OBS_VERB
 call far [entry]
 push cs
 pop ds
 jc unknown
 cmp dx,OBS_REPLY
 jne unknown
 mov [status],al
 shr eax,16
 mov [command],ax
 jmp report
missing:
 mov byte [status],9
 jmp report
unknown:
 mov byte [status],8
report:
 mov dx,label_status
 call puts
 movzx ax,byte [status]
 call hex16
 mov dx,label_cmd
 call puts
 mov ax,[command]
 call hex16
 mov dx,eol
 call puts
 mov al,[status]
 mov ah,0x4c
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
status: db 0
command: dw 0xffff
label_status: db OBS_NAME, ': status=','$'
label_cmd: db ' cmd=','$'
eol: db 13,10,'$'
