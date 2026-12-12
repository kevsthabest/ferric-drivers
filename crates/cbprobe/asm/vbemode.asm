; VBEMODE [hhhh B|L]: BIOS inventory, or exact banked/linear mode round trip.
; No framebuffer access, mode substitution, driver attach or storage writes.
cpu 386
bits 16
org 100h

start:
    push cs
    pop ds
    push cs
    pop es
    cld
    mov sp, stack_top
    movzx cx, byte [80h]
    mov si, 81h
    call spaces
    jcxz .probe
    mov dx, 4
.hex:
    jcxz .usage
    lodsb
    dec cx
    sub al, '0'
    cmp al, 9
    jbe .digit
    sub al, 'A'-'0'
    and al, 0DFh
    cmp al, 5
    ja .usage
    add al, 10
.digit:
    shl word [wanted], 4
    or [wanted], al
    dec dx
    jnz .hex
    cmp word [wanted], 1FFh
    ja .usage
    jcxz .usage
    cmp byte [si], ' '
    je .access
    cmp byte [si], 9
    jne .usage
.access:
    call spaces
    jcxz .usage
    lodsb
    dec cx
    and al, 0DFh
    cmp al, 'B'
    je .valid
    cmp al, 'L'
    jne .usage
.valid:
    mov [access], al
    call spaces
    jcxz .probe
.usage:
    mov si, usage
    mov al, 2
    jmp finish
.probe:
    mov dword [ctrl], 'VBE2'
    mov di, ctrl
    mov ax, 4F00h
    int 10h
    cmp ax, 4Fh
    jne no_bios
    cmp dword [ctrl], 'VESA'
    jne no_bios
    cmp word [ctrl+4], 0200h
    jb no_bios
    mov ax, [ctrl+16]
    mov si, [ctrl+14]
    mov dx, ax
    or dx, si
    jz bad_list
    ; Normalize the ROM far pointer before walking so a near-FFFF offset
    ; doesn't silently wrap. Copy before any mode-info calls.
    mov dx, si
    shr dx, 4
    add ax, dx
    jc bad_list
    and si, 15
    mov di, modes
    mov cx, 513
    push ds
    mov ds, ax
.copy:
    lodsw
    stosw
    cmp ax, 0FFFFh
    je .copied
    loop .copy
    pop ds
    jmp bad_list
.copied:
    pop ds
    mov word [cursor], modes
.next:
    mov bx, [cursor]
    add word [cursor], 2
    mov cx, [bx]
    cmp cx, 0FFFFh
    je .done
    test cx, 0FE00h
    jnz .next
    mov [current], cx
    cmp byte [access], 0
    je .query
    cmp cx, [wanted]
    jne .next
.query:
    push cx
    mov di, info
    mov cx, 128
    xor ax, ax
    rep stosw
    pop cx
    mov ax, 4F01h
    mov di, info
    int 10h
    cmp ax, 4Fh
    jne .next
    mov ax, [info]
    and ax, 11h                 ; supported graphics
    cmp ax, 11h
    jne .next
    cmp word [info+18], 0
    je .next
    cmp word [info+20], 0
    je .next
    cmp byte [info+25], 0
    je .next
    cmp byte [access], 0
    jne try_mode
    call show_mode
    inc word [count]
    jmp .next
.done:
    cmp word [count], 0
    je unavailable
    mov ax, 4C00h
    int 21h

spaces:
    test cx, cx
    jz .end
    cmp byte [si], ' '
    je .take
    cmp byte [si], 9
    jne .end
.take:
    inc si
    dec cx
    jmp spaces
.end:
    ret

no_bios:
    mov si, no_bios_msg
    mov al, 1
    jmp finish
bad_list:
    mov si, bad_list_msg
    mov al, 1
    jmp finish
unavailable:
    mov si, unavailable_msg
    mov al, 3
    jmp finish

try_mode:
    mov bx, [current]
    cmp byte [access], 'L'
    jne .banked
    call linear
    jc unavailable
    or bh, 40h
    jmp .set
.banked:
    call banked
    jc unavailable
.set:
    ; Only a visible DOS text prompt should start the probe.
    mov [requested], bx
    mov ah, 0Fh
    int 10h
    and al, 7Fh
    cmp al, 3
    jne unavailable
    mov bx, [requested]
    mov ax, 4F02h
    int 10h
    mov byte [status], 4
    cmp ax, 4Fh
    jne .restore
    mov ax, 4F03h
    int 10h
    cmp ax, 4Fh
    jne .restore
    and bx, 41FFh
    cmp bx, [requested]
    jne .restore
    mov byte [status], 0
.restore:
    ; A failing set can still affect the display. Restore on both paths.
    mov ax, 3
    int 10h
    mov ah, 0Fh
    int 10h
    and al, 7Fh
    cmp al, 3
    jne .restore_error
    mov al, [status]
    test al, al
    jnz .set_error
    call show_mode
    mov si, pass_msg
    xor al, al
    jmp finish
.set_error:
    mov si, set_error_msg
    jmp finish
.restore_error:
    mov si, restore_error_msg
    mov al, 5
finish:
    push ax
    call print_str
    pop ax
    mov ah, 4Ch
    int 21h

; Access flags describe BIOS metadata, not physical/accelerator qualification.
linear:
    test word [info], 80h
    jz .bad
    cmp dword [info+40], 0
    je .bad
    clc
    ret
.bad:
    stc
    ret
banked:
    test word [info], 40h
    jnz .bad
    cmp word [info+4], 0
    je .bad
    cmp word [info+6], 0
    je .bad
    mov al, [info+2]
    and al, 1
    jz .other
    cmp word [info+8], 0
    jne .yes
.other:
    test byte [info+3], 1
    jz .bad
    cmp word [info+10], 0
    je .bad
.yes:
    clc
    ret
.bad:
    stc
    ret

show_mode:
    mov si, mode_msg
    call print_str
    mov ax, [current]
    call print_hex16
    mov al, ' '
    call print_char
    mov ax, [info+18]
    call print_dec16
    mov al, 'x'
    call print_char
    mov ax, [info+20]
    call print_dec16
    mov al, 'x'
    call print_char
    movzx ax, byte [info+25]
    call print_dec16
    mov si, bpp_msg
    call print_str
    ; VBE direct-colour modes may report 16 bpp for RGB555. Print actual
    ; component widths, first for banked then for linear when present.
    call banked
    jc .linear
    mov si, bank_msg
    call print_str
    mov di, info+31
    call masks
.linear:
    call linear
    jc .end
    mov si, lin_msg
    call print_str
    mov di, info+31
    cmp word [ctrl+4], 0300h
    jb .legacy
    mov di, info+54
.legacy:
    call masks
.end:
    mov si, crlf
    jmp print_str

masks:
    cmp byte [info+27], 6
    jne .done
    mov al, '='
    call print_char
    movzx ax, byte [di]
    call print_dec16
    mov al, '/'
    call print_char
    movzx ax, byte [di+2]
    call print_dec16
    mov al, '/'
    call print_char
    movzx ax, byte [di+4]
    call print_dec16
.done:
    ret
print_str:
        push ax
        push dx
        mov dx, si
        mov ah, 0x09
        int 0x21
        pop dx
        pop ax
        ret

print_char:
        push ax
        push dx
        mov dl, al
        mov ah, 0x02
        int 0x21
        pop dx
        pop ax
        ret

print_hex8:
        push ax
        push cx
        mov cl, al
        shr al, 4
        call .nib
        mov al, cl
        and al, 0x0F
        call .nib
        pop cx
        pop ax
        ret
.nib:
        add al, '0'
        cmp al, '9'
        jbe .out
        add al, 7
.out:
        call print_char
        ret

print_hex16:
        push ax
        xchg al, ah
        call print_hex8
        xchg al, ah
        call print_hex8
        pop ax
        ret

print_dec16:
        push ax
        push bx
        push cx
        push dx
        xor cx, cx
        mov bx, 10
.d16:
        xor dx, dx
        div bx
        push dx
        inc cx
        test ax, ax
        jnz .d16
.o16:
        pop dx
        add dl, '0'
        mov al, dl
        call print_char
        loop .o16
        pop dx
        pop cx
        pop bx
        pop ax
        ret

usage: db 'Usage: VBEMODE [hhhh B|L] (four hex digits from the list; B=banked L=linear)',13,10,'$'
no_bios_msg: db 'VBEMODE: VBE 2.0+ not available',13,10,'$'
bad_list_msg: db 'VBEMODE: invalid or unterminated BIOS mode list',13,10,'$'
unavailable_msg: db 'VBEMODE: requested mode/access unavailable or not at mode-3 DOS prompt',13,10,'$'
pass_msg: db 'VBEMODE: exact BIOS mode and text restore PASS',13,10,'$'
set_error_msg: db 'VBEMODE: mode set/readback failed; text restored',13,10,'$'
restore_error_msg: db 'VBEMODE: text restore could not be confirmed',13,10,'$'
mode_msg: db 'VBEMODE: $'
bpp_msg: db ' bpp$'
bank_msg: db ' BANK$'
lin_msg: db ' LFB$'
crlf: db 13,10,'$'
wanted: dw 0
current: dw 0
cursor: dw 0
requested: dw 0
count: dw 0
access: db 0
status: db 0
align 16
ctrl: times 512 db 0
info: times 256 db 0
modes: times 513 dw 0
times 1024 db 0
stack_top:
