; =============================================================================
; CL25PROBE.COM - INT 25h / volume-facts probe (real-mode DOS)
; =============================================================================
; Built for the CRASHLOG silicon leg diagnosis (2026-12-01): CRASHSET
; failed at stage 1 on the DynaBook -- its first INT 25h packet-form
; read of C: logical sector 0 returned an error, while the same call
; succeeds on the QEMU smoke image. This probe separates the possible
; causes on the real machine:
;
;   DOS_VER=<maj>.<min>     INT 21h AH=30h
;   I25_PKT_CF/AX/SIG       INT 25h packet form (CX=FFFF, DS:BX->packet),
;                           drive C:, LBA 0; SIG = boot-sector signature
;                           word when the read succeeds
;   I25_OLD_CF/AX/SIG       INT 25h classic form (CX=1, DX=0), same sector
;   BPB_CF/BPS              INT 21h AX=440Dh CX=0860h device BPB for C:
;   I13_EDD_CF/AH           INT 13h AH=42h physical read of LBA 0 (0x80)
;   I2173_CF/AX/SIG         INT 21h AX=7305h absolute disk read (DOS 7
;                           form), drive C:, LBA 0 -- the candidate
;                           replacement read primitive
;
; If PKT fails and OLD works, CRASHSET's read_logical must drop the
; packet form. If both fail, INT 25h is unavailable for this drive in
; this profile and the setup walk must be re-based on INT 13h.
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

    ; --- DOS version ------------------------------------------------------
    mov ah, 0x30
    int 0x21
    mov [dos_maj], al
    mov [dos_min], ah
    mov dx, msg_dosver
    call print
    movzx eax, byte [dos_maj]
    call print_dec32
    mov al, '.'
    call putc
    movzx eax, byte [dos_min]
    call print_dec32
    call crlf

    ; --- INT 25h packet form ----------------------------------------------
    mov dword [pkt], 0              ; LBA 0
    mov word [pkt + 4], 1           ; one sector
    mov word [pkt + 6], buf_pkt
    mov ax, ds
    mov word [pkt + 8], ax
    mov bx, pkt
    mov al, 2                       ; drive C:
    mov cx, 0xFFFF
    int 0x25
    pop dx                          ; INT 25h leaves flags on the stack
    mov [i25p_ax], ax
    pushf
    pop ax
    and ax, 1
    mov [i25p_cf], al
    mov dx, msg_pkt
    call print
    movzx eax, byte [i25p_cf]
    call print_dec32
    mov dx, msg_ax
    call print
    mov ax, [i25p_ax]
    call print_hex16
    cmp byte [i25p_cf], 0
    jne .pkt_done
    mov dx, msg_sig
    call print
    mov ax, [buf_pkt + 510]
    call print_hex16
.pkt_done:
    call crlf

    ; --- INT 25h classic form ----------------------------------------------
    mov bx, buf_old
    mov al, 2                       ; drive C:
    mov cx, 1                       ; one sector
    mov dx, 0                       ; starting sector 0
    int 0x25
    pop dx
    mov [i25o_ax], ax
    pushf
    pop ax
    and ax, 1
    mov [i25o_cf], al
    mov dx, msg_old
    call print
    movzx eax, byte [i25o_cf]
    call print_dec32
    mov dx, msg_ax
    call print
    mov ax, [i25o_ax]
    call print_hex16
    cmp byte [i25o_cf], 0
    jne .old_done
    mov dx, msg_sig
    call print
    mov ax, [buf_old + 510]
    call print_hex16
.old_done:
    call crlf

    ; --- Device BPB via IOCTL ----------------------------------------------
    mov byte [bpb_buf], 0
    mov ax, 0x440D
    mov bl, 3                       ; drive C:
    mov cx, 0x0860                  ; get device BPB
    mov dx, bpb_buf
    int 0x21
    pushf
    pop ax
    and ax, 1
    mov [bpb_cf], al
    mov dx, msg_bpb
    call print
    movzx eax, byte [bpb_cf]
    call print_dec32
    cmp byte [bpb_cf], 0
    jne .bpb_done
    mov dx, msg_bps
    call print
    movzx eax, word [bpb_buf + 1]   ; BPB bytes/sector follows the
                                    ; special-functions byte
    call print_dec32
.bpb_done:
    call crlf

    ; --- INT 13h EDD physical read, LBA 0 -----------------------------------
    mov byte [dap], 0x10
    mov byte [dap + 1], 0
    mov word [dap + 2], 1
    mov word [dap + 4], buf_edd
    mov ax, ds
    mov word [dap + 6], ax
    mov dword [dap + 8], 0
    mov dword [dap + 12], 0
    mov si, dap
    mov ah, 0x42
    mov dl, 0x80
    int 0x13
    mov [i13_ah], ah
    pushf
    pop ax
    and ax, 1
    mov [i13_cf], al
    mov dx, msg_i13
    call print
    movzx eax, byte [i13_cf]
    call print_dec32
    mov dx, msg_ah
    call print
    mov al, [i13_ah]
    call print_hex8
    call crlf

    ; --- INT 21h AX=7305h absolute disk read (DOS 7 form) -------------------
    mov dword [dio], 0              ; starting sector (logical, C:)
    mov word [dio + 4], 1           ; one sector
    mov word [dio + 6], buf_73
    mov ax, ds
    mov word [dio + 8], ax
    mov bx, dio
    mov dl, 3                       ; drive C: (1=A, 2=B, 3=C)
    xor si, si                      ; SI=0: read
    mov ax, 0x7305
    int 0x21
    mov [i73_ax], ax
    pushf
    pop ax
    and ax, 1
    mov [i73_cf], al
    mov dx, msg_i73
    call print
    movzx eax, byte [i73_cf]
    call print_dec32
    mov dx, msg_ax
    call print
    mov ax, [i73_ax]
    call print_hex16
    cmp byte [i73_cf], 0
    jne .i73_done
    mov dx, msg_sig
    call print
    mov ax, [buf_73 + 510]
    call print_hex16
.i73_done:
    call crlf

    mov ax, 0x4C00
    int 0x21

; -----------------------------------------------------------------------------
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
print_hex16:
    push ax
    mov al, ah
    call print_hex8
    pop ax
    call print_hex8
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

dos_maj:    db 0
dos_min:    db 0
i25p_cf:    db 0
i25p_ax:    dw 0
i25o_cf:    db 0
i25o_ax:    dw 0
bpb_cf:     db 0
i13_cf:     db 0
i13_ah:     db 0
i73_cf:     db 0
i73_ax:     dw 0
dio:        times 16 db 0
buf_73:     times 512 db 0
pkt:        times 16 db 0
dap:        times 16 db 0
bpb_buf:    times 64 db 0
buf_pkt:    times 512 db 0
buf_old:    times 512 db 0
buf_edd:    times 512 db 0

msg_dosver: db "DOS_VER=$"
msg_pkt:    db "I25_PKT_CF=$"
msg_old:    db "I25_OLD_CF=$"
msg_ax:     db " AX=$"
msg_sig:    db " SIG=$"
msg_bpb:    db "BPB_CF=$"
msg_bps:    db " BPS=$"
msg_i13:    db "I13_EDD_CF=$"
msg_ah:     db " AH=$"
msg_i73:    db "I2173_CF=$"
msg_crlf:   db 13, 10, "$"
