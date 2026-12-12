; Read-only cumulative packet counters for the retained v2 bench.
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
 push cs
 pop es
 mov di,stats
 mov ax,0x2d
 call far [entry]
 push cs
 pop ds
 jc .bad
 cmp bx,0x5759
 jne .bad
 test ax,ax
 jz .print
 cmp ax,5
 jne .bad
 mov al,5
 jmp .report
.missing:
 mov al,9
 jmp .report
.bad:
 mov al,1
 jmp .report
.print:
 mov dx,title
 call puts
 mov si,labels
 mov di,stats
 mov cx,18
.next:
 mov dx,[si]
 call puts
 mov eax,[di]
 call hex32
 add si,2
 add di,4
 loop .next
 mov dx,crlf
 call puts
 xor al,al
.report:
 mov [status],al
 mov dx,msg
 call puts
 mov dl,[status]
 add dl,'0'
 call emit
 mov dx,crlf
 call puts
 mov al,[status]
 mov ah,0x4c
 int 0x21
puts:
 pusha
 mov ah,9
 int 0x21
 popa
 ret
emit:
 pusha
 mov ah,2
 int 0x21
 popa
 ret
hex32:
 pushad
 mov ebx,eax
 mov cx,8
.digit:
 rol ebx,4
 mov dl,bl
 and dl,0x0f
 add dl,'0'
 cmp dl,'9'
 jbe .out
 add dl,7
.out:
 call emit
 loop .digit
 popad
 ret
entry: dd 0
status: db 0
stats: times 18 dd 0
msg: db 'ATHNET: status=$'
title: db 'ATHNET counters (hex, cumulative)',13,10,'$'
crlf: db 13,10,'$'
labels: dw ltx,lto,ltr,ltf,ltp,ltn,ltb,ltw,lp,lrx,lro,lrc,lrp,lrd,lrm,lrk,lup,lrb
ltx: db 'tx=$'
lto: db ' ok=$'
ltr: db ' retry=$'
ltf: db ' fail=$'
ltp: db ' pending=$'
ltn: db 13,10,'tx-not-sent=$'
ltb: db ' bad-status=$'
ltw: db ' last-fail0=$'
lp: db 13,10,'rx-poll=$'
lrx: db ' done=$'
lro: db ' ok=$'
lrc: db ' crc=$'
lrp: db 13,10,'rx-phy=$'
lrd: db ' decrypt=$'
lrm: db ' mic=$'
lrk: db ' key=$'
lup: db 13,10,'rx-delivered=$'
lrb: db ' bad-status=$'
