; Read-only reconnect state, with no fallback to an older resident API.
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
 mov ax,0x28
 call far [entry]
 jc .unsupported
 cmp bx,0x5753
 jne .unsupported
 test ax,0xfef8
 jnz .unsupported
 cmp al,4
 ja .unsupported
 mov [flags],ah
 xor ah,ah
 mov bx,ax
 shl bx,1
 mov dx,[states+bx]
 call puts
 test byte [flags],1
 jz .end_line
 mov dx,closed
 call puts
.end_line:
 mov dx,crlf
 call puts
 mov ax,0x4c00
 int 0x21
.unsupported:
 mov dx,unknown
 call puts
 mov ax,0x4c05
 int 0x21
.missing:
 mov dx,absent
 call puts
 mov ax,0x4c09
 int 0x21
puts:
 mov ah,9
 int 0x21
 ret
states: dw unprobed,ready,online,parked,fault
entry: dd 0
flags: db 0
unprobed: db 'ATHSTATE: not probed$'
ready: db 'ATHSTATE: probed, no link$'
online: db 'ATHSTATE: connected$'
parked: db 'ATHSTATE: disconnected, buffers retained$'
fault: db 'ATHSTATE: uncertain, do not unload$'
closed: db '; DMA blocked$'
crlf: db 13,10,'$'
unknown: db 'ATHSTATE: incompatible resident',13,10,'$'
absent: db 'ATHSTATE: driver not loaded',13,10,'$'
