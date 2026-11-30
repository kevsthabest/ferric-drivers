; =============================================================================
; VBECORQ.COM - VBE.JLM v1.3 core ops (0x14-0x1F) audit client
; =============================================================================
; Usage:
;   VBECORQ    Discover VBE.JLM (DDB 0xFD04) and audit the Phase 4
;              core ops. Two paths, chosen by the provider's ABI:
;
;              ABI 1.3+: switch to 800x600x16 RGB565 LFB, SetLfb with
;              the full aperture, ConfigureArena with the derived
;              region (as VBESURF), then drive ops 0x14-0x1F through
;              the JLM dispatch surface with per-branch expectations:
;              on a probed Trident the register families answer for
;              real; without one (QEMU) they refuse UNSUPPORTED, the
;              power family refuses NOT_CONFIGURED, and the two
;              chip-independent verdicts (WindowControl's deliberate
;              INVALID_MODE, GetPaletteData's UNSUPPORTED) hold in
;              both worlds. Real power state changes are NOT
;              exercised - only the get, the refusals, and the ON
;              no-op - because the attended VBEPM silicon leg owns
;              state changes; a client that could blank the display
;              has no business doing it unattended.
;
;              ABI below 1.3 (degrade path): the v1.3 opcodes do not
;              exist, so each of ops 20-31 is called once in real
;              mode with a zeroed request block and must answer
;              UNSUPPORTED (6) from the dispatcher's unknown-opcode
;              path - the refusal the v1.3 smoke pins against the
;              gate-built v1.2 JLM. No mode work happens on this path.
;
; Why this exists: the Phase 4 ops were proven at host level against
; a port-level model of the register file, but no client had driven
; them through the dispatch surface, and their silicon legs
; (VBESTART / VBESCAN / VBEPAL / VBEPM) each need a client whose
; expectations are already settled. This client is that harness; on
; silicon it is also the first end-to-end evidence for the
; legacy-port access route in the live, GE-enabled state.
;
; Mode selection requires RedFieldPosition=11 (RGB565): an x16 mode
; whose red field sits at 10 is RGB555, which the driver keeps
; software-only by design (the VBESCRL lesson).
;
; Transport mirrors VBESURF/VBECURQ: Ping/GetCaps in real mode via
; direct far calls, everything after the DPMI transition through
; the 0301h simulated real-mode far call, all buffers in
; conventional memory. Unlike VBESURF this client never touches
; VRAM itself - the core ops move no pixels the client must verify -
; so it takes no DPMI mapping or LFB selector of its own; the
; provider maps the aperture for SetLfb itself.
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
        ; 3. GetCaps (op 1): require rc=0 and a 1.x ABI. The version
        ; selects the path: 1.3+ runs the dispatched audit below,
        ; anything older takes the degrade path.
        mov di, caps_buf
        mov ax, 0x0001
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .caps_fail
        mov eax, [caps_buf]
        mov [abi_version], eax
        cmp eax, 0x00010000
        jb .abi_fail
        cmp eax, 0x00020000
        jae .abi_fail
        mov al, [caps_buf + 13]
        mov [backend_byte], al
        cmp word [caps_buf + 8], 0x1023         ; Trident vendor id
        jne .caps_ok
        mov byte [trident], 1
        jmp .caps_ok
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
.caps_ok:
        cmp dword [abi_version], 0x00010003
        jae .dispatched

        ; ---- Degrade path (ABI below 1.3), real mode only ----
        ; Ops 20-31 are unallocated in this provider: each call,
        ; with a freshly zeroed request block, must be refused
        ; UNSUPPORTED (6) by the dispatcher's unknown-opcode path.
        mov word [deg_op], 20
.deg_loop:
        push cs
        pop es
        mov di, deg_buf
        mov cx, 8
        xor ax, ax
        rep stosw
        mov di, deg_buf
        mov ax, [deg_op]
        call far [vbejlm_off]
        push cs
        pop es
        mov bx, [deg_op]
        sub bx, 20
        shl bx, 1
        mov [deg_rcs + bx], ax
        cmp ax, 6
        je .deg_next
        inc word [fail_count]
.deg_next:
        inc word [deg_op]
        cmp word [deg_op], 31
        jbe .deg_loop

        ; Print the field line and the degrade line, then exit with
        ; the verdict. No DPMI state exists on this path.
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
        mov si, out_buf
        call print_str_rm

        mov di, out_buf
        mov si, msg_deg
        call append_str
        xor bx, bx
.deg_print:
        mov si, msg_deg_rc
        call append_str
        mov ax, bx
        shr ax, 1
        add ax, 20
        call append_dec16
        mov al, '='
        call append_ch
        mov ax, [deg_rcs + bx]
        call append_dec16
        add bx, 2
        cmp bx, 24
        jb .deg_print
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
        jne .deg_exit
        mov ax, 0x4C00
.deg_exit:
        int 0x21

.dispatched:
        ; 4. Query VBE 2.0 controller info (INT 10h AX=4F00h); the
        ; total-memory field sizes the aperture SetLfb will map, so
        ; the arena region can live inside the mapping.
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

        ; Find 800x600x16 RGB565 with LFB support; the finder leaves
        ; mode_info holding the winning mode's block, firmware
        ; offscreen fields included.
        call find_lfb_mode
        cmp word [sel_mode], 0
        jne .have_mode
.no_mode:
        mov si, msg_no_mode
        call print_str_rm
        mov ax, 0x4C03
        int 0x21

.have_mode:
        ; Geometry validation before any mapping or write (VBESURF
        ; checks): the visible frame must fit the aperture, the
        ; aperture must fit the ABI ceiling, and the derived arena
        ; must leave room for one surface.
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

        ; Derived arena geometry, exactly as VBESURF derives it: one
        ; scanout page is the visible frame rounded up to whole
        ; pages; the reserved set is that page times the image-page
        ; count (firmware byte + 1); the arena runs from there to
        ; the end of the mapped aperture.
        mov eax, [fb_size]
        add eax, 4095
        and eax, 0xFFFFF000
        movzx edx, byte [fw_pages_raw]
        inc edx
        mov [image_pages], dx
        mul edx
        mov [arena_offset], eax
        mov edx, [aperture]
        sub edx, eax
        mov [arena_size], edx
        cmp edx, 51200                          ; one 64x32 surface, pitch-matched
        jb .no_mode

        ; Would a doubled-pitch page still fit the aperture? The
        ; scanline adoption below is only expected to succeed when
        ; it does; on a small-VRAM Trident the honest answer is
        ; UNSUPPORTED, and the client must not call that a failure.
        movzx eax, word [sel_pitch]
        add eax, eax
        movzx edx, word [sel_h]
        mul edx
        cmp eax, [aperture]
        ja .fits_done
        mov byte [sl_fits], 1
.fits_done:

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

        ; 6. Switch to the VBE LFB mode via DPMI RM INT 10h (AX=4F02h)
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

        ; 7. Build VbeModeDesc and SetLfb (op 2) via the 0301h
        ; transport. lfb_size is the whole aperture, not just the
        ; visible frame: the arena region must end inside the
        ; driver's mapping or ConfigureArena refuses it.
        mov ax, [sel_w]
        mov [mode_desc + 0], ax
        mov ax, [sel_h]
        mov [mode_desc + 2], ax
        movzx eax, word [sel_pitch]
        mov [mode_desc + 4], eax
        mov al, [sel_bpp]
        mov [mode_desc + 8], al
        mov al, [mode_info + 32]                ; RedFieldPosition
        mov [mode_desc + 9], al
        mov al, [mode_info + 34]                ; GreenFieldPosition
        mov [mode_desc + 10], al
        mov al, [mode_info + 36]                ; BlueFieldPosition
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

        ; 8. ConfigureArena (op 12) with the derived region, as
        ; VBECURQ does: the firmware-verbatim attempt is VBESURF's
        ; subject, not this audit's.
        mov eax, [arena_offset]
        mov [arena_req + 0], eax
        mov eax, [arena_size]
        mov [arena_req + 4], eax
        mov ax, [image_pages]
        mov [arena_req + 8], ax
        mov word [arena_req + 10], 0
        mov ax, 12
        mov di, arena_req
        call provider_call
        mov [cfg_rc], ax
        test ax, ax
        jz .cfg_ok
        inc word [fail_count]
        jmp .release
.cfg_ok:
        ; 9. GetCaps again and re-read the Trident flag from the
        ; refreshed snapshot (the probe result cannot change, but
        ; the audit reads its branch condition from the same caps
        ; a real client would consult after configuring).
        mov di, caps_buf
        mov ax, 0x0001
        call provider_call
        test ax, ax
        jnz .caps2_fail
        mov byte [trident], 0
        cmp word [caps_buf + 8], 0x1023
        jne .ops
        mov byte [trident], 1
        jmp .ops
.caps2_fail:
        inc word [fail_count]
        jmp .release

.ops:
        ; 10. GetCurrentMode (op 0x1D): the registered number with
        ; both attribute bits set - the mode this client just set,
        ; as the provider recorded it.
        mov ax, 29
        mov di, cmode_req
        call provider_call
        mov [cmode_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        test ax, ax
        jnz .cm_done
        mov ax, [sel_mode]
        and ax, 0x3FFF
        or ax, 0xC000
        movzx eax, ax
        cmp eax, [cmode_req + 0]
        je .cm_done
        inc word [fail_count]
.cm_done:
        ; 11. WindowControl (op 0x1C), set form then get form: the
        ; spec's deliberate INVALID_MODE (3) in an LFB mode, in both
        ; worlds - this verdict is chip-independent.
        mov ax, 28
        mov di, win_req
        call provider_call
        mov [win_rc], ax
        mov bx, 3
        mov cx, 3
        call expect2
        mov dword [win_req + 8], 1              ; VBE_WIN_GET
        mov ax, 28
        mov di, win_req
        call provider_call
        mov [win2_rc], ax
        mov bx, 3
        mov cx, 3
        call expect2
        mov dword [win_req + 8], 0

        ; 12. SetDisplayStart (op 0x14) one full page in, read the
        ; tracked start back (op 0x15), then return to page zero.
        mov eax, [fb_size]
        mov [ds_set_req + 0], eax
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [ds_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        mov ax, 21
        mov di, ds_get_req
        call provider_call
        mov [dget_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .ds0
        test ax, ax
        jnz .ds0
        mov eax, [fb_size]
        cmp eax, [ds_get_req + 0]
        jne .ds_bad
        cmp dword [ds_get_req + 4], 0           ; pending_offset
        jne .ds_bad
        cmp dword [ds_get_req + 8], 0           ; flip_pending
        je .ds0
.ds_bad:
        inc word [fail_count]
.ds0:
        mov dword [ds_set_req + 0], 0
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [ds0_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2

        ; 13. GetScanlineLength (op 0x17) before any adoption: the
        ; firmware pitch, verbatim.
        mov ax, 23
        mov di, sl_get_req
        call provider_call
        mov [sget_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .sl_set
        test ax, ax
        jnz .sl_set
        movzx eax, word [sel_pitch]
        cmp eax, [sl_get_req + 0]
        jne .sl_bad
        cmp dword [sl_get_req + 4], 800         ; pixels per scanline
        jne .sl_bad
        cmp dword [sl_get_req + 8], 8184        ; register maximum
        je .sl_set
.sl_bad:
        inc word [fail_count]
.sl_set:
        ; 14. SetScanlineLength (op 0x16) to twice the pitch, in
        ; bytes. Expected to succeed only on a Trident whose
        ; aperture fits the doubled page (see sl_fits); the
        ; no-Trident and does-not-fit answers are both UNSUPPORTED.
        movzx eax, word [sel_pitch]
        add eax, eax
        mov [sl_set_req + 0], eax
        mov dword [sl_set_req + 4], 1           ; VBE_SL_BYTES
        mov dword [sl_set_req + 8], 0
        mov dword [sl_set_req + 12], 0
        mov ax, 22
        mov di, sl_set_req
        call provider_call
        mov [sset_rc], ax
        cmp byte [trident], 1
        jne .ss_sw
        cmp byte [sl_fits], 1
        jne .ss_sw
        test ax, ax
        jz .ss_done
        inc word [fail_count]
        jmp .ss_done
.ss_sw:
        cmp ax, 6
        je .ss_done
        inc word [fail_count]
.ss_done:
        cmp word [sset_rc], 0
        jne .dac
        ; Adoption landed: the get must report the doubled pitch,
        ; and restoring the firmware pitch must succeed.
        mov ax, 23
        mov di, sl_get_req
        call provider_call
        mov [sget2_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .sl_res
        test ax, ax
        jnz .sl_res
        movzx eax, word [sel_pitch]
        add eax, eax
        cmp eax, [sl_get_req + 0]
        je .sl_res
        inc word [fail_count]
.sl_res:
        movzx eax, word [sel_pitch]
        mov [sl_set_req + 0], eax
        mov ax, 22
        mov di, sl_set_req
        call provider_call
        mov [sres_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2

.dac:
        ; 15. SetDacFormat (op 0x18) in a direct-colour mode: the
        ; spec's INVALID_MODE (3) on a Trident; without one the
        ; family's UNSUPPORTED (6) fires first.
        mov dword [dac_set_req + 0], 8
        mov dword [dac_set_req + 4], 0
        mov ax, 24
        mov di, dac_set_req
        call provider_call
        mov [dac_rc], ax
        mov bx, 3
        mov cx, 6
        call expect2
        ; 16. GetDacFormat (op 0x19): the tracked reset width, not
        ; switchable on the live route.
        mov ax, 25
        mov di, dac_get_req
        call provider_call
        mov [dacget_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .pal
        test ax, ax
        jnz .pal
        cmp dword [dac_get_req + 0], 6
        jne .dac_bad
        cmp dword [dac_get_req + 4], 0
        je .pal
.dac_bad:
        inc word [fail_count]

.pal:
        ; 17. SetPaletteData (op 0x1A): two entries from index 0.
        mov word [pal_packet + 0], 0            ; first
        mov word [pal_packet + 2], 2            ; count
        mov dword [pal_packet + 4], 0           ; flags
        mov dword [pal_packet + 8], 8           ; payload_bytes
        mov dword [pal_packet + 12], 0          ; reserved
        mov dword [pal_packet + 16], 0xFF302010 ; B,G,R,A entry 0
        mov dword [pal_packet + 20], 0xFF605040 ; B,G,R,A entry 1
        mov ax, 26
        mov di, pal_packet
        call provider_call
        mov [pal_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        ; 18. GetPaletteData (op 0x1B): allocated but UNSUPPORTED
        ; for the whole v1.3 minor, in both worlds (Decision 6).
        mov ax, 27
        mov di, pal_get_req
        call provider_call
        mov [palget_rc], ax
        mov bx, 6
        mov cx, 6
        call expect2

        ; 19. GetPowerState (op 0x1F): on a Trident the proof-empty
        ; mask, ON, and the VBE/PM version; without one the family
        ; is NOT_CONFIGURED (2).
        mov ax, 31
        mov di, pm_get_req
        call provider_call
        mov [pmget_rc], ax
        mov bx, 0
        mov cx, 2
        call expect2
        cmp byte [trident], 1
        jne .pm_set
        test ax, ax
        jnz .pm_set
        cmp dword [pm_get_req + 0], 0           ; supported_mask
        jne .pm_bad
        cmp dword [pm_get_req + 4], 0           ; current = ON
        jne .pm_bad
        cmp dword [pm_get_req + 8], 0x10        ; VBE_PM_VERSION
        je .pm_set
.pm_bad:
        inc word [fail_count]
.pm_set:
        ; 20. SetPowerState (op 0x1E): STANDBY is an unproven state
        ; in v1.3 (UNSUPPORTED on a Trident), an undefined state
        ; value is INVALID_RECT (4), and ON-on-ON is a no-op
        ; success. No real state change is attempted (see header).
        mov dword [pm_set_req + 0], 1           ; VBE_PM_STANDBY
        mov ax, 30
        mov di, pm_set_req
        call provider_call
        mov [pmset_rc], ax
        mov bx, 6
        mov cx, 2
        call expect2
        mov dword [pm_set_req + 0], 3           ; not a defined state
        mov ax, 30
        mov di, pm_set_req
        call provider_call
        mov [pmund_rc], ax
        mov bx, 4
        mov cx, 2
        call expect2
        mov dword [pm_set_req + 0], 0           ; VBE_PM_ON
        mov ax, 30
        mov di, pm_set_req
        call provider_call
        mov [pmon_rc], ax
        mov bx, 0
        mov cx, 2
        call expect2

.release:
        ; 21. ReleaseHw (op 6) before the INT 10h text restore.
        cmp byte [lfb_active], 0
        je .restore_text
        mov ax, 6
        xor di, di
        call provider_call
        mov [rel_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        ; 22. GetCurrentMode after ReleaseHw: the mode is gone, so
        ; NOT_CONFIGURED (2) in both worlds.
        mov ax, 29
        mov di, cmode_req
        call provider_call
        mov [cm2_rc], ax
        mov bx, 2
        mov cx, 2
        call expect2

.restore_text:
        ; 23. Restore 80x25 text mode (INT 10h AX=0003h) via DPMI RM int
        call clear_rmregs
        mov word [rm_eax], 0x0003
        mov bx, 0x0010
        call dpmi_rm_int

        ; 24. Print the three summary lines and exit with the verdict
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
        mov ax, [cfg_rc]
        call append_dec16
        mov si, msg_l2_cmode
        call append_str
        mov ax, [cmode_rc]
        call append_dec16
        mov si, msg_l2_win
        call append_str
        mov ax, [win_rc]
        call append_dec16
        mov si, msg_l2_win2
        call append_str
        mov ax, [win2_rc]
        call append_dec16
        mov si, msg_l2_ds
        call append_str
        mov ax, [ds_rc]
        call append_dec16
        mov si, msg_l2_dsget
        call append_str
        mov ax, [dget_rc]
        call append_dec16
        mov si, msg_l2_ds0
        call append_str
        mov ax, [ds0_rc]
        call append_dec16
        mov si, msg_l2_sget
        call append_str
        mov ax, [sget_rc]
        call append_dec16
        mov si, msg_l2_sset
        call append_str
        mov ax, [sset_rc]
        call append_dec16
        mov si, msg_l2_sget2
        call append_str
        mov ax, [sget2_rc]
        call append_dec16
        mov si, msg_l2_sres
        call append_str
        mov ax, [sres_rc]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line3
        call append_str
        mov ax, [dac_rc]
        call append_dec16
        mov si, msg_l3_dacget
        call append_str
        mov ax, [dacget_rc]
        call append_dec16
        mov si, msg_l3_palset
        call append_str
        mov ax, [pal_rc]
        call append_dec16
        mov si, msg_l3_palget
        call append_str
        mov ax, [palget_rc]
        call append_dec16
        mov si, msg_l3_pmget
        call append_str
        mov ax, [pmget_rc]
        call append_dec16
        mov si, msg_l3_pmset
        call append_str
        mov ax, [pmset_rc]
        call append_dec16
        mov si, msg_l3_pmund
        call append_str
        mov ax, [pmund_rc]
        call append_dec16
        mov si, msg_l3_pmon
        call append_str
        mov ax, [pmon_rc]
        call append_dec16
        mov si, msg_l3_rel
        call append_str
        mov ax, [rel_rc]
        call append_dec16
        mov si, msg_l3_cm2
        call append_str
        mov ax, [cm2_rc]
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

.no_dpmi:
        mov si, msg_no_dpmi
        call print_str_rm
        mov ax, 0x4C03
        int 0x21

.pm_mode_fail:
        mov dx, msg_mode_fail
        call print_str_pm
        mov ax, 0x4C05
        int 0x21

; --- Real-mode helper: find the 800x600x16 RGB565 LFB mode ---
; Mirrors VBESURF's finder, including the RGB565 requirement (red
; field at 11) from the VBESCRL lesson, and captures the firmware
; offscreen fields of the winning mode for the arena derivation.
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
        cmp byte [mode_info + 25], 16
        jne .fl_next
        cmp byte [mode_info + 32], 11           ; RedFieldPosition: RGB565 only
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
sl_fits:        db 0
lfb_active:     db 0
abi_version:    dd 0
deg_op:         dw 0
; Result codes start at FFFFh so the log distinguishes "op not run"
; (skipped by a branch) from a genuine rc of 0.
cfg_rc:         dw 0xFFFF
cmode_rc:       dw 0xFFFF
win_rc:         dw 0xFFFF
win2_rc:        dw 0xFFFF
ds_rc:          dw 0xFFFF
dget_rc:        dw 0xFFFF
ds0_rc:         dw 0xFFFF
sget_rc:        dw 0xFFFF
sset_rc:        dw 0xFFFF
sget2_rc:       dw 0xFFFF
sres_rc:        dw 0xFFFF
dac_rc:         dw 0xFFFF
dacget_rc:      dw 0xFFFF
pal_rc:         dw 0xFFFF
palget_rc:      dw 0xFFFF
pmget_rc:       dw 0xFFFF
pmset_rc:       dw 0xFFFF
pmund_rc:       dw 0xFFFF
pmon_rc:        dw 0xFFFF
rel_rc:         dw 0xFFFF
cm2_rc:         dw 0xFFFF
deg_rcs:        times 12 dw 0xFFFF
fail_count:     dw 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
arena_req:      times 12 db 0
cmode_req:      times 8 db 0
win_req:        times 12 db 0
ds_set_req:     times 12 db 0
ds_get_req:     times 16 db 0
sl_set_req:     times 16 db 0
sl_get_req:     times 20 db 0
dac_set_req:    times 8 db 0
dac_get_req:    times 8 db 0
pal_packet:     times 24 db 0
pal_get_req:    times 8 db 0
pm_set_req:     times 8 db 0
pm_get_req:     times 12 db 0
deg_buf:        times 16 db 0

mode_count:     dw 0
sel_mode:       dw 0
sel_w:          dw 0
sel_h:          dw 0
sel_bpp:        db 0
sel_pitch:      dw 0
sel_phys:       dd 0
fb_size:        dd 0
aperture:       dd 0
arena_offset:   dd 0
arena_size:     dd 0
image_pages:    dw 0
fw_offscreen:   dd 0
fw_off_kib:     dw 0
fw_pages_raw:   db 0

dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0

msg_no_provider: db 'VBECORQ: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBECORQ: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBECORQ: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBECORQ: unsupported ABI version (need 1.x)', 13, 10, '$'
msg_no_mode:    db 'VBECORQ: no 800x600x16 RGB565 LFB mode or aperture too small', 13, 10, '$'
msg_no_dpmi:    db 'VBECORQ: no 32-bit DPMI host', 13, 10, '$'
msg_mode_fail:  db 'VBECORQ: VBE mode switch failed', 13, 10, '$'
msg_line1:      db 'VBECORQ mode=$'
msg_l1_rs:      db ' red_shift=$'
msg_l1_backend: db ' backend=$'
msg_l1_abi:     db ' abi=$'
msg_l1_aperture: db ' aperture=$'
msg_l1_trident: db ' trident=$'
msg_line2:      db 'VBECORQ cfg=$'
msg_l2_cmode:   db ' cmode=$'
msg_l2_win:     db ' win=$'
msg_l2_win2:    db ' win2=$'
msg_l2_ds:      db ' ds=$'
msg_l2_dsget:   db ' dsget=$'
msg_l2_ds0:     db ' ds0=$'
msg_l2_sget:    db ' sget=$'
msg_l2_sset:    db ' sset=$'
msg_l2_sget2:   db ' sget2=$'
msg_l2_sres:    db ' sres=$'
msg_line3:      db 'VBECORQ dacset=$'
msg_l3_dacget:  db ' dacget=$'
msg_l3_palset:  db ' palset=$'
msg_l3_palget:  db ' palget=$'
msg_l3_pmget:   db ' pmget=$'
msg_l3_pmset:   db ' pmset=$'
msg_l3_pmund:   db ' pmund=$'
msg_l3_pmon:    db ' pmon=$'
msg_l3_rel:     db ' rel=$'
msg_l3_cm2:     db ' cmode2=$'
msg_l_failures: db ' failures=$'
msg_deg:        db 'VBECORQ degrade=1$'
msg_deg_rc:     db ' rc$'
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
