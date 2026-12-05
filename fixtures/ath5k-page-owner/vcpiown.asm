; DOS .COM reservation stage. Disposable boot and private scratch only.
; Takes a fresh coordinator nonce (32 lowercase hex digits). Creates VCPI.RSV
; exclusively before attempting VCPI allocation; never rewrites or deletes it.
; Any empty/partial receipt is a terminal failure for this boot. The controller
; must authenticate the executable and record independently of the fixture.
bits 16
cpu 386
org 0x100

    push cs
    pop ds
    mov si, 0x81
    mov cl, [0x80]
    xor ch, ch
.skip:
    test cx, cx
    jz bad_args
    lodsb
    dec cx
    cmp al, ' '
    je .skip
    dec si
    inc cx
    cmp cx, 32
    jne bad_args
    mov di, nonce
    xor bl, bl
.parse:
    lodsb
    cmp al, '0'
    jb bad_args
    cmp al, '9'
    jbe .store
    cmp al, 'a'
    jb bad_args
    cmp al, 'f'
    ja bad_args
.store:
    mov [di], al
    inc di
    cmp al, '0'
    je .next
    inc bl
.next:
    loop .parse
    test bl, bl
    jz bad_args

    ; Prevent duplicate allocation in the scripted boot. The controller must
    ; retain the marker/receipt (including on failure) and not change cwd.
    mov dx, receipt
    xor cx, cx
    mov ah, 0x5b                    ; Create New: refuses existing file
    int 0x21
    jc create_failure
    mov [handle], ax

    mov ax, 0xde00                  ; Jemm's public VCPI presence check
    int 0x67
    push cs
    pop ds
    test ah, ah
    jnz no_vcpi
    mov ax, 0xde04                  ; allocate frame, EDX address, AH status
    int 0x67
    push cs
    pop ds
    test ah, ah
    jnz alloc_failure
    test edx, edx
    jz alloc_failure
    test edx, 4095
    jnz alloc_failure
    ; EDX a nonzero aligned u32, so its last byte is representable.
    mov eax, edx
    mov ebx, 10
    mov di, digits + 9
.convert:
    xor edx, edx
    div ebx
    add dl, '0'
    mov [di], dl
    dec di
    test eax, eax
    jnz .convert

    mov bx, [handle]
    mov dx, record
    mov cx, record_end - record
    mov ah, 0x40
    int 0x21
    jc io_failure
    cmp ax, record_end - record
    jne io_failure
    mov bx, [handle]
    mov ah, 0x68                    ; flush receipt before successful exit
    int 0x21
    jc io_failure
    mov bx, [handle]
    mov ah, 0x3e
    int 0x21
    jc io_failure
    xor al, al
    jmp short done
bad_args:
    mov al, 2
    jmp short done
create_failure:
    mov al, 3
    jmp short done
no_vcpi:
    mov al, 4
    jmp short close_failure
alloc_failure:
    mov al, 5
    jmp short close_failure
io_failure:
    mov al, 6
close_failure:
    push ax
    mov bx, [handle]
    mov ah, 0x3e
    int 0x21
    pop ax
done:
    mov ah, 0x4c
    int 0x21

handle dw 0
receipt db 'VCPI.RSV', 0
record db '{"boot_id":"'
nonce times 32 db '0'
    db '","base":'
digits times 10 db ' '
    db ',"size":4096}', 13, 10
record_end:
