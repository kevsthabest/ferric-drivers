; =============================================================================
; CRASHLOG.EXE - reader for C:\CRASHLOG.BIN (real-mode DOS)
; =============================================================================
; Dumps the ring newest-first, one block per record, in the layout of
; the JemmEx exception screen (the display the recorder preserves).
; Records are validated (magic, tail magic, CRC-16) before printing;
; torn or empty slots are skipped, never shown as faults.
;
;   CRASHLOG        dump valid records, newest first
;   CRASHLOG /RAW   also copy the ring verbatim to CRASHLOG.RAW
;                   (the raw file is what AGENTD fetches and the host
;                   parser reads)
;
; Coverage reminder printed with every dump: this recorder generation
; covers V86-mode faults only. DPMI-client and ring-0 faults are a
; documented gap of the pinned Jemm build — no record is expected
; for them, and their absence proves nothing either way.
;
; The MZ header is prepended by build.sh (it needs the final size);
; this body is assembled flat with org 0 and entered at offset 0.
; =============================================================================

cpu 386
bits 16
org 0

REC_SIZE    equ 512
RING_BYTES  equ 32768

; Record offsets (mirror tools/crashlog_parse.py).
R_SEQ       equ 0x08
R_RTC       equ 0x0C
R_EXC       equ 0x14
R_FLAGS     equ 0x15
R_ERROR     equ 0x18
R_REGS      equ 0x1C
R_CSIP      equ 0x70
R_STACK     equ 0x80
R_TAG       equ 0x140
R_INSTR     equ 0x150
R_CRC       equ 0x1FC
R_TAIL      equ 0x1FE
; Register indices within R_REGS.
RG_EDI      equ 0
RG_ESI      equ 1
RG_EBP      equ 2
RG_EBX      equ 3
RG_EDX      equ 4
RG_ECX      equ 5
RG_EAX      equ 6
RG_ERROR    equ 8
RG_EIP      equ 9
RG_CS       equ 10
RG_EFLAGS   equ 11
RG_ESP      equ 12
RG_SS       equ 13
RG_ES       equ 14
RG_DS       equ 15
RG_FS       equ 16
RG_GS       equ 17
RG_CR0      equ 18
RG_CR2      equ 19
RG_CR4      equ 20

entry:
    cld
    mov ax, cs
    mov ds, ax
    mov es, ax
    ; Own stack just past the image.
    cli
    mov ax, body_end
    shr ax, 4
    mov bx, cs
    add ax, bx
    mov ss, ax
    mov sp, 0x800
    sti

    ; The ring is read one record at a time into rec_copy (see
    ; load_record): an earlier build allocated a 32 KiB buffer for
    ; the whole ring, and DOS refused the allocation in the loaded
    ; profile-2 environment, so the reader never ran there. A test
    ; utility must fit beside the drivers it inspects.

    ; /RAW in the command tail?
    mov byte [raw_mode], 0
    mov si, 0x81
.scan:
    lodsb
    cmp al, 0x0D
    je .scanned
    cmp al, '/'
    jne .scan
    mov al, [si]
    or al, 0x20
    cmp al, 'r'
    jne .scan
    mov byte [raw_mode], 1
    jmp .scan
.scanned:

    ; Open the ring and verify its size (seek to end).
    mov dx, ring_path
    mov ax, 0x3D00
    int 0x21
    jc .nofile
    mov [ring_handle], ax
    mov bx, ax
    xor cx, cx
    xor dx, dx
    mov ax, 0x4202
    int 0x21
    jc .badsize
    cmp dx, 0
    jne .badsize
    cmp ax, RING_BYTES
    jne .badsize

    cmp byte [raw_mode], 0
    je .dump
    call write_raw

.dump:
    mov dx, msg_header
    call print
    call dump_ring
    mov ax, 0x4C00
    int 0x21

.nofile:
    mov dx, msg_nofile
    jmp .err
.badsize:
    mov dx, msg_badsize
.err:
    call print
    mov ax, 0x4C01
    int 0x21

; -----------------------------------------------------------------------------
; write_raw: copy the ring buffer to CRASHLOG.RAW in the current dir.
; -----------------------------------------------------------------------------
write_raw:
    mov dx, raw_path
    xor cx, cx
    mov ah, 0x3C
    int 0x21
    jc .done
    mov [raw_handle], ax
    ; Rewind the ring, then copy record by record.
    mov bx, [ring_handle]
    xor cx, cx
    xor dx, dx
    mov ax, 0x4200
    int 0x21
    mov cx, 64
.copy:
    push cx
    mov bx, [ring_handle]
    mov dx, rec_copy
    mov cx, REC_SIZE
    mov ah, 0x3F
    int 0x21
    mov bx, [raw_handle]
    mov dx, rec_copy
    mov cx, REC_SIZE
    mov ah, 0x40
    int 0x21
    pop cx
    loop .copy
    mov bx, [raw_handle]
    mov ah, 0x3E
    int 0x21
.done:
    ret

; -----------------------------------------------------------------------------
; load_record: BX = slot -> read that record into rec_copy.
; Returns CF set on any I/O error or short read.
; -----------------------------------------------------------------------------
load_record:
    push bx
    push cx
    push dx
    mov dx, bx
    shl dx, 9                       ; offset = slot * 512 <= 32256,
    xor cx, cx                      ; so it fits DX with CX = 0
    mov bx, [ring_handle]
    mov ax, 0x4200
    int 0x21
    jc .err
    mov bx, [ring_handle]
    mov dx, rec_copy
    mov cx, REC_SIZE
    mov ah, 0x3F
    int 0x21
    jc .err
    cmp ax, REC_SIZE
    jne .err
    pop dx
    pop cx
    pop bx
    clc
    ret
.err:
    pop dx
    pop cx
    pop bx
    stc
    ret

; -----------------------------------------------------------------------------
; Record validation: slot in BX (0..63), loaded via load_record.
; Returns CF clear if the record in rec_copy is valid.
; -----------------------------------------------------------------------------
slot_valid:
    call load_record
    jc .bad
    cmp dword [rec_copy], 0x31474C43        ; "CLG1"
    jne .bad
    cmp word [rec_copy + R_TAIL], 0x4C43
    jne .bad
    mov si, rec_copy
    mov cx, 508
    call crc16_here                         ; DS:SI, CX -> AX
    cmp ax, [rec_copy + R_CRC]
    jne .bad
    clc
    ret
.bad:
    stc
    ret

; crc16_here: DS:SI = data, CX = length -> AX = CRC-16/CCITT-FALSE.
crc16_here:
    push bx
    push cx
    push dx
    push si
    mov dx, 0xFFFF
.byte_loop:
    movzx ax, byte [si]
    inc si
    shl ax, 8
    xor dx, ax
    push cx
    mov cx, 8
.bit_loop:
    add dx, dx
    jnc .no_poly
    xor dx, 0x1021
.no_poly:
    loop .bit_loop
    pop cx
    loop .byte_loop
    mov ax, dx
    pop si
    pop dx
    pop cx
    pop bx
    ret

; -----------------------------------------------------------------------------
; dump_ring: print valid records newest-first.
; -----------------------------------------------------------------------------
dump_ring:
    mov byte [printed_any], 0
    ; printed_flag[64] starts zeroed (BSS in the image is zero-filled
    ; because the body is a flat file image).
.next_pass:
    ; Find the unprinted valid record with the highest sequence.
    ; Sequences are unique in a healthy ring, so max-among-unprinted
    ; repeated to exhaustion is exactly newest-first.
    mov dword [best_seq], 0
    mov word [best_slot], 0xFFFF
    xor bx, bx
.scan:
    cmp byte [printed_flag + bx], 0
    jne .skip
    call slot_valid
    jc .skip
    mov eax, [rec_copy + R_SEQ]
    cmp word [best_slot], 0xFFFF
    je .take
    cmp eax, [best_seq]
    jbe .skip
.take:
    mov [best_seq], eax
    mov [best_slot], bx
.skip:
    inc bx
    cmp bx, 64
    jb .scan
    cmp word [best_slot], 0xFFFF
    je .done
    mov bx, [best_slot]
    mov byte [printed_flag + bx], 1
    call print_record
    mov byte [printed_any], 1
    jmp .next_pass
.done:
    cmp byte [printed_any], 0
    jne .ret
    mov dx, msg_none
    call print
.ret:
    mov dx, msg_coverage
    call print
    ret

; print_record: BX = slot. Copies the record locally, then prints.
print_record:
    call load_record
    jc .ret
    mov [cur_slot], bx

    mov dx, msg_rec1
    call print
    mov eax, [rec_copy + R_SEQ]
    call print_dec32
    mov dx, msg_rec2
    call print
    mov ax, [cur_slot]
    call print_dec16
    mov dx, msg_rtc
    call print
    ; RTC BCD bytes: [3]=day [4]=month [5]=year [6]=century,
    ; [0]=sec [1]=min [2]=hour (order: sec,min,hour,dow,day,mon,yr,cent)
    mov al, [rec_copy + R_RTC + 6]
    call print_bcd
    mov al, [rec_copy + R_RTC + 5]
    call print_bcd
    mov al, '-'
    call putc
    mov al, [rec_copy + R_RTC + 4]
    call print_bcd
    mov al, '-'
    call putc
    mov al, [rec_copy + R_RTC + 3]
    call print_bcd
    mov al, ' '
    call putc
    mov al, [rec_copy + R_RTC + 2]
    call print_bcd
    mov al, ':'
    call putc
    mov al, [rec_copy + R_RTC + 1]
    call print_bcd
    mov al, ':'
    call putc
    mov al, [rec_copy + R_RTC + 0]
    call print_bcd
    call crlf

    mov dx, msg_exc
    call print
    mov al, [rec_copy + R_EXC]
    call print_hex8
    mov dx, msg_err
    call print
    mov eax, [rec_copy + R_ERROR]
    call print_hex32
    mov dx, msg_mode
    call print
    test byte [rec_copy + R_FLAGS], 1
    jz .notedd
    mov dx, msg_edd
    jmp .mode_done
.notedd:
    test byte [rec_copy + R_FLAGS], 2
    jz .unknown
    mov dx, msg_chs
    jmp .mode_done
.unknown:
    mov dx, msg_none2
.mode_done:
    call print
    call crlf

    ; Register rows in the display's order.
    mov dx, msg_eax
    call print
    mov si, RG_EAX
    call print_reg
    mov dx, msg_ebx
    call print
    mov si, RG_EBX
    call print_reg
    mov dx, msg_ecx
    call print
    mov si, RG_ECX
    call print_reg
    mov dx, msg_edx
    call print
    mov si, RG_EDX
    call print_reg
    call crlf
    mov dx, msg_esi
    call print
    mov si, RG_ESI
    call print_reg
    mov dx, msg_edi
    call print
    mov si, RG_EDI
    call print_reg
    mov dx, msg_ebp
    call print
    mov si, RG_EBP
    call print_reg
    mov dx, msg_esp
    call print
    mov si, RG_ESP
    call print_reg
    call crlf
    mov dx, msg_csip
    call print
    mov si, RG_CS
    call print_reg16
    mov al, ':'
    call putc
    mov si, RG_EIP
    call print_reg
    mov dx, msg_ssesp
    call print
    mov si, RG_SS
    call print_reg16
    mov al, ':'
    call putc
    mov si, RG_ESP
    call print_reg
    mov dx, msg_efl
    call print
    mov si, RG_EFLAGS
    call print_reg
    call crlf
    mov dx, msg_segs
    call print
    mov si, RG_DS
    call print_reg16
    mov al, ' '
    call putc
    mov si, RG_ES
    call print_reg16
    mov al, ' '
    call putc
    mov si, RG_FS
    call print_reg16
    mov al, ' '
    call putc
    mov si, RG_GS
    call print_reg16
    mov dx, msg_crs
    call print
    mov si, RG_CR0
    call print_reg
    mov al, ' '
    call putc
    mov si, RG_CR2
    call print_reg
    mov al, ' '
    call putc
    mov si, RG_CR4
    call print_reg
    call crlf

    mov dx, msg_code
    call print
    mov cx, 16
    mov si, R_CSIP
    call print_bytes
    call crlf
    mov dx, msg_stack
    call print
    mov cx, 32
    mov si, R_STACK
    call print_bytes
    call crlf

    mov dx, msg_tag
    call print
    mov si, R_TAG
    mov cx, 16
.tag_loop:
    mov al, [rec_copy + si]
    inc si
    test al, al
    jz .tag_pad
    call putc
    loop .tag_loop
    jmp .tag_done
.tag_pad:
    mov al, '.'
    call putc
    loop .tag_pad
.tag_done:
    call crlf

    ; Instrumentation: all four dwords zero in this version.
    mov dx, msg_instr
    call print
    mov eax, [rec_copy + R_INSTR]
    or eax, [rec_copy + R_INSTR + 4]
    or eax, [rec_copy + R_INSTR + 8]
    or eax, [rec_copy + R_INSTR + 12]
    test eax, eax
    jnz .instr_some
    mov dx, msg_absent
    call print
    call crlf
    ret
.instr_some:
    mov si, 0
    call print_reg_at_instr
    mov al, ' '
    call putc
    mov si, 1
    call print_reg_at_instr
    mov al, ' '
    call putc
    mov si, 2
    call print_reg_at_instr
    mov al, ' '
    call putc
    mov si, 3
    call print_reg_at_instr
    call crlf
.ret:
    ret

print_reg_at_instr:
    movzx esi, si
    mov eax, [rec_copy + R_INSTR + esi * 4]
    call print_hex32
    ret

; print_reg: SI = register index -> 8 hex digits.
print_reg:
    movzx esi, si
    mov eax, [rec_copy + R_REGS + esi * 4]
    call print_hex32
    ret
print_reg16:
    movzx esi, si
    mov ax, [rec_copy + R_REGS + esi * 4]
    call print_hex16
    ret

; print_bytes: SI = record offset, CX = count -> hex pairs + spaces.
print_bytes:
    push cx
    push si
.b:
    mov al, [rec_copy + si]
    inc si
    call print_hex8
    mov al, ' '
    call putc
    loop .b
    pop si
    pop cx
    ret

; -----------------------------------------------------------------------------
; Printing helpers.
; -----------------------------------------------------------------------------
print:
    mov ah, 0x09
    int 0x21
    ret
putc:
    push dx
    mov dl, al
    mov ah, 0x02
    int 0x21
    pop dx
    ret
crlf:
    mov dx, msg_crlf
    jmp print
print_bcd:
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
    mov ah, 0x02
    int 0x21
    ret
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
print_hex16:
    push ax
    xchg al, ah
    call print_hex8
    pop ax
    call print_hex8
    ret
print_hex32:
    push eax
    shr eax, 16
    call print_hex16
    pop eax
    call print_hex16
    ret
print_dec16:
    pushad
    movzx eax, ax
    mov ebx, 10
    xor ecx, ecx
    jmp print_dec32.body
print_dec32:
    pushad
    mov ebx, 10
    xor ecx, ecx
.body:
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

; =============================================================================
; Data.
; =============================================================================
ring_handle:    dw 0xFFFF
raw_handle:     dw 0xFFFF
raw_mode:       db 0
printed_any:    db 0
best_seq:       dd 0
best_slot:      dw 0
cur_slot:       dw 0
printed_flag:   times 64 db 0
rec_copy:       times REC_SIZE db 0

ring_path:      db "C:\CRASHLOG.BIN", 0
raw_path:       db "CRASHLOG.RAW", 0

msg_header:     db "CRASHLOG ring dump (newest first)", 13, 10, "$"
msg_nofile:     db "CRASHLOG: C:\CRASHLOG.BIN not found", 13, 10, "$"
msg_badsize:    db "CRASHLOG: ring file has wrong size", 13, 10, "$"
msg_none:       db "CRASHLOG: no valid records in the ring", 13, 10, "$"
msg_coverage:   db "Coverage: V86-mode faults only. DPMI-client and ring-0 faults", 13, 10
                db "are a documented gap of this Jemm build and produce no record.", 13, 10, "$"
msg_rec1:       db "--- record seq $"
msg_rec2:       db " (slot $"
msg_rtc:        db ") RTC $"
msg_exc:        db "Exception $"
msg_err:        db "  err=$"
msg_mode:       db "  write-mode=$"
msg_edd:        db "EDD$"
msg_chs:        db "CHS$"
msg_none2:      db "?$"
msg_eax:        db "EAX=$"
msg_ebx:        db " EBX=$"
msg_ecx:        db " ECX=$"
msg_edx:        db " EDX=$"
msg_esi:        db "ESI=$"
msg_edi:        db " EDI=$"
msg_ebp:        db " EBP=$"
msg_esp:        db " ESP=$"
msg_csip:       db "CS:EIP=$"
msg_ssesp:      db " SS:ESP=$"
msg_efl:        db " EFL=$"
msg_segs:       db "DS=$"
msg_crs:        db " CR0/CR2/CR4=$"
msg_code:       db "code: $"
msg_stack:      db "stack: $"
msg_tag:        db "tag: $"
msg_instr:      db "instrumentation (watermark/phys/lin/canary): $"
msg_absent:     db "absent (zero) in this version$"
msg_crlf:       db 13, 10, "$"

body_end:
