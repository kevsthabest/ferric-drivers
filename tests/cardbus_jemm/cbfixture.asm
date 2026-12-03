; Synthetic callbacks for a test-only JLM linked with the real cb_jlm.asm.
; Does not forward PCI I/O, map MMIO, or power a socket.
cpu 386
bits 32
extern cb_yield
global cb_version, cb_probe_count, cb_query, cb_acquire, cb_release
global cb_start_audited, cb_shutdown, cb_audit, cb_dma_master
global cb_start_trace, cb_reassert_stage5, cb_can_unload
section .data align=4
retained: dd 0
section .text align=4
cb_start_audited:
    push ebx
    push esi
    mov ebx,[0x046c]             ; BIOS ticks, advanced by the chained IRQ0 handler
    mov esi,2000000
.wait:
    call cb_yield
    cmp ebx,[0x046c]
    jne .tick
    dec esi
    jnz .wait
    mov eax,5
    jmp .done
.tick:
    mov dword [retained],2      ; first CBSTOP models a cleanup failure
    xor eax,eax
.done:
    pop esi
    pop ebx
    ret
cb_shutdown:
    cmp dword [retained],2
    jne .clean
    mov dword [retained],1
    mov eax,7
    ret
.clean:
    mov dword [retained],0
    xor eax,eax
    ret
cb_can_unload:
    xor eax,eax
    cmp dword [retained],0
    sete al
    ret
cb_version:
    mov eax,0x10000
    ret
cb_probe_count:
    mov eax,0xcbf1              ; marker outside the real 0..2 probe count
    ret
cb_query:
cb_acquire:
cb_release:
cb_audit:
cb_dma_master:
cb_start_trace:
cb_reassert_stage5:
    xor eax,eax
    ret
