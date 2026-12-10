; SPDX-License-Identifier: GPL-2.0-only
; NTFSCHK <USB path> prints length and IEEE CRC32; never opens a DOS write handle.
cpu 386
bits 16
org 0x100

start:
    push cs
    pop ds
    push ds
    pop es
    cld
    movzx cx, byte [0x80]
    cmp cx,127
    ja .usage
    mov si,0x81
    mov di,path
.trim_left:
    test cx,cx
    jz .usage
    lodsb
    dec cx
    cmp al,' '
    je .trim_left
    cmp al,9
    je .trim_left
    dec si
    inc cx
.copy:
    jcxz .trim_right
    lodsb
    cmp al,13
    je .trim_right
    stosb
    dec cx
    jmp .copy
.trim_right:
    cmp di,path
    je .usage
    cmp byte [di-1],' '
    je .trim_one
    cmp byte [di-1],9
    jne .path_ok
.trim_one:
    dec di
    jmp .trim_right
.path_ok:
    mov byte [di],0
    xor di,di
    mov es,di
    mov ax,0x1684
    mov bx,0xFD03
    int 0x2F
    push cs
    pop ds
    mov ax,es
    or ax,di
    jz .missing
    mov [entry],di
    mov [entry+2],es
    push cs
    pop es
    mov di,path
    mov ax,0x0033
    call far [entry]
    push cs
    pop ds
    test ax,ax
    jz .not_found
.next:
    push cs
    pop es
    mov di,buffer
    mov ax,0x0034
    call far [entry]
    push cs
    pop ds
    cmp ax,512
    ja .bad_read
    test ax,ax
    jz .done
    movzx ecx,ax
    add [length],ecx
    jc .bad_read
    mov edx,[crc]
    mov si,buffer
    cld
.byte:
    lodsb
    xor dl,al
    mov bl,8
.bit:
    shr edx,1
    jnc .no_poly
    xor edx,0xEDB88320
.no_poly:
    dec bl
    jnz .bit
    loop .byte
    mov [crc],edx
    jmp .next
.done:
    mov dx,bytes_msg
    call print
    mov eax,[length]
    call decimal
    mov dx,crc_msg
    call print
    mov ebx,[crc]
    not ebx
    mov cx,8
.nibble:
    rol ebx,4
    mov dl,bl
    and dl,0x0f
    add dl,'0'
    cmp dl,'9'
    jbe .digit
    add dl,7
.digit:
    mov ah,2
    int 0x21
    loop .nibble
    mov dx,newline
    call print
    xor al,al
    jmp .exit
.usage:
    mov dx,usage_msg
    mov al,1
    jmp .fail
.missing:
    mov dx,missing_msg
    mov al,2
    jmp .fail
.not_found:
    mov dx,file_msg
    mov al,3
    jmp .fail
.bad_read:
    mov dx,read_msg
    mov al,4
.fail:
    push ax
    call print
    pop ax
.exit:
    mov ah,0x4c
    int 0x21
print:
    mov ah,9
    int 0x21
    ret
decimal:
    xor cx,cx
    mov ebx,10
.div:
    xor edx,edx
    div ebx
    push dx
    inc cx
    test eax,eax
    jnz .div
.out:
    pop dx
    add dl,'0'
    mov ah,2
    int 0x21
    loop .out
    ret

entry: dd 0
length: dd 0
crc: dd 0xffffffff
bytes_msg: db 'NTFSCHK: bytes=','$'
crc_msg: db ' CRC32=','$'
newline: db 13,10,'$'
usage_msg: db 'Usage: NTFSCHK [@partition:]<USB path>',13,10,'$'
missing_msg: db 'NTFSCHK: NTFSUSB.JLM is not loaded',13,10,'$'
file_msg: db 'NTFSCHK: no readable NTFS match for path',13,10,'$'
read_msg: db 'NTFSCHK: read error',13,10,'$'
path: times 256 db 0
buffer: times 512 db 0
