; Opt-in diagnostic only. Included by the alternate ATH5K build, never
; the baseline JLM. The client supplies only a bounded output buffer.
%define GD_BYTES 204
%define GD_PAGE_DIR 0xf8001000
%define GD_PTE_BASE 0xff800000
section .data
align 4
gd_capture: times GD_BYTES db 0
gd_localize: times 128 db 0
gd_active: dd 0
gd_seen: dd 0
section .text
cpu p6
gd_dispatch:
    pushad
    ; Save validated conventional-memory output pointer across all calls.
    movzx edi,word [ebp+CLIENT_EDI]
    cmp edi,0x10000-GD_BYTES
    ja .bad
    movzx eax,word [ebp+CLIENT_ES]
    shl eax,4
    add edi,eax
    cmp edi,0x500
    jb .bad
    cmp edi,0xa0000-GD_BYTES
    ja .bad
    push edi
    VMMCall 0
    cmp eax,0x00570005
    jne .refuse
    mov [gd_capture+4],eax

    ; Confirm CPUID exists, restoring the original EFLAGS immediately.
    pushfd
    pop edx
    mov eax,edx
    xor eax,0x00200000
    push eax
    popfd
    pushfd
    pop eax
    push edx
    popfd
    xor eax,edx
    test eax,0x00200000
    jz .refuse
    xor eax,eax
    cpuid
    cmp eax,1
    jb .refuse
    cmp ebx,0x756e6547
    jne .refuse
    cmp edx,0x49656e69
    jne .refuse
    cmp ecx,0x6c65746e
    jne .refuse
    mov [gd_capture+16],ebx
    mov [gd_capture+20],edx
    mov [gd_capture+24],ecx
    mov eax,1
    cpuid
    cmp eax,0x000006b1
    jne .refuse
    mov [gd_capture+8],eax
    mov [gd_capture+12],edx
    and edx,0x00031020
    cmp edx,0x00031020
    jne .refuse
    mov eax,cr0
    mov [gd_capture+28],eax
    and eax,0xe0000001
    cmp eax,0x80000001
    jne .refuse
    mov eax,cr4
    mov [gd_capture+32],eax
    test eax,0x20
    jnz .refuse

    call gd_check_directory
    jne .refuse

    mov ecx,0xfe
    rdmsr
    mov [gd_capture+44],eax
    mov [gd_capture+48],edx
    ; Scope register reads to the eight pairs on the pinned CPU.
    ; Preserve disabled pairs and reject an unexpected count.
    cmp al,8
    jne .refuse
    mov ecx,0x277
    rdmsr
    mov [gd_capture+36],eax
    mov [gd_capture+40],edx
    mov ecx,0x2ff
    rdmsr
    mov [gd_capture+52],eax
    mov [gd_capture+56],edx
    mov ecx,0x200
    mov edi,gd_capture+60
.pair:
    rdmsr
    mov [edi],eax
    mov [edi+4],edx
    add edi,8
    inc ecx
    cmp ecx,0x210
    jb .pair

    ; Reuse the existing fixed, memory-only localization and cleanup.
    ; Neither mapping is alive after it returns, so observe inside it.
    mov dword [gd_seen],0
    mov dword [gd_active],1
    push dword gd_localize
    call ath_localize
    add esp,4
    mov dword [gd_active],0
    test eax,eax
    jnz .return_error
    mov eax,[gd_localize+4]
    test eax,eax
    jnz .return_error                  ; preserve status 7 (retained cleanup)
    cmp dword [gd_seen],2
    jne .refuse
    cmp dword [gd_localize+40],0x78
    jne .refuse
    cmp dword [gd_localize+44],0x78
    jne .refuse
    mov eax,[gd_capture+192]
    cmp eax,[gd_localize+120]
    jne .refuse
    mov eax,[gd_capture+200]
    cmp eax,[gd_localize+124]
    jne .refuse
    mov dword [gd_capture],0x31304447   ; GD01
    pop edi
    mov esi,gd_capture
    mov ecx,GD_BYTES/4
    rep movsd
    xor eax,eax
    jmp .result
.refuse:
    mov eax,9
.return_error:
    add esp,4
.result:
    mov [ebp+CLIENT_EAX],eax
    popad
    ret
.bad:
    mov eax,9
    jmp .result

; EAX is the original PTE; ECX is the checked owned linear page.
; Capture exactly the two visits to the fixed SREV frame. The pinned
; Jemm uses F8001000 for its page directory (JSYSTEM.INC ?PAGEDIR).
; No client-selected address, page-table write, port I/O, or MSR write.
gd_observe_pte:
    mov edx,eax
    and edx,0xfffff001
    cmp edx,0xf7d04001
    jne .done
    mov edx,[gd_seen]
    cmp edx,2
    jae .overflow
    push eax
    call gd_check_directory
    pop eax
    jne .overflow
    shr ecx,22
    mov ecx,[GD_PAGE_DIR+ecx*4]
    mov [gd_capture+188+edx*8],ecx
    mov [gd_capture+192+edx*8],eax
    inc dword [gd_seen]
.done:
    ret
.overflow:
    mov dword [gd_seen],3
    ret
; Only called with the pinned Jemm aperture and present non-PAE paging.
; JLoad InitMapPage maps the system-space page table in that aperture.
; Compare the alias's present PTE to the *current* directory physical
; frame (CR3) before dereferencing the directory. A refusal during a
; temporary mapping poisons the report but leaves cleanup to MAPLOCAL.
; Clobbers EAX and sets ZF; preserves ECX and EDX for the observation.
gd_check_directory:
    mov eax,cr3
    and eax,0xfffff000
    or eax,1
    push edx
    mov edx,[GD_PTE_BASE+(GD_PAGE_DIR >> 10)]
    and edx,0xfffff001
    cmp edx,eax
    pop edx
    ret
cpu 386
