; Emulator-only raw witness. Synthetic reference is fixture RAM, never a
; device port. The zero gate word in the file is enabled only by the VM.
%ifndef OPTION8_PROBE_TIMING
    %error OPTION8_WITNESS_FIXTURE requires OPTION8_PROBE_TIMING
%endif
%define OW_CAPACITY 256

%macro OW_BEGIN 0
    pushf
    cmp dword [cs:ow_gate], 0x31574f21
    je %%armed
    popf
    mov ax, 0x4c02
    int 0x21
%%armed:
    popf
    OW_SAMPLE 1
%endmacro

%macro OW_END 0
    OW_SAMPLE 6
    pushf
    cmp byte [cs:ow_overflow], 0
    je %%complete
    popf
    mov ax, 0x4c03
    int 0x21
%%complete:
    popf
%endmacro

%macro OW_SAMPLE 1
    push edx
    mov edx, %1
    call ow_capture
    pop edx
%endmacro

%macro OW_STORAGE 0
ow_capture:
    pushf
    push eax
    push bx
    push es
    mov bx, [cs:ow_count]
    cmp bx, OW_CAPACITY
    jae .full
    shl bx, 4
    mov ax, 0x0040
    mov es, ax
    mov [cs:ow_rows+bx], edx
    mov eax, [cs:ow_reference]
    mov [cs:ow_rows+bx+4], eax
    mov eax, [es:0x006c]
    mov [cs:ow_rows+bx+8], eax
    mov eax, [cs:ow_reference]
    mov [cs:ow_rows+bx+12], eax
    inc word [cs:ow_count]
    jmp .done
.full:
    mov byte [cs:ow_overflow], 1
.done:
    pop es
    pop bx
    pop eax
    popf
    ret

    db 'OWLAB1TRACE'
ow_gate: dd 0
ow_reference: dd 0
ow_count: dw 0
ow_overflow: db 0
ow_rows: times OW_CAPACITY * 16 db 0
%endmacro
