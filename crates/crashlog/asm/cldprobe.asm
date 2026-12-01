; =============================================================================
; CLDPROBE.COM - INT 13h extensions (EDD) probe (real-mode DOS)
; =============================================================================
; The first CRASHLOG silicon leg runs this before the recorder's disk
; path is trusted on the DynaBook: it settles whether the machine's
; BIOS implements the INT 13h extensions at all, and reports the
; AH=48h drive parameters plus the legacy AH=08h geometry the CHS
; fallback would use.
;
; Output (also the smoke-test contract):
;   EDD_PRESENT=0/1, EDD_VERSION=xx, EDD_SECTORS=<dec>,
;   CHS_CYL=<dec> CHS_HEAD=<dec> CHS_SPT=<dec>
; =============================================================================

cpu 386
bits 16
org 0x0100

start:
    cld
    push cs
    pop ds
    push cs
    pop es

    ; --- AH=41h installation check ---------------------------------------
    mov ah, 0x41
    mov bx, 0x55AA
    mov dl, 0x80
    int 0x13
    jc .noedd
    cmp bx, 0xAA55
    jne .noedd
    mov [edd_ver], ah               ; AH = interface version (BCD-ish)
    mov byte [edd], 1
    ; AH=48h: extended drive parameters.
    mov word [params], 0x1E         ; buffer size (v1.x minimum)
    mov si, params
    mov ah, 0x48
    mov dl, 0x80
    int 0x13
    jc .noedd_params
    mov eax, [params + 16]          ; total sectors (low dword)
    mov [edd_sectors], eax
    jmp .chs
.noedd_params:
    mov dword [edd_sectors], 0
    jmp .chs
.noedd:
    mov byte [edd], 0

.chs:
    ; --- AH=08h legacy geometry ------------------------------------------
    mov ah, 0x08
    mov dl, 0x80
    int 0x13
    jc .report
    movzx eax, dh
    inc eax
    mov [chs_heads], eax
    mov al, cl
    and al, 0x3F
    movzx eax, al
    mov [chs_spt], eax
    mov al, cl
    and al, 0xC0
    shl ax, 2
    mov al, ch
    movzx eax, ax
    inc eax
    mov [chs_cyls], eax

.report:
    mov dx, msg_edd
    call print
    mov al, [edd]
    add al, '0'
    call putc
    call crlf
    mov dx, msg_ver
    call print
    mov al, [edd_ver]
    call print_hex8
    call crlf
    mov dx, msg_sectors
    call print
    mov eax, [edd_sectors]
    call print_dec32
    call crlf
    mov dx, msg_chs
    call print
    mov eax, [chs_cyls]
    call print_dec32
    mov al, ' '
    call putc
    mov eax, [chs_heads]
    call print_dec32
    mov al, ' '
    call putc
    mov eax, [chs_spt]
    call print_dec32
    call crlf
    mov ax, 0x4C00
    int 0x21

print:
    mov ah, 0x09
    int 0x21
    ret
putc:
    mov dl, al
    mov ah, 0x02
    int 0x21
    ret
crlf:
    mov dx, msg_crlf
    jmp print
print_hex8:
    ; The byte rides in BL for the same reason as FLTGEN's
    ; print_hex16: INT 21h AH=02h clobbers AX (AL = char, AH = 02h),
    ; so a second nibble read from AX would print garbage.
    push bx
    push dx
    mov bl, al
    mov dl, bl
    shr dl, 4
    call .nib
    mov dl, bl
    call .nib
    pop dx
    pop bx
    ret
.nib:
    and dl, 0x0F
    add dl, '0'
    cmp dl, '9'
    jbe .ok
    add dl, 7
.ok:
    mov ah, 0x02
    int 0x21
    ret
print_dec32:
    pushad
    mov ebx, 10
    xor ecx, ecx
    test eax, eax
    jnz .conv
    push word '0'
    inc ecx
    jmp .out
.conv:
    xor edx, edx
    div ebx
    add dl, '0'
    push dx
    inc ecx
    test eax, eax
    jnz .conv
.out:
    pop dx
    mov ah, 0x02
    int 0x21
    loop .out
    popad
    ret

edd:        db 0
edd_ver:    db 0
edd_sectors: dd 0
chs_cyls:   dd 0
chs_heads:  dd 0
chs_spt:    dd 0
params:     times 30 db 0

msg_edd:    db "EDD_PRESENT=$"
msg_ver:    db "EDD_VERSION=$"
msg_sectors: db "EDD_SECTORS=$"
msg_chs:    db "CHS_CYL HEAD SPT=$"
msg_crlf:   db 13, 10, "$"
