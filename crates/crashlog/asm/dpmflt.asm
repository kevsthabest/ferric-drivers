; =============================================================================
; DPMFLT.COM - DPMI-client fault generator (negative-coverage test)
; =============================================================================
; Enters protected mode through the resident DPMI host (HDPMI32i in
; the harness) and raises exception 06 there. Jemm v5.87 has NO hook
; surface for DPMI-client faults (verification report, finding 1), so
; the armed CRASHLOG recorder must produce NO record for this fault
; and the ring must be byte-identical afterwards — the documented
; coverage gap behaving as documented, not recording garbage and not
; disturbing the fault. The smoke asserts exactly that.
; =============================================================================

cpu 386
bits 16
org 0x0100

start:
    cld
    push cs
    pop ds

    mov dx, msg_start
    mov ah, 0x09
    int 0x21

    ; DPMI installation check.
    mov ax, 0x1687
    int 0x2F
    test ax, ax
    jnz nohost
    mov [entry], di
    mov [entry + 2], es
    ; Allocate the host's private data area (SI paragraphs).
    test si, si
    jz .nopriv
    mov bx, si
    mov ah, 0x48
    int 0x21
    jc nohost
    mov es, ax
.nopriv:
    ; Enter protected mode as a 32-bit application. On return, CS is
    ; a 32-bit selector over the same image; the code below the call
    ; is assembled as 32-bit.
    mov ax, 1
    call far [entry]
    jc nohost

bits 32
pm_start:
    mov eax, 0x0D06F00D             ; marker state (never to be recorded)
    mov ebx, 0x0D06BEEF
    mov ecx, 0x0D06CAFE
    db 0x0F, 0x0B                   ; UD2 as bytes (see FLTGEN): exception
                                    ; 06 raised inside a DPMI client
    ; HDPMI aborts a client on an unhandled exception, so control is
    ; not expected back here. If it ever returns, exit distinctly.
    mov ax, 0x4C03
    int 0x21

bits 16
nohost:
    push cs
    pop ds
    mov dx, msg_nohost
    mov ah, 0x09
    int 0x21
    mov ax, 0x4C01
    int 0x21

entry:      dd 0
msg_start:  db "DPMFLT: entering protected mode", 13, 10, "$"
msg_nohost: db "DPMFLT: no DPMI host / entry failed", 13, 10, "$"
