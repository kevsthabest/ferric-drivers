; =============================================================================
; VBESTART.COM - VBE.JLM v1.3 display-start silicon leg (ops 0x14/0x15)
; =============================================================================
; Usage:
;   VBESTART   Discover VBE.JLM (DDB 0xFD04), switch to 800x600x16
;              RGB565 LFB, paint two unmistakable full-screen page
;              patterns, and qualify the Phase 4 display-start
;              family (VBE 4F07 analogue) on real hardware:
;
;              - GetDisplayStart at mode start must read offset 0.
;              - SetDisplayStart to page 1 (one full frame in) with
;                a ~3 s visible pause; the get must read the set
;                offset back exactly, with no flip pending.
;              - SetDisplayStart back to 0, visible again.
;              - Refusals: the SCHEDULED flag and an unknown flag
;                bit are INVALID_RECT in every world (flag
;                validation precedes the hardware check); a
;                misaligned offset is INVALID_RECT on hardware,
;                UNSUPPORTED without a probed controller.
;              - The cursor-reservation obligation (below).
;
; The obligation: PLAN.md's Phase 3 amendment rules that while a
; hardware-cursor session is held, a display start that would
; expose the page containing the driver-owned cursor reservation
; must be refused - the flip would put the cursor's backing bytes
; on screen and let screen writes corrupt it. The reservation sits
; at the tail of the scanout page set: end = min(scanout_end,
; CURSOR_LIMIT), start = end - 1024, with CURSOR_LIMIT = 4 MiB -
; 4096 and scanout_end the page-rounded frame times the image-page
; count - exactly the derivation this client already computes for
; ConfigureArena. The smallest exposing start is therefore
; (page_start(reservation) - frame_bytes + 4), the first 4-byte
; aligned start whose visible frame reaches into that page.
;
; Assumptions, stated because the ABI does not disclose the
; reservation: (1) the reservation follows the amended tail rule
; recorded in PLAN.md - on a provider still using an arena-start
; reservation, that page sits near the arena offset (16 MiB in for
; this mode), and no legal start can expose it at all: starts are
; capped by the 20-bit register field at ~4 MiB, so the check is
; unreachable there by construction and this leg's tail check is
; the only one that can bite; (2) the refusal code is
; INVALID_RECT (4), the geometry-violation code every other
; display-start validation uses. The computed reservation page is
; printed (obpage=) so the arithmetic is auditable from the log.
;
; When the cursor cap bit is clear (no reservation held for this
; mode), the obligation check cannot run: the leg probes one
; acquire, expects the fail-closed refusal VBECURQ established
; (NOT_CONFIGURED on a probed controller with no reservation,
; UNSUPPORTED with no controller at all), and leaves ob= at the
; FFFFh not-run sentinel.
;
; Transport mirrors VBESURF: Ping/GetCaps in real mode, mode
; enumeration in real mode, then DPMI - the client maps the LFB
; itself to paint the pages, and drives the provider through the
; 0301h simulated real-mode far call.
;
; Restore discipline: the display start returns to 0 before
; ReleaseHw on every path that set it (an exposing start that
; unexpectedly succeeds is undone immediately), the cursor session
; is released before ReleaseHw, and text mode is restored last.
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

        ; Find 800x600x16 RGB565 with LFB support; the finder leaves
        ; mode_info holding the winning mode's block.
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
        ; visible frame must fit the aperture, the aperture must
        ; fit the ABI ceiling, and the derived arena must leave
        ; room for one surface (the ConfigureArena below needs it).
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

        ; Derived arena geometry, exactly as VBESURF derives it:
        ; one scanout page is the visible frame rounded up to whole
        ; pages; the reserved set is that page times the image-page
        ; count (firmware byte + 1); the arena runs from there to
        ; the end of the mapped aperture. arena_offset is therefore
        ; also scanout_end, the value the obligation derivation
        ; starts from.
        mov eax, [fb_size]
        add eax, 4095
        and eax, 0xFFFFF000
        mov [page_bytes], eax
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

        ; The obligation derivation (see header): reservation end
        ; is the lower of scanout_end and CURSOR_LIMIT (4 MiB -
        ; 4096); the reservation occupies the last 1024 bytes
        ; below it; ob_start is the first aligned start whose
        ; frame reaches into the reservation's page. Computed now,
        ; while the inputs are in registers' reach; the check
        ; itself runs after the cursor is acquired.
        mov eax, [arena_offset]
        cmp eax, 0x3FF000                       ; CURSOR_LIMIT
        jbe .ob_min
        mov eax, 0x3FF000
.ob_min:
        sub eax, 1024
        mov [ob_res_end], eax
        xor edx, edx
        div dword [page_bytes]                  ; EAX = page index
        mul dword [page_bytes]                  ; EAX = page start
        mov [ob_page], eax
        sub eax, [fb_size]
        add eax, 4
        mov [ob_start], eax
        ; Reachability guards: the start must be a legal register
        ; value (20-bit field of 4-byte units) and its frame must
        ; fit the mapped aperture - the same checks the provider
        ; runs, so a refusal here can only be the obligation.
        cmp eax, 4194300                        ; START_MAX_UNITS * 4
        ja .ob_unreachable
        add eax, [fb_size]
        cmp eax, [aperture]
        ja .ob_unreachable
        mov byte [ob_reachable], 1
.ob_unreachable:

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
        ; transport. lfb_size is the whole aperture, as in the
        ; sibling clients: the arena region must end inside the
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

        ; 9. ConfigureArena (op 12) with the derived region: the
        ; cursor reservation - and therefore the obligation check
        ; below - only exists once an arena is configured.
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
        ; 10. GetCaps again: the family cap bits are configuration
        ; state, so read them from the configured snapshot a real
        ; client would consult.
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
        test dword [caps_buf + 4], 0x400        ; VBE_CAP_DISPLAY_START = 1<<10
        jz .ds_cap_done
        mov byte [ds_cap], 1
.ds_cap_done:
        test dword [caps_buf + 4], 0x200        ; VBE_CAP_HW_CURSOR = 1<<9
        jz .paint
        mov byte [cursor_cap], 1

.paint:
        ; 11. Paint the two pages through the client's own mapping:
        ; page 0 red/white vertical stripes, page 1 blue/yellow
        ; horizontal stripes - patterns no scroll or flip can make
        ; look alike, so the operator sees the flip itself.
        call paint_pages

        ; 12. GetDisplayStart (op 0x15) at mode start: offset 0.
        mov ax, 21
        mov di, ds_get_req
        call provider_call
        mov [dg0_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .flip
        test ax, ax
        jnz .flip
        cmp dword [ds_get_req + 0], 0
        je .flip
        inc word [fail_count]
.flip:
        ; 13. SetDisplayStart (op 0x14) to page 1, hold ~3 s so the
        ; operator sees the horizontal stripes, then read back.
        mov eax, [fb_size]
        mov [ds_set_req + 0], eax
        mov dword [ds_set_req + 4], 0
        mov dword [ds_set_req + 8], 0
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [ds_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        test ax, ax
        jnz .readback
        mov ax, 55                              ; ~3 s at 18.2 Hz
        call wait_ticks
.readback:
        mov ax, 21
        mov di, ds_get_req
        call provider_call
        mov [dg1_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .back0
        test ax, ax
        jnz .back0
        mov eax, [fb_size]
        cmp eax, [ds_get_req + 0]
        jne .dg_bad
        cmp dword [ds_get_req + 4], 0           ; pending_offset
        jne .dg_bad
        cmp dword [ds_get_req + 8], 0           ; flip_pending
        je .back0
.dg_bad:
        inc word [fail_count]
.back0:
        ; 14. Back to page 0, visible again briefly.
        mov dword [ds_set_req + 0], 0
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [ds0_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        test ax, ax
        jnz .negatives
        mov ax, 36                              ; ~2 s
        call wait_ticks

.negatives:
        ; 15. SCHEDULED flag: v1.3 implements only the immediate
        ; form, and flag validation precedes the hardware check,
        ; so this is INVALID_RECT (4) in both worlds.
        mov dword [ds_set_req + 0], 0
        mov dword [ds_set_req + 4], 1           ; VBE_DS_SCHEDULED
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [dss_rc], ax
        mov bx, 4
        mov cx, 4
        call expect2
        ; 16. Unknown flag bit: same refusal, same ordering.
        mov dword [ds_set_req + 4], 0x80000000
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [dsx_rc], ax
        mov bx, 4
        mov cx, 4
        call expect2
        mov dword [ds_set_req + 4], 0
        ; 17. Misaligned offset (page 1 + 2): the alignment check
        ; runs after the controller check, so INVALID_RECT (4) on
        ; hardware, UNSUPPORTED (6) without one.
        mov eax, [fb_size]
        add eax, 2
        mov [ds_set_req + 0], eax
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [dsm_rc], ax
        mov bx, 4
        mov cx, 6
        call expect2
        mov dword [ds_set_req + 0], 0

.cursor:
        ; 18. The obligation check (see header). Without the
        ; cursor cap bit there is no reservation to expose: probe
        ; one acquire for the fail-closed refusal and stop there.
        cmp byte [cursor_cap], 1
        je .ob_acquire
        call fill_cursor_image
        mov ax, 13
        mov di, acquire_packet
        call provider_call
        mov [pacq_rc], ax
        mov bx, 2                               ; NOT_CONFIGURED (Trident, no reservation)
        mov cx, 6                               ; UNSUPPORTED (no controller)
        call expect2
        jmp .release
.ob_acquire:
        call fill_cursor_image
        mov dword [acquire_packet + 0], 0x00FF00FF
        mov dword [acquire_packet + 4], 0x0000FFFF
        mov dword [acquire_packet + 8], 0
        mov ax, 13
        mov di, acquire_packet
        call provider_call
        mov [acq_rc], ax
        test ax, ax
        jz .ob_try
        inc word [fail_count]
        jmp .release
.ob_try:
        cmp byte [ob_reachable], 1
        jne .ob_release
        mov eax, [ob_start]
        mov [ds_set_req + 0], eax
        mov dword [ds_set_req + 4], 0
        mov ax, 20
        mov di, ds_set_req
        call provider_call
        mov [ob_rc], ax
        cmp ax, 4                               ; INVALID_RECT: refused
        je .ob_release
        inc word [fail_count]
        ; The exposing start was accepted - undo it before
        ; anything else, so the screen never sits on the
        ; reservation page while the leg finishes.
        test ax, ax
        jnz .ob_release
        mov dword [ds_set_req + 0], 0
        mov ax, 20
        mov di, ds_set_req
        call provider_call
.ob_release:
        ; 19. Release the cursor session before ReleaseHw, on
        ; every path that acquired it.
        mov ax, 19
        xor di, di
        call provider_call
        mov [currel_rc], ax
        test ax, ax
        jz .release
        inc word [fail_count]

.release:
        ; 20. ReleaseHw (op 6) before the INT 10h text restore.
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
        ; 21. Restore 80x25 text mode (INT 10h AX=0003h) via DPMI RM int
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

        ; 22. Print the three summary lines and exit with the verdict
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
        mov si, msg_l2_dscap
        call append_str
        movzx ax, byte [ds_cap]
        call append_dec16
        mov si, msg_l2_curcap
        call append_str
        movzx ax, byte [cursor_cap]
        call append_dec16
        mov si, msg_l2_dg0
        call append_str
        mov ax, [dg0_rc]
        call append_dec16
        mov si, msg_l2_ds
        call append_str
        mov ax, [ds_rc]
        call append_dec16
        mov si, msg_l2_dg1
        call append_str
        mov ax, [dg1_rc]
        call append_dec16
        mov si, msg_l2_ds0
        call append_str
        mov ax, [ds0_rc]
        call append_dec16
        mov si, msg_l2_dss
        call append_str
        mov ax, [dss_rc]
        call append_dec16
        mov si, msg_l2_dsx
        call append_str
        mov ax, [dsx_rc]
        call append_dec16
        mov si, msg_l2_dsm
        call append_str
        mov ax, [dsm_rc]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line3
        call append_str
        mov ax, [pacq_rc]
        call append_dec16
        mov si, msg_l3_acq
        call append_str
        mov ax, [acq_rc]
        call append_dec16
        mov si, msg_l3_ob
        call append_str
        mov ax, [ob_rc]
        call append_dec16
        mov si, msg_l3_obpage
        call append_str
        mov eax, [ob_page]
        call append_dec32
        mov si, msg_l3_currel
        call append_str
        mov ax, [currel_rc]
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

; --- Paint the two flip pages through the client's own LFB mapping ---
; Page 0: vertical stripes 50 px wide, red / white alternating.
; Page 1: horizontal stripes 50 lines tall, blue / yellow
; alternating. The patterns share no structure, so a flip - or a
; flip that silently did not happen - is obvious at a glance.
paint_pages:
        push es
        push ebp
        mov es, [lfb_sel]
        xor esi, esi                            ; y
.p0_row:
        mov eax, esi
        movzx ecx, word [sel_pitch]
        mul ecx
        mov edi, eax
        xor ebx, ebx                            ; stripe index
.p0_stripe:
        mov ax, 0xF800                          ; red (RGB565)
        test bl, 1
        jz .p0_fill
        mov ax, 0xFFFF                          ; white
.p0_fill:
        mov ecx, 50
        a32 rep stosw
        inc ebx
        cmp ebx, 16
        jb .p0_stripe
        inc esi
        cmp si, [sel_h]
        jb .p0_row
        xor esi, esi                            ; y
        xor ebx, ebx                            ; rows in this stripe
        mov ebp, 0x001F                         ; colour: blue (RGB565)
.p1_row:
        mov eax, esi
        movzx ecx, word [sel_pitch]
        mul ecx
        add eax, [fb_size]
        mov edi, eax
        mov eax, ebp
        movzx ecx, word [sel_w]
        a32 rep stosw
        inc esi
        inc ebx
        cmp ebx, 50
        jb .p1_next
        xor ebx, ebx
        xor ebp, 0xFFFF                         ; blue <-> yellow (0xFFE0)
.p1_next:
        cmp si, [sel_h]
        jb .p1_row
        pop ebp
        pop es
        ret

; --- Build the 1024-byte cursor image ---
; A solid block: both bitplanes all-ones. The image content does
; not matter to the obligation check - what matters is that a
; session is held - and a solid 64x64 block is the most visible
; cursor this client can show while it is.
fill_cursor_image:
        push es
        push ds
        pop es
        xor edi, edi
        mov di, acquire_packet + 12
        mov ecx, 256
        mov eax, 0xFFFFFFFF
        a32 rep stosd
        pop es
        ret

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
ds_cap:         db 0
cursor_cap:     db 0
ob_reachable:   db 0
lfb_active:     db 0
abi_version:    dd 0
wt_start:       dd 0
; Result codes start at FFFFh so the log distinguishes "op not run"
; (skipped by a branch) from a genuine rc of 0.
cfg_rc:         dw 0xFFFF
dg0_rc:         dw 0xFFFF
ds_rc:          dw 0xFFFF
dg1_rc:         dw 0xFFFF
ds0_rc:         dw 0xFFFF
dss_rc:         dw 0xFFFF
dsx_rc:         dw 0xFFFF
dsm_rc:         dw 0xFFFF
pacq_rc:        dw 0xFFFF
acq_rc:         dw 0xFFFF
ob_rc:          dw 0xFFFF
currel_rc:      dw 0xFFFF
rel_rc:         dw 0xFFFF
fail_count:     dw 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
arena_req:      times 12 db 0
ds_set_req:     times 12 db 0
ds_get_req:     times 16 db 0
acquire_packet: times 1036 db 0                 ; 12-byte header + 1024 image

mode_count:     dw 0
sel_mode:       dw 0
sel_w:          dw 0
sel_h:          dw 0
sel_bpp:        db 0
sel_pitch:      dw 0
sel_phys:       dd 0
fb_size:        dd 0
page_bytes:     dd 0
aperture:       dd 0
arena_offset:   dd 0
arena_size:     dd 0
image_pages:    dw 0
fw_offscreen:   dd 0
fw_off_kib:     dw 0
fw_pages_raw:   db 0
ob_res_end:     dd 0
ob_page:        dd 0
ob_start:       dd 0

dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0
lfb_lin:        dd 0
lfb_sel:        dw 0

msg_no_provider: db 'VBESTART: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBESTART: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBESTART: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBESTART: unsupported ABI version (need 1.3+)', 13, 10, '$'
msg_no_mode:    db 'VBESTART: no 800x600x16 RGB565 LFB mode or aperture too small', 13, 10, '$'
msg_no_dpmi:    db 'VBESTART: no 32-bit DPMI host', 13, 10, '$'
msg_map_fail:   db 'VBESTART: LFB physical mapping failed', 13, 10, '$'
msg_sel_fail:   db 'VBESTART: LFB selector setup failed', 13, 10, '$'
msg_mode_fail:  db 'VBESTART: VBE mode switch failed', 13, 10, '$'
msg_line1:      db 'VBESTART mode=$'
msg_l1_rs:      db ' red_shift=$'
msg_l1_backend: db ' backend=$'
msg_l1_abi:     db ' abi=$'
msg_l1_aperture: db ' aperture=$'
msg_l1_trident: db ' trident=$'
msg_line2:      db 'VBESTART cfg=$'
msg_l2_dscap:   db ' dscap=$'
msg_l2_curcap:  db ' curcap=$'
msg_l2_dg0:     db ' dg0=$'
msg_l2_ds:      db ' ds=$'
msg_l2_dg1:     db ' dg1=$'
msg_l2_ds0:     db ' ds0=$'
msg_l2_dss:     db ' dss=$'
msg_l2_dsx:     db ' dsx=$'
msg_l2_dsm:     db ' dsm=$'
msg_line3:      db 'VBESTART pacq=$'
msg_l3_acq:     db ' acq=$'
msg_l3_ob:      db ' ob=$'
msg_l3_obpage:  db ' obpage=$'
msg_l3_currel:  db ' currel=$'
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
