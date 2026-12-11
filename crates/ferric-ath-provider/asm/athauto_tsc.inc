; Pentium-class watchdog, included only in the DynaBook ATHAUTO test COM.
; Keep all other DOS clients and resident modules at 386.
cpu 586
read_pace_cycles:
%ifdef ATHAUTO_TEST_CLOCK
    int 0xfd        ; test harness only; not enabled by the DOS build
%else
    rdtsc
%endif
    ret
pace_has_tsc:
    push ebx
    push ecx
    push edx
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
    jz .no
    xor eax,eax
    cpuid
    test eax,eax
    jz .no
    mov eax,1
    cpuid
    test edx,1<<4
    jz .no
    clc
    jmp .out
.no:
    stc
.out:
    pop edx
    pop ecx
    pop ebx
    ret
cpu 386
