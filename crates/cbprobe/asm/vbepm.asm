; =============================================================================
; VBEPM.COM - VBE.JLM v1.3 power-management silicon leg (ops 0x1E/0x1F)
; =============================================================================
; Usage:
;   VBEPM      Discover VBE.JLM (DDB 0xFD04) and qualify the Phase 4
;              power family (VBE 4F10 analogue) on real hardware.
;              Real mode only: the power ops act on the probed
;              controller, not on an active mode, so this leg runs
;              in any boot profile that can JLOAD the provider - no
;              DPMI, no mode switch, nothing to restore but the power
;              state itself.
;
; Why this leg is mask-driven: the provider's supported-state mask
; is the contract. In the shipped build no power route is proven,
; the mask reads 0, and the correct leg behaviour is to log that
; mask as the verdict and attempt nothing - a client that cycled
; states the provider never advertised would be testing its own
; optimism, not the route. In a qualification build (the family's
; route-proof flag on) the mask advertises the states the route
; claims, and this client cycles exactly those, returning to On
; between states and unconditionally at the end.
;
; The only state changes attempted without advertisement are the
; two refusal probes, and they are safe by construction: an
; undefined state value and a defined-but-unadvertised state are
; both refused by the provider's validation before any register
; is touched, so they can never blank the display.
;
; The caps cross-check matters as much as the mask: the power cap
; bit (bit 14) is set exactly when the route-proof flag is on, so
; bit and mask must agree - bit set with an empty mask, or states
; advertised with the bit clear, would mean caps and ops are
; telling different stories about the same route.
;
; Restore discipline: every advertised-state excursion returns to
; On with its own pause, and the final SetPowerState(On) runs even
; if an earlier step failed, so the machine is never left in a
; reduced state by a half-failed leg.
;
; Strictly 386 baseline, read-only storage.
; =============================================================================

cpu 386
bits 16
org 0x0100

start:
        push cs
        pop ds
        push cs
        pop es
        ; Set stack inside our own COM image BEFORE shrinking via AH=4Ah!
        mov sp, stack_top
        cld

        ; 1. Discover VBE.JLM via INT 2Fh AX=1684h BX=0xFD04
        xor di, di
        mov es, di
        mov ax, 0x1684
        mov bx, 0xFD04
        int 0x2F
        mov [vbejlm_off], di
        mov ax, es
        mov [vbejlm_seg], ax
        push cs
        pop es
        or ax, di
        jnz .have_provider
        mov si, msg_no_provider
        call print_str_rm
        mov ax, 0x4C01
        int 0x21

.have_provider:
        ; 2. Ping (op 0): require AX=1, BX=0xFD04
        mov ax, 0x0000
        call far [vbejlm_off]
        push cs
        pop es
        cmp ax, 1
        jne .ping_fail
        cmp bx, 0xFD04
        jne .ping_fail
        jmp .ping_ok
.ping_fail:
        mov si, msg_ping_fail
        call print_str_rm
        mov ax, 0x4C02
        int 0x21
.ping_ok:
        ; 3. GetCaps (op 1): require rc=0 and a 1.x ABI. This leg
        ; audits v1.3 ops, so anything below 1.3 is a clean refusal,
        ; not a degrade run - VBECORQ owns the compatibility audit.
        mov di, caps_buf
        mov ax, 0x0001
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .caps_fail
        mov eax, [caps_buf]
        mov [abi_version], eax
        cmp eax, 0x00010003
        jb .abi_fail
        cmp eax, 0x00020000
        jae .abi_fail
        mov al, [caps_buf + 13]
        mov [backend_byte], al
        cmp word [caps_buf + 8], 0x1023         ; Trident vendor id
        jne .caps_ok
        mov byte [trident], 1
.caps_ok:
        test dword [caps_buf + 4], 0x4000       ; VBE_CAP_POWER = 1<<14
        jz .have_caps
        mov byte [power_cap], 1
.have_caps:
        ; 4. GetPowerState (op 0x1F): the verdict this leg is built
        ; around. Without a probed Trident the family answers
        ; NOT_CONFIGURED (2) and writes nothing, so the mask field
        ; stays at its zeroed initial value either way.
        mov ax, 31
        mov di, pm_get_req
        call rm_provider_call
        mov [pmget_rc], ax
        mov bx, 0
        mov cx, 2
        call expect2
        mov eax, [pm_get_req + 0]
        mov [pm_mask], eax
        mov eax, [pm_get_req + 4]
        mov [pm_current], eax
        mov eax, [pm_get_req + 8]
        mov [pm_version], eax
        cmp byte [trident], 1
        jne .mask_verdict
        test word [pmget_rc], 0xFFFF
        jnz .mask_verdict
        ; On a probed controller the get must also be truthful:
        ; the VBE/PM version is a constant of the ABI, and the cap
        ; bit and the mask are two views of the same proof flag,
        ; so they must agree about whether any state is advertised.
        cmp dword [pm_version], 0x10            ; VBE_PM_VERSION
        je .agree
        inc word [fail_count]
.agree:
        cmp byte [power_cap], 1
        je .cap_on
        cmp dword [pm_mask], 0
        je .mask_verdict
        inc word [fail_count]                   ; states advertised, bit clear
        jmp .mask_verdict
.cap_on:
        cmp dword [pm_mask], 0
        jne .mask_verdict
        inc word [fail_count]                   ; bit set, mask empty

.mask_verdict:
        ; 5. Mask 0 is a complete verdict (shipped build, or no
        ; controller): log it and attempt nothing.
        cmp dword [pm_mask], 0
        je .report

        ; 6. Refusal probes (see header: refused before any
        ; register write, so they cannot change the state).
        ; Undefined state value 3 -> INVALID_RECT (4).
        mov dword [pm_set_req + 0], 3
        mov dword [pm_set_req + 4], 0
        mov ax, 30
        mov di, pm_set_req
        call rm_provider_call
        mov [pmund_rc], ax
        cmp ax, 4
        je .red_probe
        inc word [fail_count]
.red_probe:
        ; Reduced-on (8) is a defined state the reference route
        ; never advertises; if this mask ever does advertise it,
        ; the state loop below owns it and there is no refusal to
        ; probe. Otherwise it must answer UNSUPPORTED (6).
        test dword [pm_mask], 8
        jnz .states
        mov dword [pm_set_req + 0], 8
        mov dword [pm_set_req + 4], 0
        mov ax, 30
        mov di, pm_set_req
        call rm_provider_call
        mov [pmred_rc], ax
        cmp ax, 6
        je .states
        inc word [fail_count]

.states:
        ; 7. Cycle exactly the advertised states among standby (1),
        ; suspend (2), off (4), reduced-on (8): set, ~3 s for the
        ; operator to see the display react, back to On, ~2 s.
        mov dword [cur_state], 1
        mov word [cur_slot], pmst1_rc
        mov word [cur_onslot], on1_rc
        call try_state
        mov dword [cur_state], 2
        mov word [cur_slot], pmst2_rc
        mov word [cur_onslot], on2_rc
        call try_state
        mov dword [cur_state], 4
        mov word [cur_slot], pmst4_rc
        mov word [cur_onslot], on4_rc
        call try_state
        mov dword [cur_state], 8
        mov word [cur_slot], pmst8_rc
        mov word [cur_onslot], on8_rc
        call try_state

        ; 8. Final unconditional return to On, then verify the
        ; tracked state really is On - the leg leaves the machine
        ; as it found it, or says so in the failure count.
        mov dword [pm_set_req + 0], 0
        mov dword [pm_set_req + 4], 0
        mov ax, 30
        mov di, pm_set_req
        call rm_provider_call
        mov [onf_rc], ax
        test ax, ax
        jz .verify
        inc word [fail_count]
.verify:
        mov ax, 31
        mov di, pm_get_req
        call rm_provider_call
        mov [get2_rc], ax
        test ax, ax
        jnz .get2_bad
        mov eax, [pm_get_req + 4]
        mov [pm_cur2], eax
        test eax, eax
        jz .report
.get2_bad:
        inc word [fail_count]

.report:
        ; 9. Print the three summary lines and exit with the verdict
        mov di, out_buf
        mov si, msg_line1
        call append_str
        mov eax, [abi_version]
        call append_hex32
        mov si, msg_l1_trident
        call append_str
        movzx ax, byte [trident]
        call append_dec16
        mov si, msg_l1_backend
        call append_str
        movzx ax, byte [backend_byte]
        call append_dec16
        mov si, msg_l1_pcap
        call append_str
        movzx ax, byte [power_cap]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov si, out_buf
        call print_str_rm

        mov di, out_buf
        mov si, msg_line2
        call append_str
        mov ax, [pmget_rc]
        call append_dec16
        mov si, msg_l2_mask
        call append_str
        mov eax, [pm_mask]
        call append_dec32
        mov si, msg_l2_current
        call append_str
        mov eax, [pm_current]
        call append_dec32
        mov si, msg_l2_pmver
        call append_str
        mov eax, [pm_version]
        call append_dec32
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov si, out_buf
        call print_str_rm

        mov di, out_buf
        mov si, msg_line3
        call append_str
        mov ax, [pmund_rc]
        call append_dec16
        mov si, msg_l3_pmred
        call append_str
        mov ax, [pmred_rc]
        call append_dec16
        mov si, msg_l3_st1
        call append_str
        mov ax, [pmst1_rc]
        call append_dec16
        mov si, msg_l3_on1
        call append_str
        mov ax, [on1_rc]
        call append_dec16
        mov si, msg_l3_st2
        call append_str
        mov ax, [pmst2_rc]
        call append_dec16
        mov si, msg_l3_on2
        call append_str
        mov ax, [on2_rc]
        call append_dec16
        mov si, msg_l3_st4
        call append_str
        mov ax, [pmst4_rc]
        call append_dec16
        mov si, msg_l3_on4
        call append_str
        mov ax, [on4_rc]
        call append_dec16
        mov si, msg_l3_st8
        call append_str
        mov ax, [pmst8_rc]
        call append_dec16
        mov si, msg_l3_on8
        call append_str
        mov ax, [on8_rc]
        call append_dec16
        mov si, msg_l3_onf
        call append_str
        mov ax, [onf_rc]
        call append_dec16
        mov si, msg_l3_get2
        call append_str
        mov ax, [get2_rc]
        call append_dec16
        mov si, msg_l3_cur2
        call append_str
        mov eax, [pm_cur2]
        call append_dec32
        mov si, msg_l_failures
        call append_str
        mov ax, [fail_count]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov si, out_buf
        call print_str_rm

        mov ax, 0x4C01
        cmp word [fail_count], 0
        jne .exit
        mov ax, 0x4C00
.exit:
        int 0x21

.caps_fail:
        mov si, msg_caps_fail
        call print_str_rm
        mov ax, 0x4C02
        int 0x21
.abi_fail:
        mov si, msg_abi_fail
        call print_str_rm
        mov ax, 0x4C02
        int 0x21

; --- One advertised-state excursion ---
; [cur_state] is the state value, [cur_slot] / [cur_onslot] the
; offsets of the rc words for the set and the return to On.
; Unadvertised states are skipped silently (their rc words stay at
; the FFFFh "not run" sentinel). A failed set still returns to On:
; the restore is not conditional on the excursion having worked.
try_state:
        mov eax, [cur_state]
        test [pm_mask], eax
        jz .done
        mov [pm_set_req + 0], eax
        mov dword [pm_set_req + 4], 0
        mov ax, 30
        mov di, pm_set_req
        call rm_provider_call
        mov bx, [cur_slot]
        mov [bx], ax
        test ax, ax
        jz .pause
        inc word [fail_count]
        jmp .back_on
.pause:
        mov ax, 55                              ; ~3 s at 18.2 Hz
        call wait_ticks
.back_on:
        mov dword [pm_set_req + 0], 0           ; VBE_PM_ON
        mov dword [pm_set_req + 4], 0
        mov ax, 30
        mov di, pm_set_req
        call rm_provider_call
        mov bx, [cur_onslot]
        mov [bx], ax
        test ax, ax
        jz .pause2
        inc word [fail_count]
        ret
.pause2:
        mov ax, 36                              ; ~2 s
        call wait_ticks
.done:
        ret

; --- Real-mode provider call ---
; AX=operation, DI=COM buffer offset. Returns AX=status. The far
; call returns with ES pointing at the provider, so restore ours.
rm_provider_call:
        mov [prov_op], ax
        mov [prov_arg], di
        mov ax, [prov_op]
        mov di, [prov_arg]
        call far [vbejlm_off]
        push cs
        pop es
        ret

; --- Branch expectation check ---
; AX=actual rc, BX=expected on a probed Trident, CX=expected without
; one. A mismatch is a client failure; the rc itself is preserved.
expect2:
        cmp byte [trident], 1
        je .t
        cmp ax, cx
        je .ok
        inc word [fail_count]
        ret
.t:
        cmp ax, bx
        je .ok
        inc word [fail_count]
.ok:
        ret

; --- BIOS tick helpers for the visible pauses ---
; read_ticks returns EAX = INT 1Ah AH=00h tick count (CX:DX combined).
read_ticks:
        mov ah, 0x00
        int 0x1A
        movzx eax, dx
        movzx edx, cx
        shl edx, 16
        or eax, edx
        ret

; wait_ticks waits AX ticks (~18.2 per second). The unsigned elapsed
; subtraction absorbs the midnight wrap for these short pauses.
wait_ticks:
        pushad
        movzx ebx, ax
        call read_ticks
        mov [wt_start], eax
.w_loop:
        call read_ticks
        sub eax, [wt_start]
        cmp eax, ebx
        jb .w_loop
        popad
        ret

print_str_rm:
        push ax
        push dx
        mov dx, si
        mov ah, 0x09
        int 0x21
        pop dx
        pop ax
        ret

; --- String formatting helpers writing to [DI] ---
append_ch:
        mov [di], al
        inc di
        ret

append_str:
        push ax
.as_loop:
        lodsb
        cmp al, '$'
        je .as_done
        mov [di], al
        inc di
        jmp .as_loop
.as_done:
        pop ax
        ret

append_dec16:
        push ax
        push bx
        push cx
        push dx
        xor cx, cx
        mov bx, 10
.d16:
        xor dx, dx
        div bx
        push dx
        inc cx
        test ax, ax
        jnz .d16
.o16:
        pop dx
        add dl, '0'
        mov al, dl
        call append_ch
        loop .o16
        pop dx
        pop cx
        pop bx
        pop ax
        ret

append_dec32:
        push eax
        push ebx
        push ecx
        push edx
        xor ecx, ecx
        mov ebx, 10
.d32:
        xor edx, edx
        div ebx
        push dx
        inc ecx
        test eax, eax
        jnz .d32
.o32:
        pop dx
        add dl, '0'
        mov al, dl
        call append_ch
        loop .o32
        pop edx
        pop ecx
        pop ebx
        pop eax
        ret

append_hex16:
        push ax
        push bx
        mov bx, ax
        mov al, bh
        call append_hex8
        mov al, bl
        call append_hex8
        pop bx
        pop ax
        ret

append_hex32:
        push eax
        push ebx
        mov ebx, eax
        shr eax, 16
        call append_hex16
        mov ax, bx
        call append_hex16
        pop ebx
        pop eax
        ret

append_hex8:
        push ax
        push bx
        mov bx, ax
        shr al, 4
        call append_hex_digit
        mov al, bl
        call append_hex_digit
        pop bx
        pop ax
        ret

append_hex_digit:
        and al, 0x0F
        cmp al, 10
        jb .num
        add al, 'A' - 10
        jmp .emit
.num:
        add al, '0'
.emit:
        call append_ch
        ret

; --- Data ---
vbejlm_off:     dw 0
vbejlm_seg:     dw 0
backend_byte:   db 0
trident:        db 0
power_cap:      db 0
abi_version:    dd 0
pm_mask:        dd 0
pm_current:     dd 0
pm_version:     dd 0
pm_cur2:        dd 0
cur_state:      dd 0
cur_slot:       dw 0
cur_onslot:     dw 0
wt_start:       dd 0
; Result codes start at FFFFh so the log distinguishes "op not run"
; (skipped by a branch) from a genuine rc of 0.
pmget_rc:       dw 0xFFFF
pmund_rc:       dw 0xFFFF
pmred_rc:       dw 0xFFFF
pmst1_rc:       dw 0xFFFF
on1_rc:         dw 0xFFFF
pmst2_rc:       dw 0xFFFF
on2_rc:         dw 0xFFFF
pmst4_rc:       dw 0xFFFF
on4_rc:         dw 0xFFFF
pmst8_rc:       dw 0xFFFF
on8_rc:         dw 0xFFFF
onf_rc:         dw 0xFFFF
get2_rc:        dw 0xFFFF
fail_count:     dw 0
prov_op:        dw 0
prov_arg:       dw 0
caps_buf:       times 40 db 0
pm_set_req:     times 8 db 0
pm_get_req:     times 12 db 0

msg_no_provider: db 'VBEPM: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBEPM: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBEPM: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBEPM: unsupported ABI version (need 1.3+)', 13, 10, '$'
msg_line1:      db 'VBEPM abi=$'
msg_l1_trident: db ' trident=$'
msg_l1_backend: db ' backend=$'
msg_l1_pcap:    db ' pcap=$'
msg_line2:      db 'VBEPM pmget=$'
msg_l2_mask:    db ' mask=$'
msg_l2_current: db ' current=$'
msg_l2_pmver:   db ' pmver=$'
msg_line3:      db 'VBEPM pmund=$'
msg_l3_pmred:   db ' pmred=$'
msg_l3_st1:     db ' st1=$'
msg_l3_on1:     db ' on1=$'
msg_l3_st2:     db ' st2=$'
msg_l3_on2:     db ' on2=$'
msg_l3_st4:     db ' st4=$'
msg_l3_on4:     db ' on4=$'
msg_l3_st8:     db ' st8=$'
msg_l3_on8:     db ' on8=$'
msg_l3_onf:     db ' onf=$'
msg_l3_get2:    db ' get2=$'
msg_l3_cur2:    db ' cur2=$'
msg_l_failures: db ' failures=$'
msg_crlf:       db 13, 10, '$'

out_buf:        times 256 db 0

        align 16
stack_base:     times 2048 db 0
stack_top:
prog_end:
