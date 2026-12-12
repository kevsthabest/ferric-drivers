; Fixed, no-credentials first-connect preparation diagnostic. No options.
cpu 386
bits 16
org 0x100
 push cs
 pop ds
 cld
 xor cx,cx
 mov cl,[0x80]
 mov si,0x81
.tail:
 jcxz .lookup
 lodsb
 cmp al,' '
 je .space
 cmp al,9
 jne .bad_tail
.space:
 loop .tail
.lookup:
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
 mov dx,begin
 call puts
 mov ax,0x2a
 call far [entry]
 jc .unsupported
 cmp bx,0x5750
 jne .unsupported
 cmp ax,8
 ja .unsupported
 cmp ax,1
 je .unsupported
 jmp .report
.bad_tail:
 mov ax,1
 jmp .report
.unsupported:
 mov ax,6
 jmp .report
.missing:
 mov ax,9
.report:
 mov [status],ax
 shl ax,1
 mov bx,ax
 mov dx,[messages+bx]
 call puts
 mov ax,[status]
 mov ah,0x4c
 int 0x21
puts:
 mov ah,9
 int 0x21
 ret
entry: dd 0
status: dw 0
messages: dw ok,badtail,endpoint,arena,master,stop,unavailable,radio,recheck,missing
begin: db 'ATHPREP: entering prepare-only; no association.',13,10,'$'
ok: db 'ATHPREP: status=0; ring prepared, mastering and engines off.',13,10,'$'
badtail: db 'ATHPREP: status=1; no operands accepted.',13,10,'$'
endpoint: db 'ATHPREP: status=2; no eligible stopped endpoint.',13,10,'$'
arena: db 'ATHPREP: status=3; image arena check failed.',13,10,'$'
master: db 'ATHPREP: status=4; could not verify mastering off.',13,10,'$'
stop: db 'ATHPREP: status=5; initial mask or stop failed.',13,10,'$'
unavailable: db 'ATHPREP: status=6; diagnostic resident required.',13,10,'$'
radio: db 'ATHPREP: status=7; radio preparation failed.',13,10,'$'
recheck: db 'ATHPREP: status=8; post-radio isolation check failed.',13,10,'$'
missing: db 'ATHPREP: status=9; resident not found.',13,10,'$'
