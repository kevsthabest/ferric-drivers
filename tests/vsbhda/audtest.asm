cpu 386
bits 16
org 100h
push cs
pop ds
xor di,di
mov es,di
mov ax,1684h
mov bx,0fd0bh
int 2fh
mov [entry],di
mov [entry+2],es
mov ax,es
or ax,di
jz fail
xor ax,ax
call far [entry]
jc fail
cmp ax,1
jne fail
cmp bx,0fd0bh
jne fail
mov ax,22h
xor di,di
mov es,di
call far [entry]
jnc fail
cmp ax,8
jne fail
mov ax,22h
push cs
pop es
mov di,0xfff0
call far [entry]
jnc fail
cmp ax,8
jne fail
mov ax,22h
push cs
pop es
mov di,info
call far [entry]
jc fail
cmp ax,1
jne fail
cmp byte [info],0
jne fail
cmp byte [info+36],0
jne fail
cmp byte [info+5],0xff
jne fail
cmp byte [info+39],0
jne fail
cmp byte [info+40],0xa5
jne fail
mov ax,2bh
call far [entry]
jc fail
cmp ax,1
jne fail
mov dx,ok
xor al,al
jmp report
fail:
mov dx,bad
mov al,1
report:
push ax
mov ah,9
int 21h
pop ax
mov ah,4ch
int 21h
entry dd 0
info times 41 db 0xa5
ok db "AUDTEST: ping, no hardware and status buffer checks passed",13,10,'$'
bad db "AUDTEST: FAIL",13,10,'$'
