; =============================================================================
; CLTCHK.COM - report the CLTEST chain fixture's stamp (real-mode DOS)
; =============================================================================
; Prints CLTEST_SEEN=<8 hex> COUNT=<2 hex> from the inter-application
; area at 0040:00F0, where CLTEST.JLM stamps every fault 6 it sees.
; =============================================================================

cpu 386
bits 16
org 0x0100

start:
    push 0x0040
    pop ds
    mov eax, [0x00F0]
    mov bl, [0x00F4]
    push cs
    pop ds
    mov [seen], eax
    mov [count], bl
    mov dx, msg_seen
    mov ah, 0x09
    int 0x21
    mov eax, [seen]
    call print_hex32
    mov dx, msg_count
    mov ah, 0x09
    int 0x21
    mov al, [count]
    call print_hex8
    mov dx, msg_crlf
    mov ah, 0x09
    int 0x21
    mov ax, 0x4C00
    int 0x21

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

print_hex32:
    push eax
    shr eax, 16
    call print_hex16
    pop eax
    call print_hex16
    ret
print_hex16:
    push ax
    xchg al, ah
    call print_hex8
    pop ax
    call print_hex8
    ret

seen:       dd 0
count:      db 0
msg_seen:   db "CLTEST_SEEN=$"
msg_count:  db " COUNT=$"
msg_crlf:   db 13, 10, "$"
