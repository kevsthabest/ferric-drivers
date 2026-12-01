; =============================================================================
; CLTEST.JLM - chain-test fixture for the CRASHLOG QEMU smoke
; =============================================================================
; A minimal second consumer of the V86 unhandled-fault chain. It
; hooks fault 6 BEFORE the recorder is loaded, stamps a signature
; and a counter into the BIOS inter-application area (0040:00F0),
; and chains onward. The smoke loads recorders and generators in an
; order that puts this fixture DOWNSTREAM of the recorder (loaded
; first, so the recorder's chain leads here): if the recorder failed
; to chain, this stamp would never appear even though the recorder
; recorded — the two assertions together prove record-then-chain.
; =============================================================================

cpu 386
bits 32

VMM_GetVersion          equ 0
VMM_Hook_V86_Fault      equ 21
VMM_Unhook_V86_Fault    equ 37

%macro VMMCall 1
    int 0x20
    dw %1
    dw 1
%endmacro

section .text

global DllMain
global __ddb

; The chain cell MUST sit immediately before its hook proc:
; Hook_V86_Fault stores the previous handler at [proc-4].
dd 0
hook6_prev:
fault6_hook:
    pushfd                          ; inc would clobber flags; chain
    push eax                        ; members pass everything through
    push edi
    mov edi, 0x400F0                ; 0040:00F0 linear
    mov dword [edi], 0x31544C43     ; "CLT1"
    inc byte [edi + 4]              ; hit counter
    pop edi
    pop eax
    popfd
    jmp dword [hook6_prev]          ; chain onward, always

DllMain:
    cmp dword [esp + 8], 1          ; DLL_PROCESS_ATTACH
    je .attach
    cmp dword [esp + 8], 0          ; DLL_PROCESS_DETACH
    je .detach
    mov eax, 1
    ret 12
.attach:
    push esi
    mov eax, 6
    lea esi, [fault6_hook]
    VMMCall VMM_Hook_V86_Fault
    pop esi
    mov eax, 1
    ret 12
.detach:
    push esi
    mov eax, 6
    lea esi, [fault6_hook]
    VMMCall VMM_Unhook_V86_Fault
    pop esi
    mov eax, 1
    ret 12

section .data
__ddb:
    dd 0                            ; Next (filled by JLOAD)
    dw 0x0100                       ; Version
    dw 0xFD08                       ; Req_Device_Number (test-only id)
    db 0x01                         ; Major
    db 0x00                         ; Minor
    dw 0                            ; Flags
    db "CLTEST  "                   ; Name (8 bytes)
    dd 0x80000000                   ; Init_Order UNDEFINED
    dd control_proc                 ; Control_Proc
    dd v86_api_proc                 ; V86_API_Proc
    dd 0                            ; PM_API_Proc
    dd 0                            ; V86_API_CSIP
    dd 0                            ; PM_API_CSIP
    dd 0                            ; Reference_Data
    dd 0                            ; Service_Table_Ptr
    dd 0                            ; Service_Table_Size
    dd 0                            ; Win32_Service_Table
    dd 0                            ; Prev
    dd 80                           ; Size
    dd 0
    dd 0
    dd 0

section .text
control_proc:
    clc
    ret
v86_api_proc:
    ret
