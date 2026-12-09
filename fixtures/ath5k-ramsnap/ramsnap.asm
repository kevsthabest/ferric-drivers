; Offline DOS rehearsal only. Not a physical-memory dump or a DMA test.
bits 16
org 0x100

%define CAPTURE_BYTES 64
%ifndef SNAP_CASE
%define SNAP_CASE 0                    ; synthetic late transition
%endif
%if SNAP_CASE < 0 || SNAP_CASE > 3
    %error "SNAP_CASE must be 0..3"
%endif

; Fixed source and destination labels in this .COM's own segment.
; No caller-provided pointer, no port I/O, no DOS calls inside a capture.
%macro capture 1
    mov si, test_buffer
    mov di, %1
    mov cx, CAPTURE_BYTES
    rep movsb
%endmacro

entry:
    push cs
    pop ds
    push cs
    pop es
    cld

    ; Reject operands, including addresses. DOS shell redirection is not an operand.
    xor cx, cx
    mov cl, [0x80]
    cmp cl, 126
    ja bad_args
    mov si, 0x81
.check_tail:
    jcxz sample
    lodsb
    cmp al, ' '
    je .space
    cmp al, 9
    jne bad_args
.space:
    loop .check_tail

sample:
    capture baseline
%if SNAP_CASE = 1
    call inject_test_payload             ; already visible before first snapshot
%endif
    ; Placeholder for the point after a candidate read; no hardware read here.
    capture first
%if SNAP_CASE = 0
    call inject_test_payload             ; deliberate CPU write, NOT a device write
%elif SNAP_CASE = 3
    mov byte [test_buffer + 8], 'S'      ; partially changed payload
%endif
    capture later

    ; Export only after all captures. Require exact-length write to stdout.
    mov bx, 1
    mov cx, record_end - record
    mov dx, record
    mov ah, 0x40
    int 0x21
    jc output_error
    cmp ax, record_end - record
    jne output_error
    mov ax, 0x4c00
    int 0x21

inject_test_payload:
    mov si, tag
    mov di, test_buffer + 8
    mov cx, tag_end - tag
    rep movsb
    ret

bad_args:
    mov ax, 0x4c02
    int 0x21
output_error:
    mov ax, 0x4c03
    int 0x21

tag: db 'SNAP-TAG-1'
tag_end:
test_buffer: times CAPTURE_BYTES db 0xa5

; RSN1, rehearsal-only case, count, little-endian capture size, raw bytes.
record: db 'RSN1', SNAP_CASE, 3
        dw CAPTURE_BYTES
baseline: times CAPTURE_BYTES db 0
first:    times CAPTURE_BYTES db 0
later:    times CAPTURE_BYTES db 0
record_end:
