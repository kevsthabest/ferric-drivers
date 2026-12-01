; =============================================================================
; VBEPAL.COM - VBE.JLM v1.3 palette / DAC silicon leg (ops 0x18-0x1B)
; =============================================================================
; Usage:
;   VBEPAL     Discover VBE.JLM (DDB 0xFD04), switch to an 800x600x8
;              indexed LFB mode (mode 0103h on the target), and
;              qualify the Phase 4 palette and DAC families (VBE
;              4F08 / 4F09 analogues) on real hardware:
;
;              - Paint eight colour bands plus a 64-step grey
;                gradient strip, then program the palette entries
;                they index: eight distinct colours (entries 1-8)
;                and the grey ramp (entries 16-79).
;              - SetDacFormat(8), then GetDacFormat: the write-back
;                is the verdict. The BIOS for this adapter declares
;                DAC switching unsupported and the provider's live
;                route documents its width selection as a no-op
;                with a 6-bit ceiling, so the expected silicon
;                answer is rc=0 with actual=6 - the palette route
;                proven, the DAC switch honestly reported as not
;                switchable. If hardware ever answers actual=8,
;                this leg fails loudly and the log carries the
;                evidence (dac8a=8): that would contradict the
;                documented route and needs a human decision, not
;                a quiet pass.
;              - The gradient strip is the visual counterpart: it
;                is painted once and never repainted, so any
;                banding change across the DAC attempt comes from
;                the palette path, not from new pixels.
;              - A sub-6 request (4) clamps to the 6-bit floor with
;                rc=0 and a truthful write-back of 6.
;              - Refusals: the SECONDARY palette bank is
;                UNSUPPORTED in both worlds; a first+count range
;                past entry 255 is INVALID_RECT on hardware,
;                UNSUPPORTED without a controller (the controller
;                check runs first); GetPaletteData is UNSUPPORTED
;                for the whole v1.3 minor - the family is set-only
;                by ruling, and this leg pins that.
;
; Why the verdict can be read from rcs and write-backs alone:
; palette contents cannot be read back through this ABI at all
; (that is what set-only means), so the leg's evidence is the
; rc ladder plus the DAC write-backs, with the operator's eyes
; as the palette route's pixel proof - the bands either show
; the programmed colours or they do not.
;
; Transport mirrors VBESURF: Ping/GetCaps in real mode, mode
; enumeration in real mode, then DPMI - the client maps the LFB
; itself to paint the indexed frame, and drives the provider
; through the 0301h simulated real-mode far call.
;
; Restore discipline: the palette entries this leg touched
; (1-79) are rewritten to a deterministic grey ramp and the DAC
; width is set back to 6 before ReleaseHw; the BIOS text-mode
; restore on exit re-establishes the text palette regardless,
; since palette contents are mode state, not machine state.
;
; Strictly 386 baseline, read-only storage, safe text-mode restore.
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
        ; 3. GetCaps (op 1): require rc=0 and ABI 1.3+ (this leg
        ; audits v1.3 ops; VBECORQ owns the pre-1.3 degrade audit).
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
        ; 4. Query VBE 2.0 controller info (INT 10h AX=4F00h); the
        ; total-memory field sizes the aperture SetLfb will map.
        mov di, vbe_info
        mov cx, 256
        xor ax, ax
        rep stosw
        mov dword [vbe_info], 0x32454256        ; 'VBE2'
        mov ax, 0x4F00
        mov di, vbe_info
        int 0x10
        cmp ax, 0x004F
        jne .no_mode
        cmp dword [vbe_info], 0x41534556        ; 'VESA'
        jne .no_mode
        movzx eax, word [vbe_info + 18]         ; TotalMemory, 64 KiB units
        shl eax, 16
        mov [aperture], eax

        ; Copy VideoModePtr list locally (up to 128 modes)
        mov ax, [vbe_info + 16]
        mov si, [vbe_info + 14]
        mov dx, ax
        or dx, si
        jz .no_mode
        push ds
        mov ds, ax
        mov di, mode_list
        xor cx, cx
.copy_modes:
        cmp cx, 128
        jae .copy_done
        lodsw
        cmp ax, 0xFFFF
        je .copy_done
        stosw
        inc cx
        jmp .copy_modes
.copy_done:
        pop ds
        mov [mode_count], cx

        ; Find 800x600x8 indexed with LFB support; the finder
        ; leaves mode_info holding the winning mode's block.
        call find_lfb_mode
        cmp word [sel_mode], 0
        jne .have_mode
.no_mode:
        mov si, msg_no_mode
        call print_str_rm
        mov ax, 0x4C03
        int 0x21

.have_mode:
        ; Geometry validation before any mapping or write: the
        ; visible frame must fit the aperture and the aperture
        ; must fit the ABI ceiling.
        movzx eax, word [sel_pitch]
        movzx edx, word [sel_h]
        mul edx
        mov [fb_size], eax
        movzx eax, word [sel_w]
        movzx edx, byte [sel_bpp]
        shr edx, 3
        imul eax, edx
        movzx edx, word [sel_pitch]
        cmp eax, edx
        ja .no_mode
        cmp dword [sel_phys], 0x100000
        jb .no_mode
        test dword [sel_phys], 0xFFF
        jnz .no_mode
        mov eax, [aperture]
        cmp eax, [fb_size]
        jb .no_mode
        cmp eax, 0x2000000
        ja .no_mode
        add eax, [sel_phys]
        jc .no_mode

        ; 5. Shrink our own COM memory block so DPMI private data works
        push cs
        pop es
        mov bx, prog_end
        add bx, 15
        shr bx, 4
        mov ah, 0x4A
        int 0x21
        jc .no_dpmi

        ; Detect DPMI host (INT 2Fh AX=1687h)
        mov ax, 0x1687
        int 0x2F
        test ax, ax
        jnz .no_dpmi
        test bl, 1                              ; 32-bit DPMI supported?
        jz .no_dpmi
        mov [dpmi_off], di
        mov [dpmi_seg], es
        mov [rm_cs], cs

        ; Allocate DPMI private data paragraphs if SI != 0
        test si, si
        jz .enter_dpmi
        mov bx, si
        mov ah, 0x48
        int 0x21
        jc .no_dpmi
        mov es, ax

.enter_dpmi:
        mov ax, 0x0001                          ; 32-bit protected mode client
        call far [dpmi_off]
        jc .no_dpmi

        ; =====================================================================
        ; Now in protected mode (16-bit code segment, DPMI selectors mapped
        ; to our COM segment; 32-bit operand overrides work cleanly).
        ; =====================================================================

        ; 6. Map the physical aperture via DPMI INT 31h AX=0800h
        mov eax, [sel_phys]
        mov cx, ax
        shr eax, 16
        mov bx, ax
        mov eax, [aperture]
        mov di, ax
        shr eax, 16
        mov si, ax
        mov ax, 0x0800
        int 0x31
        jc .pm_map_fail
        mov [lfb_lin + 0], cx
        mov [lfb_lin + 2], bx

        ; Allocate 1 LDT descriptor (INT 31h AX=0000h) for the LFB
        mov ax, 0x0000
        mov cx, 1
        int 0x31
        jc .pm_sel_fail
        mov [lfb_sel], ax

        ; Set selector base = lfb_lin (INT 31h AX=0007h)
        mov bx, [lfb_sel]
        mov dx, [lfb_lin + 0]
        mov cx, [lfb_lin + 2]
        mov ax, 0x0007
        int 0x31
        jc .pm_sel_fail

        ; Set 32-bit RW data access rights (INT 31h AX=0009h, CX=0xC0F3)
        mov bx, [lfb_sel]
        mov cx, 0xC0F3
        mov ax, 0x0009
        int 0x31
        jc .pm_sel_fail

        ; Set selector limit = aperture - 1 (page-granular if >= 1 MiB)
        mov eax, [aperture]
        dec eax
        or eax, 0x00000FFF
        mov dx, ax
        shr eax, 16
        mov cx, ax
        mov bx, [lfb_sel]
        mov ax, 0x0008
        int 0x31
        jc .pm_sel_fail

        ; 7. Switch to the VBE LFB mode via DPMI RM INT 10h (AX=4F02h)
        call clear_rmregs
        mov word [rm_eax], 0x4F02
        mov ax, [sel_mode]
        or ax, 0x4000                           ; bit 14 = Linear Framebuffer
        mov [rm_ebx], ax
        mov bx, 0x0010
        call dpmi_rm_int
        jc .pm_mode_fail
        cmp word [rm_eax], 0x004F
        jne .pm_mode_fail

        ; 8. Build VbeModeDesc and SetLfb (op 2) via the 0301h
        ; transport, with the whole aperture as lfb_size.
        mov ax, [sel_w]
        mov [mode_desc + 0], ax
        mov ax, [sel_h]
        mov [mode_desc + 2], ax
        movzx eax, word [sel_pitch]
        mov [mode_desc + 4], eax
        mov al, [sel_bpp]
        mov [mode_desc + 8], al
        mov al, [mode_info + 32]
        mov [mode_desc + 9], al
        mov al, [mode_info + 34]
        mov [mode_desc + 10], al
        mov al, [mode_info + 36]
        mov [mode_desc + 11], al
        mov eax, [sel_phys]
        mov [mode_desc + 12], eax
        mov eax, [aperture]
        mov [mode_desc + 16], eax
        mov ax, [sel_mode]
        or ax, 0x4000
        mov [mode_desc + 20], ax
        mov word [mode_desc + 22], 0
        mov ax, 2
        mov di, mode_desc
        call provider_call
        test ax, ax
        jnz .setlfb_fail
        mov byte [lfb_active], 1

        ; 9. GetCaps again: the family cap bits are configuration
        ; state, so read them from the configured snapshot.
        mov di, caps_buf
        mov ax, 0x0001
        call provider_call
        test ax, ax
        jnz .caps2_fail
        mov byte [trident], 0
        cmp word [caps_buf + 8], 0x1023
        jne .have_caps2
        mov byte [trident], 1
.have_caps2:
        test dword [caps_buf + 4], 0x1000       ; VBE_CAP_DAC_FORMAT = 1<<12
        jz .dac_cap_done
        mov byte [dac_cap], 1
.dac_cap_done:
        test dword [caps_buf + 4], 0x2000       ; VBE_CAP_PALETTE = 1<<13
        jz .pal_cap_done
        mov byte [pal_cap], 1
.pal_cap_done:

        ; 10. GetDacFormat (op 0x19) at mode start: the tracked
        ; reset width is 6 - the width resets at every mode set,
        ; so this is a fixed point of the design, not a hope.
        mov ax, 25
        mov di, dac_get_req
        call provider_call
        mov [dg0_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        mov eax, [dac_get_req + 0]
        mov [dg0_bits], eax
        mov eax, [dac_get_req + 4]
        mov [dg0_sw], eax
        mov ax, [dg0_rc]
        cmp byte [trident], 1
        jne .paint
        test ax, ax
        jnz .paint
        cmp dword [dg0_bits], 6
        je .paint
        inc word [fail_count]

.paint:
        ; 11. Paint the indexed frame: eight bands (indices 1-8)
        ; and the 64-step gradient strip (indices 16-79).
        call paint_bands

        ; 12. SetPaletteData (op 0x1A), entries 1-8: the distinct
        ; colours the bands must show.
        call build_bars_packet
        mov ax, 26
        mov di, pal_packet
        call provider_call
        mov [pal_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2

        ; 13. SetPaletteData, entries 16-79: the grey ramp the
        ; gradient strip indexes.
        call build_ramp_packet
        mov ax, 26
        mov di, pal_packet
        call provider_call
        mov [palg_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2

        ; 14. Hold ~3 s: bands and gradient in the reset 6-bit
        ; DAC state the mode started in.
        mov ax, 55
        call wait_ticks

        ; 15. SetDacFormat (op 0x18) asking for 8: the write-back
        ; is the arbitration (see header). On the documented live
        ; route the answer is rc=0, actual=6.
        mov dword [dac_set_req + 0], 8
        mov dword [dac_set_req + 4], 0
        mov ax, 24
        mov di, dac_set_req
        call provider_call
        mov [dac8_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        mov eax, [dac_set_req + 4]
        mov [dac8_act], eax
        mov ax, [dac8_rc]
        cmp byte [trident], 1
        jne .dg1
        test ax, ax
        jnz .dg1
        cmp dword [dac8_act], 6
        je .dg1
        inc word [fail_count]
.dg1:
        ; 16. GetDacFormat again: the tracked width must agree
        ; with the set's write-back, whichever way it landed.
        mov ax, 25
        mov di, dac_get_req
        call provider_call
        mov [dg1_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        mov eax, [dac_get_req + 0]
        mov [dg1_bits], eax
        mov eax, [dac_get_req + 4]
        mov [dg1_sw], eax
        mov ax, [dg1_rc]
        cmp byte [trident], 1
        jne .wait2
        test ax, ax
        jnz .wait2
        mov eax, [dac8_act]
        cmp eax, [dg1_bits]
        je .wait2
        inc word [fail_count]
.wait2:
        ; 17. Hold ~3 s: the same pixels under whatever the DAC
        ; attempt actually changed - the banding comparison.
        mov ax, 55
        call wait_ticks

        ; 18. Sub-6 request (4): clamps to the 6-bit floor with
        ; rc=0 and a truthful write-back.
        mov dword [dac_set_req + 0], 4
        mov dword [dac_set_req + 4], 0
        mov ax, 24
        mov di, dac_set_req
        call provider_call
        mov [dac4_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        mov eax, [dac_set_req + 4]
        mov [dac4_act], eax
        mov ax, [dac4_rc]
        cmp byte [trident], 1
        jne .negatives
        test ax, ax
        jnz .negatives
        cmp dword [dac4_act], 6
        je .negatives
        inc word [fail_count]

.negatives:
        ; 19. SECONDARY palette bank: refused UNSUPPORTED in both
        ; worlds (without a controller the controller check fires
        ; first, with one the bank check does - same code).
        mov word [pal_packet + 0], 0            ; first
        mov word [pal_packet + 2], 1            ; count
        mov dword [pal_packet + 4], 1           ; VBE_PAL_SECONDARY
        mov dword [pal_packet + 8], 4           ; payload_bytes
        mov dword [pal_packet + 12], 0          ; reserved
        mov dword [pal_packet + 16], 0xFF000000
        mov ax, 26
        mov di, pal_packet
        call provider_call
        mov [psec_rc], ax
        mov bx, 6
        mov cx, 6
        call expect2
        ; 20. Range violation: first 250 + count 16 runs past
        ; entry 255. INVALID_RECT (4) on hardware; without a
        ; controller the family's UNSUPPORTED (6) fires first.
        mov word [pal_packet + 0], 250
        mov word [pal_packet + 2], 16
        mov dword [pal_packet + 4], 0
        mov dword [pal_packet + 8], 64
        mov dword [pal_packet + 12], 0
        mov ax, 26
        mov di, pal_packet
        call provider_call
        mov [prng_rc], ax
        mov bx, 4
        mov cx, 6
        call expect2
        ; 21. GetPaletteData (op 0x1B): UNSUPPORTED for the whole
        ; v1.3 minor, in both worlds - the set-only ruling.
        mov ax, 27
        mov di, pal_get_req
        call provider_call
        mov [pget_rc], ax
        mov bx, 6
        mov cx, 6
        call expect2

.restore:
        ; 22. Restore: rewrite entries 1-79 as a deterministic
        ; grey ramp and set the DAC back to 6, before ReleaseHw.
        call build_restore_packet
        mov ax, 26
        mov di, pal_packet
        call provider_call
        mov [pres_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        mov dword [dac_set_req + 0], 6
        mov dword [dac_set_req + 4], 0
        mov ax, 24
        mov di, dac_set_req
        call provider_call
        mov [dres_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2

.release:
        ; 23. ReleaseHw (op 6) before the INT 10h text restore.
        cmp byte [lfb_active], 0
        je .restore_text
        mov ax, 6
        xor di, di
        call provider_call
        mov [rel_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2

.restore_text:
        ; 24. Restore 80x25 text mode (INT 10h AX=0003h) via DPMI RM int
        call clear_rmregs
        mov word [rm_eax], 0x0003
        mov bx, 0x0010
        call dpmi_rm_int

        ; Clean up LDT selector and physical mapping (verdict-neutral)
        mov bx, [lfb_sel]
        mov ax, 0x0001
        int 0x31
        mov cx, [lfb_lin + 0]
        mov bx, [lfb_lin + 2]
        mov ax, 0x0801
        int 0x31

        ; 25. Print the three summary lines and exit with the verdict
        mov di, out_buf
        mov si, msg_line1
        call append_str
        mov ax, [sel_mode]
        call append_hex16
        mov si, msg_l1_rs
        call append_str
        movzx ax, byte [mode_info + 32]
        call append_dec16
        mov si, msg_l1_backend
        call append_str
        movzx ax, byte [backend_byte]
        call append_dec16
        mov si, msg_l1_abi
        call append_str
        mov eax, [abi_version]
        call append_hex32
        mov si, msg_l1_aperture
        call append_str
        mov eax, [aperture]
        call append_dec32
        mov si, msg_l1_trident
        call append_str
        movzx ax, byte [trident]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line2
        call append_str
        movzx ax, byte [dac_cap]
        call append_dec16
        mov si, msg_l2_pcap
        call append_str
        movzx ax, byte [pal_cap]
        call append_dec16
        mov si, msg_l2_dg0
        call append_str
        mov ax, [dg0_rc]
        call append_dec16
        mov si, msg_l2_dg0b
        call append_str
        mov eax, [dg0_bits]
        call append_dec32
        mov si, msg_l2_dgsw
        call append_str
        mov eax, [dg0_sw]
        call append_dec32
        mov si, msg_l2_pal
        call append_str
        mov ax, [pal_rc]
        call append_dec16
        mov si, msg_l2_palg
        call append_str
        mov ax, [palg_rc]
        call append_dec16
        mov si, msg_l2_dac8
        call append_str
        mov ax, [dac8_rc]
        call append_dec16
        mov si, msg_l2_dac8a
        call append_str
        mov eax, [dac8_act]
        call append_dec32
        mov si, msg_l2_dg1
        call append_str
        mov ax, [dg1_rc]
        call append_dec16
        mov si, msg_l2_dg1b
        call append_str
        mov eax, [dg1_bits]
        call append_dec32
        mov si, msg_l2_dac4
        call append_str
        mov ax, [dac4_rc]
        call append_dec16
        mov si, msg_l2_dac4a
        call append_str
        mov eax, [dac4_act]
        call append_dec32
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line3
        call append_str
        mov ax, [psec_rc]
        call append_dec16
        mov si, msg_l3_prng
        call append_str
        mov ax, [prng_rc]
        call append_dec16
        mov si, msg_l3_pget
        call append_str
        mov ax, [pget_rc]
        call append_dec16
        mov si, msg_l3_pres
        call append_str
        mov ax, [pres_rc]
        call append_dec16
        mov si, msg_l3_dres
        call append_str
        mov ax, [dres_rc]
        call append_dec16
        mov si, msg_l3_rel
        call append_str
        mov ax, [rel_rc]
        call append_dec16
        mov si, msg_l_failures
        call append_str
        mov ax, [fail_count]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov ax, 0x4C01
        cmp word [fail_count], 0
        jne .exit
        mov ax, 0x4C00
.exit:
        int 0x21

.setlfb_fail:
        inc word [fail_count]
        jmp .restore_text
.caps2_fail:
        inc word [fail_count]
        jmp .release

.no_dpmi:
        mov si, msg_no_dpmi
        call print_str_rm
        mov ax, 0x4C03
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

.pm_map_fail:
        mov dx, msg_map_fail
        call print_str_pm
        mov ax, 0x4C05
        int 0x21
.pm_sel_fail:
        mov dx, msg_sel_fail
        call print_str_pm
        mov ax, 0x4C05
        int 0x21
.pm_mode_fail:
        mov dx, msg_mode_fail
        call print_str_pm
        mov ax, 0x4C05
        int 0x21

; --- Paint the indexed frame through the client's own LFB mapping ---
; Rows 0-599: eight horizontal bands, band k filled with palette
; index k+1. Rows 500-563 are then overwritten with the gradient
; strip: 256 pixels wide, index 16 + (x / 4), a 64-step ramp whose
; banding is the DAC section's visual evidence.
paint_bands:
        push es
        mov es, [lfb_sel]
        xor esi, esi                            ; y
.band_row:
        mov eax, esi
        movzx ecx, word [sel_pitch]
        mul ecx
        mov edi, eax
        mov eax, esi
        xor edx, edx
        mov ecx, 75
        div ecx                                 ; EAX = y / 75 = band
        inc eax                                 ; palette index 1..8
        movzx ecx, word [sel_w]
        a32 rep stosb
        inc esi
        cmp si, [sel_h]
        jb .band_row
        mov esi, 500                            ; gradient strip top
.grad_row:
        mov eax, esi
        movzx ecx, word [sel_pitch]
        mul ecx
        mov edi, eax
        xor ebx, ebx                            ; x
.grad_px:
        mov eax, ebx
        shr eax, 2
        add eax, 16
        mov [es:edi], al
        inc edi
        inc ebx
        cmp ebx, 256
        jb .grad_px
        inc esi
        cmp esi, 564
        jb .grad_row
        pop es
        ret

; --- Palette packet builders ---
; Header: first u16, count u16, flags u32, payload_bytes u32,
; reserved u32; then count 4-byte entries in spec order
; (Blue, Green, Red, alignment) - a 0xAARRGGBB dword in memory.
build_bars_packet:
        push es
        push ds
        pop es
        mov word [pal_packet + 0], 1
        mov word [pal_packet + 2], 8
        mov dword [pal_packet + 4], 0
        mov dword [pal_packet + 8], 32
        mov dword [pal_packet + 12], 0
        xor esi, esi
        mov si, bars_table
        xor edi, edi
        mov di, pal_packet + 16
        mov ecx, 8
        a32 rep movsd
        pop es
        ret

build_ramp_packet:
        push es
        push ds
        pop es
        mov word [pal_packet + 0], 16
        mov word [pal_packet + 2], 64
        mov dword [pal_packet + 4], 0
        mov dword [pal_packet + 8], 256
        mov dword [pal_packet + 12], 0
        xor edi, edi
        mov di, pal_packet + 16
        xor ebx, ebx                            ; entry index
.rp:
        mov eax, ebx
        shl eax, 2                              ; v = i * 4 (0..252)
        mov edx, eax
        shl edx, 8
        or eax, edx
        mov edx, eax
        shl edx, 8
        or eax, edx                             ; v | v<<8 | v<<16
        or eax, 0xFF000000
        a32 stosd
        inc ebx
        cmp ebx, 64
        jb .rp
        pop es
        ret

build_restore_packet:
        push es
        push ds
        pop es
        mov word [pal_packet + 0], 1
        mov word [pal_packet + 2], 79
        mov dword [pal_packet + 4], 0
        mov dword [pal_packet + 8], 316
        mov dword [pal_packet + 12], 0
        xor edi, edi
        mov di, pal_packet + 16
        mov ebx, 1                              ; entry index 1..79
.rs:
        lea eax, [ebx + ebx*2]                  ; v = (idx * 3) & 0xFF
        and eax, 0xFF
        mov edx, eax
        shl edx, 8
        or eax, edx
        mov edx, eax
        shl edx, 8
        or eax, edx
        or eax, 0xFF000000
        a32 stosd
        inc ebx
        cmp ebx, 80
        jb .rs
        pop es
        ret

; --- Real-mode helper: find the 800x600x8 indexed LFB mode ---
; The VBESURF finder shape with the depth test swapped: 8bpp
; indexed, no direct-colour field checks (an indexed mode has no
; red field to require). Captures the firmware offscreen fields
; like its sibling, though this leg does not use them.
find_lfb_mode:
        mov word [sel_mode], 0
        xor bx, bx
.fl_loop:
        cmp bx, [mode_count]
        jae .fl_done
        mov si, bx
        shl si, 1
        mov cx, [mode_list + si]
        push cx
        mov di, mode_info
        mov cx, 128
        xor ax, ax
        rep stosw
        pop cx
        mov ax, 0x4F01
        mov di, mode_info
        push bx
        push cx
        push ds
        push es
        int 0x10
        pop es
        pop ds
        pop cx
        pop bx
        cmp ax, 0x004F
        jne .fl_next
        mov ax, [mode_info + 0]
        and ax, 0x0091                          ; supported(0) + gfx(4) + LFB(7)
        cmp ax, 0x0091
        jne .fl_next
        cmp word [mode_info + 18], 800
        jne .fl_next
        cmp word [mode_info + 20], 600
        jne .fl_next
        cmp byte [mode_info + 25], 8
        jne .fl_next
        cmp dword [mode_info + 40], 0
        je .fl_next
        mov [sel_mode], cx
        mov ax, [mode_info + 18]
        mov [sel_w], ax
        mov ax, [mode_info + 20]
        mov [sel_h], ax
        mov al, [mode_info + 25]
        mov [sel_bpp], al
        mov ax, [mode_info + 16]
        mov [sel_pitch], ax
        mov eax, [mode_info + 40]
        mov [sel_phys], eax
        mov eax, [mode_info + 44]               ; OffScreenMemOffset
        mov [fw_offscreen], eax
        mov ax, [mode_info + 48]                ; OffScreenMemSize (KiB)
        mov [fw_off_kib], ax
        mov al, [mode_info + 29]                ; NumberOfImagePages (additional)
        mov [fw_pages_raw], al
        ret
.fl_next:
        inc bx
        jmp .fl_loop
.fl_done:
        ret

; --- Provider call via DPMI 0301h (VBEBENCH bench_provider pattern) ---
; AX=operation, DI=COM buffer offset. Returns AX=status or FFFFh on
; DPMI failure. Preserves other registers, including ES.
provider_call:
        pushad
        push es
        mov [prov_op], ax
        mov [prov_arg], di
        call clear_rmregs
        mov ax, [prov_op]
        mov [rm_eax], ax
        mov ax, [prov_arg]
        mov [rm_edi], ax
        mov ax, [rm_cs]
        mov [rm_es], ax
        mov [rm_ds], ax
        mov [rm_ss], ax
        mov word [rm_sp], rm_stack_top
        mov ax, [vbejlm_seg]
        mov [rm_cs_reg], ax
        mov ax, [vbejlm_off]
        mov [rm_ip], ax
        push ds
        pop es
        xor edi, edi
        mov di, rm_regs
        xor cx, cx
        xor bx, bx
        mov ax, 0x0301
        int 0x31
        jc .host_error
        mov ax, [rm_eax]
        jmp .save
.host_error:
        mov ax, 0xFFFF
.save:
        mov [prov_rc], ax
        pop es
        popad
        mov ax, [prov_rc]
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
        call clear_rmregs
        mov word [rm_eax], 0x0000
        mov bx, 0x001A
        call dpmi_rm_int
        movzx eax, word [rm_edx]
        mov edx, [rm_ecx]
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

; --- DPMI real-mode interrupt call helper (BX = int number) ---
clear_rmregs:
        push es
        push edi
        push ecx
        push ax
        push ds
        pop es
        xor edi, edi
        mov di, rm_regs
        mov cx, 25
        xor ax, ax
        rep stosw
        pop ax
        pop ecx
        pop edi
        pop es
        ret

dpmi_rm_int:
        push es
        push edi
        push ds
        pop es
        ; Supply our own 2 KiB real-mode stack so VBE BIOS INT 10h
        ; never overflows HDPMI32i's tiny default RMS stack.
        mov ax, [rm_cs]
        mov [rm_ss], ax
        mov word [rm_sp], rm_stack_top
        xor edi, edi
        mov di, rm_regs
        xor cx, cx
        mov ax, 0x0300
        int 0x31
        pop edi
        pop es
        ret

; Print '$'-terminated string at DX from PM via DPMI RM INT 21h AH=09h
print_str_pm:
        call clear_rmregs
        mov word [rm_eax], 0x0900
        mov [rm_edx], dx
        mov ax, [rm_cs]
        mov [rm_ds], ax
        mov bx, 0x0021
        call dpmi_rm_int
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
dac_cap:        db 0
pal_cap:        db 0
lfb_active:     db 0
abi_version:    dd 0
wt_start:       dd 0
dg0_bits:       dd 0
dg0_sw:         dd 0
dac8_act:       dd 0
dg1_bits:       dd 0
dg1_sw:         dd 0
dac4_act:       dd 0
; Result codes start at FFFFh so the log distinguishes "op not run"
; (skipped by a branch) from a genuine rc of 0.
dg0_rc:         dw 0xFFFF
pal_rc:         dw 0xFFFF
palg_rc:        dw 0xFFFF
dac8_rc:        dw 0xFFFF
dg1_rc:         dw 0xFFFF
dac4_rc:        dw 0xFFFF
psec_rc:        dw 0xFFFF
prng_rc:        dw 0xFFFF
pget_rc:        dw 0xFFFF
pres_rc:        dw 0xFFFF
dres_rc:        dw 0xFFFF
rel_rc:         dw 0xFFFF
fail_count:     dw 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
dac_set_req:    times 8 db 0
dac_get_req:    times 8 db 0
pal_get_req:    times 8 db 0
pal_packet:     times 332 db 0                  ; 16-byte header + 316 payload

; The eight bar colours as 0xAARRGGBB dwords: red, green, blue,
; yellow, cyan, magenta, white, orange.
bars_table:
        dd 0xFFFF0000
        dd 0xFF00FF00
        dd 0xFF0000FF
        dd 0xFFFFFF00
        dd 0xFF00FFFF
        dd 0xFFFF00FF
        dd 0xFFFFFFFF
        dd 0xFFFF8000

mode_count:     dw 0
sel_mode:       dw 0
sel_w:          dw 0
sel_h:          dw 0
sel_bpp:        db 0
sel_pitch:      dw 0
sel_phys:       dd 0
fb_size:        dd 0
aperture:       dd 0
fw_offscreen:   dd 0
fw_off_kib:     dw 0
fw_pages_raw:   db 0

dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0
lfb_lin:        dd 0
lfb_sel:        dw 0

msg_no_provider: db 'VBEPAL: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBEPAL: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBEPAL: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBEPAL: unsupported ABI version (need 1.3+)', 13, 10, '$'
msg_no_mode:    db 'VBEPAL: no 800x600x8 indexed LFB mode', 13, 10, '$'
msg_no_dpmi:    db 'VBEPAL: no 32-bit DPMI host', 13, 10, '$'
msg_map_fail:   db 'VBEPAL: LFB physical mapping failed', 13, 10, '$'
msg_sel_fail:   db 'VBEPAL: LFB selector setup failed', 13, 10, '$'
msg_mode_fail:  db 'VBEPAL: VBE mode switch failed', 13, 10, '$'
msg_line1:      db 'VBEPAL mode=$'
msg_l1_rs:      db ' red_shift=$'
msg_l1_backend: db ' backend=$'
msg_l1_abi:     db ' abi=$'
msg_l1_aperture: db ' aperture=$'
msg_l1_trident: db ' trident=$'
msg_line2:      db 'VBEPAL dcap=$'
msg_l2_pcap:    db ' pcap=$'
msg_l2_dg0:     db ' dg0=$'
msg_l2_dg0b:    db ' dg0b=$'
msg_l2_dgsw:    db ' dgsw=$'
msg_l2_pal:     db ' pal=$'
msg_l2_palg:    db ' palg=$'
msg_l2_dac8:    db ' dac8=$'
msg_l2_dac8a:   db ' dac8a=$'
msg_l2_dg1:     db ' dg1=$'
msg_l2_dg1b:    db ' dg1b=$'
msg_l2_dac4:    db ' dac4=$'
msg_l2_dac4a:   db ' dac4a=$'
msg_line3:      db 'VBEPAL psec=$'
msg_l3_prng:    db ' prng=$'
msg_l3_pget:    db ' pget=$'
msg_l3_pres:    db ' pres=$'
msg_l3_dres:    db ' dres=$'
msg_l3_rel:     db ' rel=$'
msg_l_failures: db ' failures=$'
msg_crlf:       db 13, 10, '$'

; DPMI Real-Mode Call Structure (50 bytes)
        align 4
rm_regs:
rm_edi:         dd 0
rm_esi:         dd 0
rm_ebp:         dd 0
rm_res:         dd 0
rm_ebx:         dd 0
rm_edx:         dd 0
rm_ecx:         dd 0
rm_eax:         dd 0
rm_flags:       dw 0
rm_es:          dw 0
rm_ds:          dw 0
rm_fs:          dw 0
rm_gs:          dw 0
rm_ip:          dw 0
rm_cs_reg:      dw 0
rm_sp:          dw 0
rm_ss:          dw 0

out_buf:        times 256 db 0

        align 16
vbe_info:       times 512 db 0
mode_info:      times 256 db 0
mode_list:      times 128 dw 0
        align 16
stack_base:     times 2048 db 0
stack_top:
        align 16
rm_stack_base:  times 2048 db 0
rm_stack_top:
prog_end:
