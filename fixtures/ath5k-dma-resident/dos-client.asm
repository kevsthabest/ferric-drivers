; MEMRUN.COM: file-fed client for the coordinated disposable wired test boot.
; No NIC, port access, arbitrary commands, uninstall, or DMA start.
bits 16
cpu 386
org 0x100
    push cs
    pop ds
    cld
    cmp byte [0x80],0
    jne .request_error
    mov ax,0x3d00
    mov dx,req_name
    int 0x21
    jc .request_error
    mov bx,ax
    mov ah,0x3f
    mov cx,25
    mov dx,request
    int 0x21
    jc .request_error
    cmp ax,24
    jne .request_error
    mov ah,0x3e
    int 0x21
    jc .request_error
    cmp dword [request],'MRQ1'
    jne .request_error
    mov eax,[request+4]
    cmp eax,4096
    jb .request_error
    test eax,4095
    jnz .request_error
    mov eax,[request+8]
    or eax,[request+12]
    or eax,[request+16]
    or eax,[request+20]
    jz .request_error
    mov ax,0x1684
    mov bx,0xfd0b
    xor di,di
    mov es,di
    int 0x2f
    mov [entry],di
    mov [entry+2],es
    mov ax,es
    or ax,di
    jz .missing

    ; An existing/partial result is terminal. Don't dispatch again.
    mov dx,out_name
    xor cx,cx
    mov ah,0x5b
    int 0x21
    jc .already
    mov [handle],ax
    push cs
    pop es
    mov di,report+20
    mov ebx,[request+4]
    mov eax,1
    call far [entry]
    jc .io_error
    test eax,eax
    jnz .resident_error

    cld
    push cs
    pop es
    mov si,request+8
    mov di,report+4
    mov cx,16
    rep movsb
    mov bx,[handle]
    mov cx,44
    mov dx,report
    mov ah,0x40
    int 0x21
    jc .io_error
    cmp ax,44
    jne .io_error
    mov bx,[handle]
    mov ah,0x68
    int 0x21
    jc .io_error
    mov bx,[handle]
    mov ah,0x3e
    int 0x21
    jc .io_error
    xor al,al
    jmp short .exit
.request_error:
    mov al,20
    jmp short .exit
.missing:
    mov al,21
    jmp short .exit
.already:
    mov al,22
    jmp short .exit
.io_error:
    mov al,23
    jmp short .exit
.resident_error:
    ; Preserve the resident's exact evidence/checkpoint status.
.exit:
    mov ah,0x4c
    int 0x21
entry dd 0
handle dw 0
req_name db 'MEMREQ.BIN',0
out_name db 'MEMOBS.BIN',0
request times 25 db 0
report db 'MRE1'
       times 40 db 0
