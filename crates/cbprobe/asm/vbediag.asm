; VBEDIAG.COM - inspect VBE.JLM without acquiring a mode.
cpu 386
bits 16
org 100h

start:
    push cs
    pop ds
    xor di, di
    mov es, di
    mov ax, 1684h
    mov bx, 0FD04h
    int 2Fh
    mov [entry], di
    mov ax, es
    mov [entry+2], ax
    or ax, di
    jz missing
    mov ax, 0
    call far [entry]
    cmp ax, 1
    jne failed
    cmp bx, 0FD04h
    jne failed
    push cs
    pop es
    mov di, caps
    mov ax, 1
    call far [entry]
    test ax, ax
    jnz failed
    cmp dword [guard_before], 0A55A1234h
    jne damaged
    cmp dword [guard_after], 0C33C5678h
    jne damaged
    ; ABI compat rule: same major, provider minor >= requested minor.
    ; This diagnostic only reads v1.0 caps fields, so any 1.x provider
    ; satisfies it; an exact 1.0 compare would false-alarm on v1.1.
    mov eax, [caps]
    shr eax, 16
    cmp ax, 1
    jne badabi
    mov si, msg_abi
    call puts
    mov eax, [caps]
    call hex32
    mov si, msg_flags
    call puts
    mov eax, [caps+4]
    call hex32
    mov si, msg_backend
    call puts
    movzx eax, byte [caps+13]
    call hex32
    mov si, msg_pci
    call puts
    movzx eax, word [caps+8]
    call hex32
    mov si, colon
    call puts
    movzx eax, word [caps+10]
    call hex32
    mov si, msg_mmio
    call puts
    mov eax, [caps+16]
    call hex32
    mov si, msg_lfb
    call puts
    mov eax, [caps+20]
    call hex32
    mov si, msg_size
    call puts
    mov eax, [caps+24]
    call hex32
    mov si, msg_pitch
    call puts
    mov eax, [caps+32]
    call hex32
    mov si, msg_ok
    call puts
    mov ax, 4C00h
    int 21h
missing:
    mov si, msg_missing
    jmp error
failed:
    mov si, msg_failed
    jmp error
damaged:
    mov si, msg_damaged
    jmp error
badabi:
    mov si, msg_badabi
error:
    call puts
    mov ax, 4C01h
    int 21h

puts:
    lodsb
    test al, al
    jz .done
    call emit
    jmp puts
.done:
    ret
emit:
    pusha
    mov dl, al
    mov ah, 02h
    int 21h
    popa
    ret
hex32:
    mov cx, 8
.next:
    rol eax, 4
    push eax
    and al, 0Fh
    add al, '0'
    cmp al, '9'
    jbe .digit
    add al, 7
.digit:
    call emit
    pop eax
    loop .next
    ret

entry dd 0
guard_before dd 0A55A1234h
caps times 40 db 0
guard_after dd 0C33C5678h
msg_abi db 'VBEDIAG: abi=',0
msg_flags db ' flags=',0
msg_backend db ' backend=',0
msg_pci db ' pci=',0
colon db ':',0
msg_mmio db 13,10,'mmio=',0
msg_lfb db ' lfb=',0
msg_size db ' bytes=',0
msg_pitch db ' pitch=',0
msg_ok db 13,10,'VBEDIAG: capability buffer guards OK',13,10,0
msg_missing db 'VBEDIAG: provider unavailable',13,10,0
msg_failed db 'VBEDIAG: provider call failed',13,10,0
msg_damaged db 'VBEDIAG: capability buffer guard corrupted',13,10,0
msg_badabi db 'VBEDIAG: unsupported ABI version (expected major 0001)',13,10,0
