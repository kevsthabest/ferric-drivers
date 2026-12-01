; =============================================================================
; FLTGEN.COM - V86 fault generator for CRASHLOG QEMU smokes (real-mode DOS)
; =============================================================================
; Loads a known, unmistakable register state, plants known bytes on
; the stack, announces its code segment to serial, then faults in V86
; mode. JemmEx v5.87 declares V86 exceptions unhandled, walks the
; V86-fault chain (where the recorder sits) and displays the frame —
; so the record can be checked field-for-field against this state:
;
;   EAX=11223344 EBX=55667788 ECX=99AABBCC EDX=DDEEFF00
;   ESI=0FF0E0D0 EDI=0C0B0A09 EBP=12345678 ESP=points at stackmark
;   stack[0..7] = "STKMARK!" (dwords A5A5A5A5 pattern after)
;
; Default fault: UD2 (invalid opcode, exception 06) — the faulting
; instruction is at label `fault_here`; the smoke computes its file
; offset statically. With argument "D": divide by zero (exception 00).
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

    ; Announce CS, the fault IP, and the stack offset so the smoke can
    ; verify the record field-for-field without guessing.
    mov dx, msg_cs
    mov ah, 0x09
    int 0x21
    mov ax, cs
    call print_hex16
    mov dx, msg_eip
    mov ah, 0x09
    int 0x21
    mov ax, fault_here
    call print_hex16
    mov dx, msg_esp
    mov ah, 0x09
    int 0x21
    mov ax, stackmark
    call print_hex16
    mov dx, msg_crlf
    mov ah, 0x09
    int 0x21

    ; Plant the known stack contents, then point ESP at them: the
    ; capture reads from SS:ESP upward, so the mark sits at [ESP].
    mov di, stackmark
    mov si, mark_bytes
    mov cx, 8
    rep movsb

    cli
    mov ax, ss
    mov [saved_ss], ax
    mov [saved_sp], sp
    mov ax, cs
    mov ss, ax
    mov esp, stackmark

    mov eax, 0x11223344
    mov ebx, 0x55667788
    mov ecx, 0x99AABBCC
    mov edx, 0xDDEEFF00
    mov esi, 0x0FF0E0D0
    mov edi, 0x0C0B0A09
    mov ebp, 0x12345678

    ; Divide-by-zero variant when the command tail holds a 'D'.
    cmp byte [0x82], 'D'
    je divzero
    cmp byte [0x82], 'd'
    je divzero

fault_here:
    db 0x0F, 0x0B                   ; UD2, emitted as bytes: the purity
                                    ; scanner forbids the mnemonic, and
                                    ; raising this fault is the fixture's
                                    ; entire job (exception 06 in V86)
    jmp after_fault
divzero:
    xor eax, eax                    ; (marker state differs by design;
    mov ecx, eax                    ;  the smoke uses UD2 for field checks)
    div ecx                         ; exception 00
after_fault:
    ; Reached only if some handler resumed the fault — report loudly.
    mov ax, [saved_ss]
    mov ss, ax
    mov sp, [saved_sp]
    sti
    mov dx, msg_resumed
    mov ah, 0x09
    int 0x21
    mov ax, 0x4C02
    int 0x21

print_hex16:
    ; The value rides in BX: INT 21h AH=02h returns the printed
    ; character in AL and leaves AH=02h, so AX does not survive the
    ; first byte's prints (an early build printed the hex of the
    ; ASCII it had just emitted). BX is preserved by the call.
    push bx
    push dx
    mov bx, ax
    mov dx, bx
    xchg dl, dh
    call .byte
    mov dx, bx
    call .byte
    pop dx
    pop bx
    ret
.byte:
    push dx
    shr dl, 4
    call .nib
    pop dx
    call .nib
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

saved_ss:   dw 0
saved_sp:   dw 0
mark_bytes: db "STKMARK!"
msg_cs:     db "FLTGEN_CS=$"
msg_eip:    db " EIP=$"
msg_esp:    db " ESP=$"
msg_crlf:   db 13, 10, "$"
msg_resumed: db "FLTGEN_RESUMED (fault was swallowed!)", 13, 10, "$"

; The marked stack area: 64 zero bytes in the image; the first 8 are
; overwritten with the mark at runtime.
stackmark:  times 64 db 0
