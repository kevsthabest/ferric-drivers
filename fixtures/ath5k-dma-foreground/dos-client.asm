; QEMU-only foreground client. All DOS file operations are here, not in FGREH.
bits 16
cpu 386
org 0x100
%ifndef REFUSED_OPS
%define REFUSED_OPS 1
%endif
    push cs
    pop ds
    cld
    cmp byte [0x80],0
    jne .bad
    mov ax,0x1684
    mov bx,0xfd0c
    xor di,di
    mov es,di
    int 0x2f
    mov [entry],di
    mov [entry+2],es
    mov ax,es
    or ax,di
    jz .bad
    mov ah,0x5b
    xor cx,cx
    mov dx,output_path
    int 0x21
    jc .exists
    mov [handle],ax
.next:
    push cs
    pop es
    mov di,record
%ifdef WRAP_BUFFER
    mov di,0xffc0
%endif
    mov ax,1
    call far [entry]
    jc .bad
    cmp ax,4
    jne .not_pending
    inc byte [poll_yields]
    cmp byte [poll_yields],2
    jbe .next
    jmp .bad
.not_pending:
    test ax,ax
    jnz .refused
%ifdef WRONG_BINDING
    ; Simulate a damaged record crossing into the foreground.
    xor byte [record+WRONG_BINDING],1
%endif
    cmp dword [record],'FDC1'
    jne .bad
    mov al,[seq]
    cmp [record+4],al
    jne .bad
    cmp [record+5],al
    jne .bad
    cmp word [record+6],0
    jne .bad
    mov eax,[record+8]
    cmp eax,[last_tick]
    jb .bad
    cmp eax,180
    jae .bad
    mov [last_tick],eax
    ; Check boot ID, run ID and map digest before persisting or echoing.
    ; These are pinned in the DOS client, not copied from the resident.
    push ds
    pop es
    cld
    mov si,expected_binding
    mov di,record+12
    mov cx,32
    repe cmpsw
    jne .bad_binding
    mov bx,[handle]
    mov ah,0x40
    mov cx,76
    mov dx,record
    int 0x21
    jc .bad
    cmp ax,76
    jne .bad
    mov bx,[handle]
    mov ah,0x68
    int 0x21
    jc .bad
    cmp byte [seq],10
    jne .ack
    mov bx,[handle]
    mov ah,0x3e
    int 0x21
    jc .bad
    mov word [handle],0xffff
.ack:
%ifdef SKIP_ECHO
    ; Deliberately ask for another record without the outstanding echo.
    jmp .next
%else
%ifdef WRONG_ECHO
    cmp byte [seq],WRONG_ECHO
    jne .send_echo
    xor byte [ack],1
.send_echo:
%endif
    push cs
    pop es
    mov di,ack
    mov ax,2
    call far [entry]
    jc .bad
    cmp ax,2
    je .refused
    cmp byte [seq],10
    je .last
    test ax,ax
    jnz .bad
    inc byte [seq]
    jmp .next
.last:
    cmp ax,1
    jne .bad
    cmp byte [poll_yields],2
    jne .bad
    mov ax,4
    call far [entry]
    jc .bad
    cmp ax,9
    jne .bad
    xor al,al
    jmp .exit
%endif
.bad_binding:
    mov ax,3
    call far [entry]
    jc .bad
.refused:
    cmp ax,2
    jne .bad
    ; Verify refusal cannot be recovered by offering again with a valid buffer.
    push cs
    pop es
    mov di,record
    mov ax,1
    call far [entry]
    jc .bad
    cmp ax,2
    jne .bad
    ; Verify refusal did not advance the fake engine (not inferred from disk).
    mov ax,4
    call far [entry]
    jc .bad
    cmp ax,REFUSED_OPS
    jne .bad
    mov al,20
    jmp .exit
.exists:
    mov al,21
    jmp .exit
.bad:
    mov al,24
.exit:
    push ax
    mov bx,[handle]
    cmp bx,0xffff
    je .terminate
    mov ah,0x3e
    int 0x21
.terminate:
    pop ax
    mov ah,0x4c
    int 0x21

entry dd 0
handle dw 0xffff
seq db 1
poll_yields db 0
last_tick dd 0
expected_binding:
times 16 db 1
times 16 db 2
times 32 db 4
output_path db 'FGLOG.BIN',0
ack db 'FDA1'
record times 76 db 0
padding times 4 db 0
