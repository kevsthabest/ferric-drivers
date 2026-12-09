; Query this driver's own JLM arena. No addresses, PCI, DMA or writes.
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
 mov ax,0x29
 call far [entry]
 jc .unsupported
 cmp bx,0x5741
 jne .unsupported
 cmp ax,5
 ja .unsupported
 jmp .report
.unsupported:
 mov ax,6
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
msg: db 'ATHMEM: arena check=$'
crlf: db 13,10,'$'
