; QEMU-only host handshake. Not a target client. UART is for VM observations.
bits 16
cpu 386
org 0x100
    push cs
    pop ds
    ; Read the separately produced owner receipt. Relay to the VM host before
    ; asking the rehearsal to do any mapping. Never decode a base in guest.
    mov ax,0x3d00
    mov dx,owner
    int 0x21
    jc fail
    mov bx,ax
    mov ah,0x3f
    mov cx,128
    mov dx,owner_buf
    int 0x21
    jc fail
    cmp ax,128
    jae fail
    or ax,ax
    jz fail
    mov [len],ax
    mov ah,0x3e
    int 0x21
    jc fail
    mov dx,0x3fb
    mov al,0x80
    out dx,al
    mov dx,0x3f8
    mov al,1
    out dx,al
    inc dx
    xor al,al
    out dx,al
    mov dx,0x3fb
    mov al,3
    out dx,al
    mov dx,0x3fa
    mov al,7
    out dx,al
    cld
    mov si,owner_buf
    mov cx,[len]
.send:
    lodsb
    mov bl,al
    mov dx,0x3fd
.tx_ready:
    in al,dx
    test al,0x20
    jz .tx_ready
    mov dx,0x3f8
    mov al,bl
    out dx,al
    loop .send

    ; Host responds with the verified owner frame in little-endian order.
%ifdef TARGET_PACKAGE
    mov di,request
    mov cx,24
%else
    mov di,pin
    mov cx,4
%endif
.rx:
    mov dx,0x3fd
.rx_ready:
    in al,dx
    test al,1
    jz .rx_ready
    mov dx,0x3f8
    in al,dx
    mov [di],al
    inc di
    loop .rx

%ifdef TARGET_PACKAGE
    ; Test transport only: drop the host-created request in the VM DOS
    ; scratch directory; run the unchanged physical client separately.
    mov dx,req_name
    xor cx,cx
    mov ah,0x5b
    int 0x21
    jc fail
    mov bx,ax
    mov cx,24
    mov dx,request
    mov ah,0x40
    int 0x21
    jc fail
    cmp ax,24
    jne fail
    mov ah,0x3e
    int 0x21
    jc fail
    mov ax,0x4c00
    int 0x21
%endif

    mov ax,0x1684
    mov bx,0xfd0b
    xor di,di
    mov es,di
    int 0x2f
    mov [entry],di
    mov [entry+2],es
    mov ax,es
    or ax,di
    jz no_entry
    call invoke
    jc no_entry
    test eax,eax
    jz good
    cmp eax,6
    jne stage_failed
    mov dx,binding_error
    mov cx,4
    mov [out_len],cx
    mov byte [result],6
    jmp short save
good:
    call invoke
    jc fail
    cmp eax,3
    jne replay_failure

    ; DOS creates the observation file once; flush the disposable floppy.
    mov dx,observations
save:
    mov ah,0x5b
    xor cx,cx
    int 0x21
    jc fail
    mov bx,ax
    mov [handle],bx
    mov dx,observation_bytes
    mov cx,[out_len]
    mov ah,0x40
    int 0x21
    jc fail
    cmp ax,[out_len]
    jne fail
    mov bx,[handle]
    mov ah,0x68
    int 0x21
    jc fail
    mov bx,[handle]
    mov ah,0x3e
    int 0x21
    jc fail
    mov ah,0x4c
    mov al,[result]
    int 0x21
invoke:
    push cs
    pop es
    mov di,observation_bytes
    mov ebx,[pin]
    mov eax,1
    call far [entry]
    ret
no_entry:
    mov al,9
    jmp short stage_failed
replay_failure:
    mov al,10
    jmp short stage_failed
fail:
    mov al,1
stage_failed:
    push ax
    mov dl,al
    add dl,'0'
    mov ah,2
    int 0x21
    pop ax
    mov ah,0x4c
    int 0x21
result db 0
out_len dw 24
handle dw 0
binding_error db 'BINDERR.BIN',0
entry dd 0
pin dd 0
len dw 0
owner db 'VCPI.RSV',0
observations db 'MEMOBS.BIN',0
observation_bytes times 24 db 0
owner_buf times 128 db 0

request times 24 db 0
req_name db "MEMREQ.BIN",0
