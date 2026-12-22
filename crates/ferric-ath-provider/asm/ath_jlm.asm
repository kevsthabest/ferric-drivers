; Experimental standalone AR2413 consumer FD0A. No activation on load.
cpu 386
bits 32
extern ath_version,ath_probe,ath_shutdown,ath_query,ath_trace,ath_map_trace,ath_positive_control,ath_localize
%ifdef PACKET_TELEMETRY
extern ath_dos_netdiag
%endif
extern ath_packet_api,ath_packet_ready,ath_packet_busy,ath_upcall_next,ath_upcall_after
extern ath_irq_ack,ath_irq_enable,ath_timer_tick
extern ath_arena_check,ath_image_retained,ath_prepare_only
extern ath_stub_validate,ath_dos_scan,ath_dos_connect,ath_connect_policy,ath_disconnect,ath_connection_state
%ifdef RECONNECT_BENCH
extern ath_dos_rejoin
%endif
%ifdef FOREGROUND_RECOVERY_REVIEW
extern ath_dos_recover,ath_dos_recovery_generation
%ifdef FOREGROUND_AUTO_REVIEW
extern ath_dos_recovery_profile
%endif
%endif
%define PKT_BRIDGE_VECTOR 0xF1
%define TIMER_VECTOR 0x1C
%define IRQ11_VECTOR 0x73
%define VMM_SIMULATE_FAR_RET 13
%define VMM_SIMULATE_FAR_CALL 11
%define VMM_BEGIN_NEST_EXEC 23
%define VMM_RESUME_EXEC 25
%define VMM_END_NEST_EXEC 26
%define VMM_HOOK_V86_INT_CHAIN 4
%define VMM_UNHOOK_V86_INT_CHAIN 0x24
%define VMM_GET_DDB 48
%define CLIENT_EDI 0
%define CLIENT_ESI 4
%define CLIENT_EBX 16
%define CLIENT_EDX 20
%define CLIENT_ECX 24
%define CLIENT_EAX 28
%define CLIENT_EFLAGS 48
%define CLIENT_ES 60
%define CLIENT_DS 64

%define VMM_PAGE_FREE 0x12
%define VMM_PAGE_RESERVE 0x27
%define VMM_PAGE_COMMIT_PHYS 0x2A
%define PR_SYSTEM 0x80080000
%define PC_MMIO_FLAGS 0x40120000
%macro VMMCall 1
 int 0x20
 dw %1,1
%endmacro
%macro FRESCall 1
 int 0x20
 dw %1,0xFD0B
%endmacro
%macro CBCall 1
 int 0x20
 dw %1,0xFD09
%endmacro
section .data align=4
services: dd ath_version
_pkt_oldvec: dd 0
timer_oldvec: dd 0
irq11_oldvec: dd 0
bridge_hooked: dd 0
timer_hooked: dd 0
irq11_hooked: dd 0
claim60: dd 0
claimf1: dd 0
net_in_upcall: dd 0
net_upcall_buf: times 8 dd 0
net_saved_client: times 19 dd 0
net_budget: dd 0
stub_segment: dd 0
old_vector: dd 0
stub_start: incbin "out/athstub.bin"
stub_end:
global _ddb
_ddb:
 dd 0
 dw 0x0100,0xFD0A
 db 1,0
 dw 0
 db "ATH5K   "
 dd 0x80000000,control,dispatch
 dd 0,0,0,0
 dd services,1
 dd 0,0,80,0,0,0
section .bss align=16
owned_arena: resb 0x4fff ; 16 KiB plus up to a page of alignment padding
owned_arena_end:
; Private Ring-0 stack for the connect dispatch. The WPA2 path under
; ath_dos_connect (PBKDF2-HMAC-SHA1, key expansion, the handshake) carries
; the deepest call chain in this driver, and the dispatch otherwise runs
; it on Jemm's small monitor stack, where an overflow writes through into
; the monitor and triple-faults the machine. The working FERRIC.JLM
; learned this on its own connect path and switches to a dedicated 8 KiB
; stack there (ferric-dos d985ce8); this mirrors that fix.
ath_saved_esp: resd 1
alignb 16
%ifdef FOREGROUND_AUTO_REVIEW
; #169 disassembly also exceeds 8 KiB on a manual rejoin call chain.
ath_r0_stack: resb 16384
%else
ath_r0_stack: resb 8192
%endif
ath_r0_stack_top:
; Always keep Rust off Jemm's small monitor stack. F1 may run in a
; reflected real-mode receiver; never share it with receive polling.
pkt_r0_active: resd 1
alignb 16
pkt_r0_stack: resb 8192
pkt_r0_stack_top:
alignb 16
%ifdef FOREGROUND_AUTO_REVIEW
; #169 receive -> response transmit can exceed the old 8 KiB stack.
poll_r0_stack: resb 16384
%else
poll_r0_stack: resb 8192
%endif
poll_r0_stack_top:
%ifdef FOREGROUND_AUTO_REVIEW
; Isolate the automatic-review dispatcher from the older foreground
; stack. The ESP needed to return to Jemm is above the downward-growing
; stack. This adds headroom, not a proof of maximum stack use.
alignb 16
recover_r0_stack: resb 16384
recover_r0_stack_top:
recover_saved_esp: resd 1
%endif
section .text align=4
global ath_arena_bounds
ath_arena_bounds:
 mov eax,[esp+4]
 mov dword [eax],owned_arena
 mov eax,[esp+8]
 mov dword [eax],owned_arena_end
 ret
global ath_packet_stub_segment
ath_packet_stub_segment:
 mov eax,[stub_segment]
 ret
global ath_map
ath_map:
    push ebx
    push esi
    mov ebx, [esp + 12]
    mov esi, [esp + 16]
    or esi, esi
    jz .map_fail
    push dword 0
    push esi
    push dword PR_SYSTEM
    VMMCall VMM_PAGE_RESERVE
    add esp, 12
    cmp eax, 0xFFFFFFFF
    je .map_fail
    or eax, eax
    jz .map_fail
    push eax
    mov ecx, eax
    shr ecx, 12
    mov edx, ebx
    shr edx, 12
    push dword PC_MMIO_FLAGS
    push edx
    push esi
    push ecx
    VMMCall VMM_PAGE_COMMIT_PHYS
    add esp, 16
    or eax, eax
    pop eax
    jz .commit_fail
    pop esi
    pop ebx
    ret
.commit_fail:
    ; Release the reserved linear pages when PageCommitPhys failed.
    push dword 0
    push eax
    VMMCall VMM_PAGE_FREE
    add esp, 8
.map_fail:
    xor eax, eax
    pop esi
    pop ebx
    ret

global ath_vmm_version
ath_vmm_version:
    VMMCall 0
    ret

global ath_owned_pte
ath_owned_pte:
    ; Only callable by fixed, owned mapping diagnostic, not by DOS client.
    ; Verified upstream JLoad v5.87: FF800000 + (linear >> 10).
    ; Refuse any non-system, unaligned address or disabled paging.
    VMMCall 0
    cmp eax,0x00570005
    jne .bad
    mov eax,[esp+4]
    test eax,0xfff
    jnz .bad
    cmp eax,0xf8400000
    jb .bad
    cmp eax,0xff800000
    jae .bad
    mov edx,cr0
    test edx,0x80000000
    jz .bad
    shr eax,10
    mov eax,[eax+0xff800000]
    ret
.bad:
    mov eax,0xffffffff
    ret

global ath_unmap
ath_unmap:
    ; cdecl: PageFree takes the original linear base, flags=0.
    push dword 0
    push dword [esp + 8]
    VMMCall VMM_PAGE_FREE
    add esp, 8
    ret



global ath_ohci_cfg
ath_ohci_cfg:
    ; Fixed BDF 00:0C.00. Restore mechanism #1 address latch and flags.
    ; Only whitelisted configuration dword reads; never write CFC.
    mov eax,[esp+4]
    cmp eax,0
    je .ok
    cmp eax,4
    je .ok
    cmp eax,8
    je .ok
    cmp eax,0x10
    je .ok
    cmp eax,0x34
    je .ok
    cmp eax,0x40
    je .ok
    cmp eax,0x44
    jne .bad
.ok:
    pushfd
    cli
    push ebx
    push edx
    mov ebx,eax
    mov dx,0xcf8
    in eax,dx
    push eax
    mov eax,ebx
    or eax,0x80006000
    out dx,eax
    mov dx,0xcfc
    in eax,dx
    mov ebx,eax
    pop eax
    mov dx,0xcf8
    out dx,eax
    mov eax,ebx
    pop edx
    pop ebx
    popfd
    ret
.bad:
    mov eax,0xffffffff
    ret

global ath_cb_query,ath_cb_acquire,ath_cb_release,ath_cb_master
%macro CHECK_CB 0
 push edi
 xor edi,edi
 mov eax,0xFD09
 VMMCall 48
 pop edi
 test ecx,ecx
 jz cb_missing
 cmp dword [ecx+48],0
 je cb_missing
 cmp dword [ecx+52],5
 jb cb_missing
%endmacro
cb_missing:
 mov eax,0xffffffff
 ret
ath_cb_query:
 CHECK_CB
 times 2 push dword [esp+8]
 CBCall 1
 add esp,8
 ret
ath_cb_acquire:
 CHECK_CB
 push dword 0xFD0A
 push dword [esp+8]
 CBCall 2
 add esp,8
 ret
ath_cb_release:
 CHECK_CB
 push dword 0xFD0A
 push dword [esp+8]
 CBCall 3
 add esp,8
 ret
ath_cb_master:
 CHECK_CB
 push dword [esp+8]
 push dword 0xFD0A
 push dword [esp+12]
 CBCall 4
 add esp,12
 ret
control:
 clc
 ret
dispatch:
 pushfd
 cli
 cld
 VMMCall 13
 and dword [ebp+48],~1
 movzx eax,word [ebp+28]
 test eax,eax
 jz .ping
 cmp eax,0x0a
 je .probe
 cmp eax,0x0d
 je .stop
 cmp eax,0x0e
 je .query
 cmp eax,0x0f
 je .trace
 cmp eax,0x10
 je .map_trace
 cmp eax,0x11
 je .positive_control
 cmp eax,0x12
 je .localize
 cmp eax,0x20
 je .stub_info
 cmp eax,0x21
 je .stub_copy
 cmp eax,0x22
 je .install
 cmp eax,0x23
 je .remove
 cmp eax,0x24
 je .scan
 cmp eax,0x25
 je .connect
 cmp eax,0x26
 je .dma_policy
 cmp eax,0x27
 je .disconnect
 cmp eax,0x28
 je .connection_state
 cmp eax,0x29
 je .arena_check
 cmp eax,0x2a
 je .prepare_only
%ifdef PACKET_BENCH
 cmp eax,0x2c
 je .packet_state
 cmp eax,0x30
 je .packet_poll
%endif
%ifdef PACKET_TELEMETRY
 cmp eax,0x2d
 je .packet_diag
%endif
%ifdef RECONNECT_BENCH
 cmp eax,0x2e
 je .rejoin
%endif
%ifdef FOREGROUND_RECOVERY_REVIEW
 cmp eax,0x2f
 je .recover
%endif
 jmp .bad
.ping:
 mov word [ebp+28],1
 mov word [ebp+16],0xFD0A
 jmp .done
.probe:
 ; AX=0A, BX=slot. No external pointer.
 movzx eax,word [ebp+16]
 push eax
 call ath_probe
 add esp,4
 mov [ebp+28],eax
 jmp .done
.query:
 movzx eax,word [ebp+60]
 shl eax,4
 movzx edx,word [ebp]
 cmp edx,0xffd4
 ja .bad
 add eax,edx
 cmp eax,0x500
 jb .bad
 cmp eax,0x9ffd4
 ja .bad
 push eax
 call ath_query
 add esp,4
 mov [ebp+28],eax
 jmp .done
.trace:
 movzx eax,word [ebp+60]
 shl eax,4
 movzx edx,word [ebp]
 cmp edx,0xffd4
 ja .bad
 add eax,edx
 cmp eax,0x500
 jb .bad
 cmp eax,0x9ffd4
 ja .bad
 push eax
 call ath_trace
 add esp,4
 mov [ebp+28],eax
 jmp .done
.map_trace:
 movzx eax,word [ebp+60]
 shl eax,4
 movzx edx,word [ebp]
 cmp edx,0xfff0
 ja .bad
 add eax,edx
 cmp eax,0x500
 jb .bad
 cmp eax,0x9fff0
 ja .bad
 push eax
 call ath_map_trace
 add esp,4
 mov [ebp+28],eax
 jmp .done
.positive_control:
 movzx eax,word [ebp+60]
 shl eax,4
 movzx edx,word [ebp]
 cmp edx,0xffe0
 ja .bad
 add eax,edx
 cmp eax,0x500
 jb .bad
 cmp eax,0x9ffe0
 ja .bad
 push eax
 call ath_positive_control
 add esp,4
 mov [ebp+28],eax
 jmp .done
.localize:
 movzx eax,word [ebp+60]
 shl eax,4
 movzx edx,word [ebp]
 cmp edx,0xff80
 ja .bad
 add eax,edx
 cmp eax,0x500
 jb .bad
 cmp eax,0x9ff80
 ja .bad
 push eax
 call ath_localize
 add esp,4
 mov [ebp+28],eax
 jmp .done
.stub_info:
 mov word [ebp+CLIENT_EAX],stub_end-stub_start
 mov word [ebp+CLIENT_ECX],(stub_end-stub_start+15)/16
 jmp .done
.stub_copy:
 cmp dword [stub_segment],0
 jne .bad
 movzx eax,word [ebp+CLIENT_ES]
 cmp eax,0x50
 jb .bad
 cmp eax,0x9fe0
 ja .bad
 cmp word [ebp+CLIENT_EDI],0
 jne .bad
 cmp word [ebp+CLIENT_ECX],stub_end-stub_start
 jb .bad
 push eax
 call ath_stub_validate
 add esp,4
 ; Validate returns 1 for valid memory regardless of existing content.
 test eax,eax
 jz .bad
 movzx edi,word [ebp+CLIENT_ES]
 shl edi,4
 mov esi,stub_start
 mov ecx,stub_end-stub_start
 rep movsb
 mov word [ebp+CLIENT_EAX],stub_end-stub_start
 jmp .done
.install:
 call packet_install
 mov [ebp+CLIENT_EAX],eax
 jmp .done
.remove:
 call packet_remove
 mov [ebp+CLIENT_EAX],eax
 jmp .done
%ifdef PACKET_BENCH
.packet_state:
 call packet_owns_vector
 test eax,eax
 jz .packet_state_done
 call ath_packet_ready
.packet_state_done:
 mov [ebp+CLIENT_EAX],eax
 mov word [ebp+CLIENT_EBX],0x5758
 xor eax,eax
 in al,0xa1
 mov [ebp+CLIENT_ECX],eax
 jmp .done
.packet_poll:
 mov word [ebp+CLIENT_EBX],0x575A
 call packet_owns_vector
 test eax,eax
 jz .packet_poll_refuse
 call ath_packet_ready
 test eax,eax
 jz .packet_poll_refuse
 cmp dword [pkt_r0_active],0
 jne .packet_poll_busy
 cmp dword [net_in_upcall],0
 jne .packet_poll_busy
 call _net_drain_upcalls
 mov dword [ebp+CLIENT_EAX],0
 jmp .done
.packet_poll_busy:
 mov dword [ebp+CLIENT_EAX],2
 jmp .done
.packet_poll_refuse:
 mov dword [ebp+CLIENT_EAX],5
 jmp .done
%endif
%ifdef PACKET_TELEMETRY
.packet_diag:
 mov word [ebp+CLIENT_EBX],0x5759
 call packet_owns_vector
 test eax,eax
 jz .packet_diag_refuse
 call ath_packet_ready
 test eax,eax
 jz .packet_diag_refuse
 movzx eax,word [ebp+CLIENT_EDI]
 push eax
 movzx eax,word [ebp+CLIENT_ES]
 push eax
 call ath_dos_netdiag
 add esp,8
 mov [ebp+CLIENT_EAX],eax
 jmp .done
.packet_diag_refuse:
 mov dword [ebp+CLIENT_EAX],5
 jmp .done
%endif
.scan:
 movzx eax,word [ebp+CLIENT_EDI]
 push eax
 movzx eax,word [ebp+CLIENT_ES]
 push eax
 movzx eax,word [ebp+CLIENT_EBX]
 push eax
 call ath_dos_scan
 add esp,12
 mov [ebp+CLIENT_EAX],eax
 jmp .done
.connect:
 mov [ath_saved_esp],esp
 mov esp,ath_r0_stack_top
 movzx eax,word [ebp+CLIENT_EDI]
 push eax
 movzx eax,word [ebp+CLIENT_ES]
 push eax
 movzx eax,word [ebp+CLIENT_EBX]
 push eax
 call ath_dos_connect
 add esp,12
 mov [ebp+CLIENT_EAX],eax
 mov esp,[ath_saved_esp]
 jmp .done
.dma_policy:
 ; No caller buffer, port I/O, socket operation or DMA allocation.
 call ath_connect_policy
 mov [ebp+CLIENT_EAX],eax
 mov word [ebp+CLIENT_EBX],0x5746 ; response marker to the policy query
 jmp .done
.arena_check:
 call ath_arena_check
 mov [ebp+CLIENT_EAX],eax
 mov word [ebp+CLIENT_EBX],0x5741
 jmp .done
.prepare_only:
 mov [ath_saved_esp],esp
 mov esp,ath_r0_stack_top
 call ath_prepare_only
 mov esp,[ath_saved_esp]
 mov [ebp+CLIENT_EAX],eax
 mov word [ebp+CLIENT_EBX],0x5750
 jmp .done
.connection_state:
 call ath_connection_state
 mov [ebp+CLIENT_EAX],eax
 mov word [ebp+CLIENT_EBX],0x5753
 jmp .done
.disconnect:
 ; Keep INT 60h and its registrations installed. The Rust path hides the
 ; link before touching the card; callbacks may not already be in flight.
 mov eax,2
 cmp dword [net_in_upcall],0
 jne .disconnect_result
%ifdef RECONNECT_BENCH
 call packet_owns_vector
 test eax,eax
 jz .disconnect_no_vector
 call ath_packet_busy
 test eax,eax
 jnz .disconnect_busy
 mov [ath_saved_esp],esp
 mov esp,ath_r0_stack_top
 call ath_disconnect
 mov esp,[ath_saved_esp]
 jmp .disconnect_result
.disconnect_no_vector:
 mov eax,5
 jmp .disconnect_result
.disconnect_busy:
 mov eax,2
%else
 call ath_disconnect
%endif
.disconnect_result:
 mov [ebp+CLIENT_EAX],eax
 mov word [ebp+CLIENT_EBX],0x5744
 jmp .done
%ifdef RECONNECT_BENCH
.rejoin:
 ; Separate operation; first connection always uses the original .connect.
 cmp word [ebp+CLIENT_EBX],0
 jne .rejoin_refused
 cmp dword [net_in_upcall],0
 jne .rejoin_refused
 call packet_owns_vector
 test eax,eax
 jz .rejoin_refused
 mov [ath_saved_esp],esp
 mov esp,ath_r0_stack_top
 movzx eax,word [ebp+CLIENT_EDI]
 push eax
 movzx eax,word [ebp+CLIENT_ES]
 push eax
 call ath_dos_rejoin
 mov esp,[ath_saved_esp]
 mov [ebp+CLIENT_EAX],eax
 jmp .done
.rejoin_refused:
 mov dword [ebp+CLIENT_EAX],5
 jmp .done
%endif
%ifdef FOREGROUND_RECOVERY_REVIEW
.recover:
 ; Opt-in serialized foreground recovery only, with the existing vector.
%ifdef FOREGROUND_AUTO_REVIEW
 cmp word [ebp+CLIENT_EBX],4
%else
 cmp word [ebp+CLIENT_EBX],1
%endif
 jbe .recover_context
 cmp word [ebp+CLIENT_EBX],0x5257
 jne .recover_refused
.recover_context:
 cmp dword [net_in_upcall],0
 jne .recover_busy
 cmp dword [pkt_r0_active],0
 jne .recover_busy
 call packet_owns_vector
 test eax,eax
 jz .recover_vector_lost
%ifdef FOREGROUND_AUTO_REVIEW
 mov [recover_saved_esp],esp
 mov esp,recover_r0_stack_top
%else
 mov [ath_saved_esp],esp
 mov esp,ath_r0_stack_top
%endif
%ifdef FOREGROUND_AUTO_REVIEW
 cmp word [ebp+CLIENT_EBX],3
%else
 cmp word [ebp+CLIENT_EBX],1
%endif
 jbe .recover_generation
%ifdef FOREGROUND_AUTO_REVIEW
 sub esp,8               ; two dword arguments, aligned ESP before CALL
%endif
 movzx eax,word [ebp+CLIENT_EDI]
 push eax
 movzx eax,word [ebp+CLIENT_ES]
 push eax
%ifdef FOREGROUND_AUTO_REVIEW
 cmp word [ebp+CLIENT_EBX],4
 jne .recover_execute
 call ath_dos_recovery_profile
 jmp .recover_result
.recover_execute:
%endif
 call ath_dos_recover
%ifdef FOREGROUND_AUTO_REVIEW
.recover_result:
%endif
%ifdef FOREGROUND_AUTO_REVIEW
 mov esp,[recover_saved_esp]
%else
 mov esp,[ath_saved_esp]
%endif
 mov [ebp+CLIENT_EAX],eax
 jmp .done
.recover_generation:
%ifdef FOREGROUND_AUTO_REVIEW
 sub esp,12              ; one dword argument, aligned ESP before CALL
%endif
 movzx eax,word [ebp+CLIENT_EBX]
 push eax
 call ath_dos_recovery_generation  ; EDX:EAX = high:low
%ifdef FOREGROUND_AUTO_REVIEW
 mov esp,[recover_saved_esp]
%else
 mov esp,[ath_saved_esp]
%endif
 mov ecx,eax
 or ecx,edx
 jz .recover_refused
 mov [ebp+CLIENT_ECX],eax
 mov [ebp+CLIENT_EDX],edx
 mov dword [ebp+CLIENT_EAX],0
 jmp .done
.recover_busy:
 mov dword [ebp+CLIENT_EAX],2
 jmp .done
.recover_vector_lost:
%ifdef FOREGROUND_AUTO_REVIEW
 cmp word [ebp+CLIENT_EBX],0x5257
 jne .recover_refused
 mov dword [ebp+CLIENT_EAX],0xaa010005
 jmp .done
%endif
.recover_refused:
 mov dword [ebp+CLIENT_EAX],5
 jmp .done
%endif
.stop:
 call ath_image_retained
 test eax,eax
 jz .ordinary_stop
 mov eax,7
 jmp .stop_result
.ordinary_stop:
 call packet_remove
 test eax,eax
 jnz .stop_result
 call ath_shutdown
.stop_result:
 mov [ebp+28],eax
 jmp .done
.bad:
 or dword [ebp+48],1
 mov dword [ebp+28],0
.done:
 popfd
 ret
; Install only after connected, with a retained DOS stub. Claim and
; hook incrementally; failed rollback pins state for explicit retry.
%ifdef PACKET_BENCH
packet_owns_vector:
    mov eax,[stub_segment]
    test eax,eax
    jz .done
    shl eax,16
    cmp [0x180],eax
    jne .lost
    mov eax,1
    ret
.lost:
    xor eax,eax
.done:
    ret
%endif
packet_install:
    cmp dword [stub_segment],0
    jne .busy
    cmp dword [claim60],0
    jne .busy
    call ath_packet_ready
    test eax,eax
    jz .not_ready
    movzx eax,word [ebp+CLIENT_EBX]
    cmp eax,0x50
    jb .invalid
    cmp eax,0x9fe0
    ja .invalid
    push eax
    call ath_stub_validate
    add esp,4
    test eax,eax
    jz .invalid
    movzx eax,word [ebp+CLIENT_EBX]
    shl eax,4
    cmp dword [eax+3],0x20544B50
    jne .invalid
    cmp dword [eax+7],0x52565244
    jne .invalid
    mov dx,word [ebp+CLIENT_EBX]
    cmp [eax+0x0c],dx
    jne .invalid
    ; Snapshot incumbent vector, refuse an existing packet driver.
    mov eax,[0x180]
    mov [old_vector],eax
    mov edx,eax
    shr eax,16
    shl eax,4
    and edx,0xffff
    cmp edx,0xfff4
    ja .invalid
    add eax,edx
    cmp eax,0xffff4
    ja .invalid
    cmp dword [eax+3],0x20544B50
    jne .claim
    cmp dword [eax+7],0x52565244
    je .busy
.claim:
    push dword 0
    push dword 0x60
    push dword 5
    push dword 0xfd0a
    FRESCall 3
    add esp,16
    test eax,eax
    jnz .busy
    mov dword [claim60],1
    push dword 0
    push dword PKT_BRIDGE_VECTOR
    push dword 5
    push dword 0xfd0a
    FRESCall 3
    add esp,16
    test eax,eax
    jnz .rollback
    mov dword [claimf1],1
    mov eax,PKT_BRIDGE_VECTOR
    mov esi,_pkt_hookproc
    VMMCall VMM_HOOK_V86_INT_CHAIN
    jc .rollback
    mov dword [bridge_hooked],1
    mov eax,TIMER_VECTOR
    mov esi,timer_hook
    VMMCall VMM_HOOK_V86_INT_CHAIN
    jc .rollback
    mov dword [timer_hooked],1
    ; Polling-only (Fix iii-b): do not hook IRQ11_VECTOR so AR2413 never
    ; shares level-triggered IRQ 11 or reads MMIO on peer IRQ 11s; INT 1Ch
    ; timer_hook drains RX. Leave irq11_hooked at 0 so packet_remove skips it.
%ifdef PACKET_BENCH
    ; Do not publish over an incumbent that changed during admission.
    mov eax,[old_vector]
    cmp [0x180],eax
    jne .rollback
%endif
    movzx eax,word [ebp+CLIENT_EBX]
    mov [stub_segment],eax
    shl eax,16
    mov [0x180],eax
    push dword 1
    call ath_irq_enable
    add esp,4
    xor eax,eax
    ret
.rollback:
    call packet_remove
    test eax,eax
    jnz .retained
.busy:
    mov eax,2
    ret
.not_ready:
    mov eax,5
    ret
.invalid:
    mov eax,1
    ret
.retained:
    mov eax,7
    ret
packet_remove:
    cmp dword [net_in_upcall],0
    jne .fail
    call ath_packet_busy
    test eax,eax
    jnz .fail
    mov eax,[stub_segment]
    test eax,eax
    jz .irq11
    shl eax,16
    ; Refuse if another owner replaced our vector.
    cmp [0x180],eax
    jne .fail
    mov eax,[old_vector]
    mov [0x180],eax
    mov eax,[stub_segment]
    shl eax,4
    mov dword [eax],0x89550BB6
    mov dword [eax+4],0x064E83E5
    mov dword [eax+8],0x90CF5D01
    mov dword [stub_segment],0
.irq11:
    push dword 0
    call ath_irq_enable
    add esp,4
    cmp dword [irq11_hooked],0
    je .timer
    mov eax,IRQ11_VECTOR
    mov esi,_irq11_hookproc
    VMMCall VMM_UNHOOK_V86_INT_CHAIN
    jc .fail
    mov dword [irq11_hooked],0
.timer:
    cmp dword [timer_hooked],0
    je .bridge
    mov eax,TIMER_VECTOR
    mov esi,timer_hook
    VMMCall VMM_UNHOOK_V86_INT_CHAIN
    jc .fail
    mov dword [timer_hooked],0
.bridge:
    cmp dword [bridge_hooked],0
    je .f1
    mov eax,PKT_BRIDGE_VECTOR
    mov esi,_pkt_hookproc
    VMMCall VMM_UNHOOK_V86_INT_CHAIN
    jc .fail
    mov dword [bridge_hooked],0
.f1:
    cmp dword [claimf1],0
    je .v60
    push dword 0
    push dword PKT_BRIDGE_VECTOR
    push dword 5
    push dword 0xfd0a
    FRESCall 4
    add esp,16
    test eax,eax
    jnz .fail
    mov dword [claimf1],0
.v60:
    cmp dword [claim60],0
    je .done
    push dword 0
    push dword 0x60
    push dword 5
    push dword 0xfd0a
    FRESCall 4
    add esp,16
    test eax,eax
    jnz .fail
    mov dword [claim60],0
.done:
    xor eax,eax
    ret
.fail:
    mov eax,7
    ret
 dd _pkt_oldvec
_pkt_hookproc:
    cmp dword [stub_segment],0
    je .chain
    pushfd
    cli
    cld
    pushad
%ifdef PACKET_BENCH
    call packet_owns_vector
    test eax,eax
    jz .not_owner
%endif
    ; A public client may call from an RX callback, when Rust polling
    ; has already returned. Do not reset the F1 stack if F1 itself nests.
    cmp dword [pkt_r0_active],0
    jne .reentered
    mov dword [pkt_r0_active],1
    mov eax,esp
    mov esp,pkt_r0_stack_top
%ifdef FOREGROUND_AUTO_REVIEW
    sub esp,8       ; align Rust call; saved ESP stays just above arguments
%endif
    push eax
    push ebp
    call ath_packet_api
    add esp,4
    pop esp
    mov dword [pkt_r0_active],0
    jmp .handled
.reentered:
    and dword [ebp+20],0xffff00ff
    or dword [ebp+20],0x0d00
    or dword [ebp+CLIENT_EFLAGS],1
.handled:
    popad
    popfd
    clc
    ret
%ifdef PACKET_BENCH
.not_owner:
    popad
    popfd
%endif
.chain:
    stc
    ret
 dd irq11_oldvec
_irq11_hookproc:
    pushfd
    cli
    cld
    pushad
%ifdef PACKET_BENCH
    call packet_owns_vector
    test eax,eax
    jz .irq11_chain
%else
    cmp dword [stub_segment],0
    je .irq11_chain
%endif
    cmp dword [pkt_r0_active],0
    jne .irq11_chain
    mov eax,esp
    mov esp,poll_r0_stack_top
%ifdef FOREGROUND_AUTO_REVIEW
    sub esp,12       ; align Rust call; saved ESP stays just above arguments
%endif
    push eax
    call ath_irq_ack
    pop esp
    test eax,eax
    jz .irq11_chain
    call _net_drain_upcalls
    ; AR2413 owned and acknowledged this level-triggered PCI IRQ 11.
    mov al,0x20
    out 0xA0,al
    out 0x20,al
    popad
    popfd
    clc
    ret
.irq11_chain:
    popad
    popfd
    stc
    ret
 dd timer_oldvec
timer_hook:
    pushfd
    cli
    cld
    pushad
%ifdef PACKET_BENCH
    call packet_owns_vector
    test eax,eax
    jz .done
%else
    cmp dword [stub_segment],0
    je .done
%endif
    cmp dword [pkt_r0_active],0
    jne .done
    mov eax,esp
    mov esp,poll_r0_stack_top
%ifdef FOREGROUND_AUTO_REVIEW
    sub esp,12       ; align Rust call; saved ESP stays just above arguments
%endif
    push eax
    call ath_timer_tick
    pop esp
    call _net_drain_upcalls
.done:
    popad
    popfd
    stc
    ret

_net_drain_upcalls:
    cmp dword [net_in_upcall], 0
    jne .net_upcalls_reentered
    mov dword [net_in_upcall], 1
    mov dword [net_budget], 48
.net_upcall_loop:
    cmp dword [net_budget],0
    je .net_upcalls_done
    dec dword [net_budget]
    mov eax,esp
    mov esp,poll_r0_stack_top
%ifdef FOREGROUND_AUTO_REVIEW
    sub esp,8       ; align Rust call; saved ESP stays just above arguments
%endif
    push eax
    push net_upcall_buf
    call ath_upcall_next
    add esp,4
    pop esp
    or eax, eax
    jz .net_upcalls_done
    push esi
    push edi
    mov esi, ebp
    mov edi, net_saved_client
    mov ecx, 19
    rep movsd
    pop edi
    pop esi
    VMMCall VMM_BEGIN_NEST_EXEC
    and dword [ebp + CLIENT_EFLAGS], ~0x200 ; keep IF=0 across nested upcall
    cmp dword [net_upcall_buf + 4], 0
    jne .net_phase1
    mov dword [ebp + CLIENT_EAX], 0     ; phase 0: offer a buffer
    jmp .net_set_common
.net_phase1:
    mov dword [ebp + CLIENT_EAX], 1     ; phase 1: frame is in the buffer
    mov eax, [net_upcall_buf + 16]
    mov [ebp + CLIENT_DS], eax
    mov [ebp + CLIENT_ES], eax
    mov eax, [net_upcall_buf + 20]
    mov [ebp + CLIENT_ESI], eax
    mov [ebp + CLIENT_EDI], eax
.net_set_common:
    mov eax, [net_upcall_buf + 12]
    mov [ebp + CLIENT_EBX], eax
    mov eax, [net_upcall_buf + 8]
    mov [ebp + CLIENT_ECX], eax
    cmp dword [net_upcall_buf + 4], 0
    jne .net_nest_go
    mov eax, [net_upcall_buf]           ; phase 0: DS = receiver segment
    shr eax, 16
    mov [ebp + CLIENT_DS], eax
.net_nest_go:
    mov ecx, [net_upcall_buf]
    mov edx, ecx
    and edx, 0xFFFF                     ; offset
    shr ecx, 16                         ; segment
    VMMCall VMM_SIMULATE_FAR_CALL
    VMMCall VMM_RESUME_EXEC
    VMMCall VMM_END_NEST_EXEC
    cli
    cld
    cmp dword [net_upcall_buf + 4], 0
    jne .net_after
    mov eax, [ebp + CLIENT_ES]          ; phase 0 answer: offered buffer
    and eax, 0xFFFF
    mov [net_upcall_buf + 16], eax
    mov eax, [ebp + CLIENT_EDI]
    and eax, 0xFFFF
    mov [net_upcall_buf + 20], eax
.net_after:
    push esi
    push edi
    mov esi, net_saved_client
    mov edi, ebp
    mov ecx, 19
    rep movsd
    pop edi
    pop esi
    mov eax,esp
    mov esp,poll_r0_stack_top
%ifdef FOREGROUND_AUTO_REVIEW
    sub esp,8       ; align Rust call; saved ESP stays just above arguments
%endif
    push eax
    push net_upcall_buf
    call ath_upcall_after
    add esp,4
    pop esp
    jmp .net_upcall_loop
.net_upcalls_done:
    mov dword [net_in_upcall], 0
.net_upcalls_reentered:
    ret


global DllMain
DllMain:
 mov eax,[esp+8]
 pushfd
 cli
 push ebx
 push esi
 push edi
 push ebp
 cld
 cmp eax,1
 jne .detach
 xor edi,edi
 mov eax,0xFD01
 VMMCall 48
 test ecx,ecx
 jnz .fail
 xor edi,edi
 mov eax,0xFD09
 VMMCall 48
 test ecx,ecx
 jz .fail
 cmp dword [ecx+48],0
 je .fail
 cmp dword [ecx+52],5
 jb .fail
 CBCall 0
 cmp eax,0x10000
 jne .fail
 xor edi,edi
 mov eax,0xFD0B
 VMMCall 48
 test ecx,ecx
 jz .fail
 cmp dword [ecx+12],'FRES'
 jne .fail
 cmp dword [ecx+16],'    '
 jne .fail
 cmp dword [ecx+48],0
 je .fail
 cmp dword [ecx+52],5
 jb .fail
 FRESCall 0
 cmp eax,0x10000
 jne .fail
 push dword 0xFD0A
 FRESCall 1
 add esp,4
 test eax,eax
 jnz .fail
 jmp .ok
.detach:
 cmp eax,0
 jne .ok
 call ath_image_retained
 test eax,eax
 jnz .fail
 call packet_remove
 test eax,eax
 jnz .fail
 call ath_shutdown
 test eax,eax
 jnz .fail
 push dword 0xFD0A
 FRESCall 2
 add esp,4
 test eax,eax
 jnz .fail
.ok:
 mov eax,1
 jmp .return
.fail:
 xor eax,eax
.return:
 pop ebp
 pop edi
 pop esi
 pop ebx
 popfd
 ret 12
