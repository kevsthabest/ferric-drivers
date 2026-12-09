; Explicit slot-zero start of the resident probe only. Unlike ATHDIAG,
; this command leaves a successful probe active for ATHCONN. No DMA.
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
 xor ax,ax
 call far [entry]
 jc .unknown
 cmp ax,1
 jne .unknown
 cmp bx,0xfd0a
 jne .unknown
 xor bx,bx
 mov ax,0x0a
 call far [entry]
 jc .unknown
 test ax,ax
 jnz .report
 push cs
 pop es
 mov di,probe
 mov ax,0x0e
 call far [entry]
 jc .query_failed
 test ax,ax
 jnz .query_failed
 cmp byte [probe+1],4
 jne .query_failed
 xor ax,ax
 jmp .report
.query_failed:
 mov ax,7  ; state may be retained; do not retry or try to clean up here
 jmp .report
.unknown:
 mov ax,5
 jmp .report
.missing:
 mov ax,9
.report:
 cmp ax,9
 jbe .valid
 mov ax,7
.valid:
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
probe: times 44 db 0
msg: db 'ATHPROBE: status=$'
crlf: db 13,10,'$'
