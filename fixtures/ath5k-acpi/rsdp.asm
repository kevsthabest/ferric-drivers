; ACPI root-pointer discovery only. No port, PCI, firmware or root-table writes.
; The only file created is RSDP.BIN in the caller's isolated DOS directory.
bits 16
cpu 386
org 0x100

    push cs
    pop ds
    cmp byte [0x80],0
    jne bad_capture
    mov ax,0x40
    mov es,ax
    mov bx,[es:0x0e]     ; EBDA segment from the BIOS data area
    test bx,bx
    jz .bios
    cmp bx,0x8000
    jb bad_capture
    cmp bx,0x9fc0
    ja bad_capture
    mov ax,[es:0x13]     ; BDA base-memory KiB: verify EBDA boundary
    cmp ax,512
    jb bad_capture
    cmp ax,639
    ja bad_capture
    shl ax,6
    cmp ax,bx
    jne bad_capture
    mov dx,bx
    add dx,62           ; last aligned start that can hold 20 bytes in 1 KiB
    call scan
    ; Also scan the BIOS window after an EBDA hit: ambiguity must refuse.
.bios:
    mov bx,0xe000
    mov dx,0xfffe       ; last start that can hold 20 bytes below 1 MiB
    call scan
    cmp word [length],0
    je not_found
%ifdef SIMULATE_SECOND_WINDOW
    ; QEMU refusal fixture: rescan only the confirmed candidate paragraph
    ; with the first hit still latched, modeling a second-window candidate.
    mov eax,[capture+4]
    shr eax,4
    mov bx,ax
    mov dx,bx
    call scan
    jmp emit
%endif
    jmp emit

; BX..DX inclusive are permissible start paragraphs in a vetted range.
; A second signature or malformed candidate in that range is ambiguous.
scan:
    mov es,bx
    cmp dword [es:0],'RSD '
    jne .next
    cmp dword [es:4],'PTR '
    jne .next
    cmp word [length],0
    jne bad_capture
    mov cx,20
    call checksum
    jnz bad_capture
    mov cx,20
    cmp byte [es:15],0
    je .legacy
    cmp byte [es:15],2
    jb bad_capture
    cmp bx,dx
    je bad_capture      ; extended record needs the extra paragraph
    cmp dword [es:20],36
    jne bad_capture
    mov cx,36
    call checksum
    jnz bad_capture
    mov cx,36
    mov eax,[es:24]
    or eax,[es:28]
    jnz .record
.legacy:
    cmp dword [es:16],0
    je bad_capture
.record:
    movzx eax,bx
    shl eax,4
    mov [capture+4],eax
    mov si,0
    mov di,capture+8
    mov [length],cx
    add word [length],8
.copy:
    mov al,[es:si]
    mov [di],al
    inc si
    inc di
    loop .copy
.next:
    cmp bx,dx
    je .done
    inc bx
    jmp scan
.done:
    ret

checksum:
    xor si,si
    xor al,al
.loop:
    add al,[es:si]
    inc si
    loop .loop
    test al,al
    ret

emit:
    mov ah,0x5b
    xor cx,cx
    mov dx,filename
    int 0x21
    jc .create_failed
    mov bx,ax
    mov ah,0x40
    mov cx,[length]
    mov dx,capture
    int 0x21
    jc .close_failed
    cmp ax,[length]
    jne .close_failed
    mov ah,0x68
    int 0x21
    jc .close_failed
    mov ah,0x3e
    int 0x21
    jc io_error
    mov ax,0x4c00
    int 0x21
.create_failed:
    cmp ax,0x50
    jne io_error
    mov ax,0x4c15
    int 0x21
.close_failed:
    mov ah,0x3e
    int 0x21
io_error:
    mov ax,0x4c18
    int 0x21
bad_capture:
    mov ax,0x4c17
    int 0x21
not_found:
    mov ax,0x4c16
    int 0x21

filename db 'RSDP.BIN',0
length dw 0
capture db 'RSD1'
        dd 0
        times 36 db 0
