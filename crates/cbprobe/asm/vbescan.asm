; =============================================================================
; VBESCAN.COM - VBE.JLM v1.3 scanline-length silicon leg (ops 0x16/0x17)
; =============================================================================
; Usage:
;   VBESCAN    Discover VBE.JLM (DDB 0xFD04), switch to 800x600x16
;              RGB565 LFB, and qualify the Phase 4 scanline family
;              (VBE 4F06 analogue) on real hardware:
;
;              Session A (full aperture):
;              - GetScanlineLength reports the firmware pitch
;                verbatim, with the register maximum and the
;                mapped-size line count.
;              - SetScanlineLength to a 1024-pixel virtual width;
;                the write-backs must report the hardware-actual
;                2048 bytes / 1024 pixels.
;              - Adoption is a state change, not just a register
;                write: the configured arena must be invalidated
;                (CreateSurface answers NOT_CONFIGURED), and the
;                adopted pitch must govern geometry - a FillRect
;                and an Upload are read back through the client's
;                own LFB mapping at new-pitch offsets with zero
;                mismatches.
;              - Restore the firmware pitch, re-verify, then show
;                the arena can be configured again and surfaces
;                created again: adoption is reversible.
;
;              Session B (deliberately small lfb_size):
;              - The same widening request must be refused
;                UNSUPPORTED by the page-fit rule alone: the
;                adopted page (2048 x 600 = 1,228,800) exceeds the
;                1,200,000-byte mode size, while every other check
;                passes. The follow-up get must show the pitch
;                unchanged - a failed set changes nothing.
;
; Why the small-aperture session exists: in session A the widen
; succeeds, so a page-fit refusal there could hide behind any of
; the family's other refusals. Session B isolates the one check
; the Phase 4 implementation added beyond the design draft, with
; the controller present and the mode active, so UNSUPPORTED can
; only mean the page did not fit.
;
; Transport mirrors VBESURF: Ping/GetCaps in real mode, mode
; enumeration in real mode, then DPMI - the client maps the LFB
; itself for the geometry readback, and drives the provider
; through the 0301h simulated real-mode far call.
;
; Restore discipline: the firmware pitch is restored before the
; first ReleaseHw, any live surface is destroyed first, and the
; second session releases before the text-mode restore.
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
        ; transport. Session A maps the whole aperture.
        call build_mode_desc
        mov eax, [aperture]
        mov [mode_desc + 16], eax
        mov ax, 2
        mov di, mode_desc
        call provider_call
        test ax, ax
        jnz .setlfb_fail
        mov byte [lfb_active], 1

        ; 9. ConfigureArena (op 12) with the derived region.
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
        jmp .release_a
.cfg_ok:
        ; 10. GetCaps again: the family cap bits are configuration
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
        test dword [caps_buf + 4], 0x800        ; VBE_CAP_SCANLINE = 1<<11
        jz .create1
        mov byte [scan_cap], 1

.create1:
        ; 11. CreateSurface (op 8) 64x32: the baseline the
        ; adoption below must invalidate. Surfaces work in both
        ; worlds (the software path alone advertises them).
        call create_surface
        mov [cs1_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        test ax, ax
        jnz .get1
        call save_handle

.get1:
        ; 12. GetScanlineLength (op 0x17): the firmware pitch
        ; verbatim, the register maximum, and the line count the
        ; mapped size allows at this pitch.
        mov ax, 23
        mov di, sl_get_req
        call provider_call
        mov [sget_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .set_wide
        test ax, ax
        jnz .set_wide
        movzx eax, word [sel_pitch]
        cmp eax, [sl_get_req + 0]               ; bytes
        jne .sg_bad
        cmp dword [sl_get_req + 4], 800         ; pixels
        jne .sg_bad
        cmp dword [sl_get_req + 8], 8184        ; max_bytes (register max)
        jne .sg_bad
        mov eax, [aperture]
        xor edx, edx
        movzx ecx, word [sel_pitch]
        div ecx                                 ; expected max_lines
        cmp eax, [sl_get_req + 16]
        je .set_wide
.sg_bad:
        inc word [fail_count]

.set_wide:
        ; 13. SetScanlineLength (op 0x16) to 1024 pixels. On
        ; hardware the adopted page (2048 x 600) fits the full
        ; aperture easily; without a controller the family
        ; refuses UNSUPPORTED.
        mov dword [sl_set_req + 0], 1024
        mov dword [sl_set_req + 4], 0           ; pixels form
        mov dword [sl_set_req + 8], 0
        mov dword [sl_set_req + 12], 0
        mov ax, 22
        mov di, sl_set_req
        call provider_call
        mov [sset_rc], ax
        mov eax, [sl_set_req + 8]
        mov [act_bytes], eax
        mov eax, [sl_set_req + 12]
        mov [act_pixels], eax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp word [sset_rc], 0
        jne .release_a
        ; Adoption landed (hardware only): the write-backs must
        ; be the hardware-actual values, and the surface from
        ; step 11 is invalidated along with the arena.
        mov byte [surf_live], 0
        cmp dword [act_bytes], 2048
        jne .ad_bad
        cmp dword [act_pixels], 1024
        je .get2
.ad_bad:
        inc word [fail_count]
.get2:
        mov ax, 23
        mov di, sl_get_req
        call provider_call
        mov [sget2_rc], ax
        test ax, ax
        jnz .ad_fail
        cmp dword [sl_get_req + 0], 2048
        jne .ad_fail
        cmp dword [sl_get_req + 4], 1024
        je .create2
.ad_fail:
        inc word [fail_count]
.create2:
        call create_surface
        mov [cs2_rc], ax
        cmp ax, 2                               ; NOT_CONFIGURED
        je .geometry
        inc word [fail_count]
.geometry:
        ; 14. Geometry proof at the adopted pitch: a provider
        ; FillRect and an Upload, read back through the client's
        ; own mapping at 2048-byte rows. Zero mismatches is the
        ; only acceptable count.
        mov word [fill_req + 0], 10
        mov word [fill_req + 2], 5
        mov word [fill_req + 4], 4
        mov word [fill_req + 6], 2
        mov dword [fill_req + 8], 0x07E0        ; green (RGB565)
        mov dword [fill_req + 12], 0
        mov ax, 3
        mov di, fill_req
        call provider_call
        mov [fill_rc], ax
        test ax, ax
        jz .upload
        inc word [fail_count]
.upload:
        call fill_upload_payload
        mov word [upload_packet + 0], 100
        mov word [upload_packet + 2], 20
        mov word [upload_packet + 4], 8
        mov word [upload_packet + 6], 2
        mov dword [upload_packet + 8], 32
        mov dword [upload_packet + 12], 0
        mov ax, 7
        mov di, upload_packet
        call provider_call
        mov [up_rc], ax
        test ax, ax
        jz .verify_geo
        inc word [fail_count]
.verify_geo:
        call verify_geo

.restore_pitch:
        ; 15. Restore the firmware pitch and re-verify, then show
        ; the arena and surfaces come back: adoption is reversible
        ; and nothing about it is sticky.
        mov dword [sl_set_req + 0], 800
        mov dword [sl_set_req + 4], 0
        mov dword [sl_set_req + 8], 0
        mov dword [sl_set_req + 12], 0
        mov ax, 22
        mov di, sl_set_req
        call provider_call
        mov [sres_rc], ax
        test ax, ax
        jnz .res_bad
        cmp dword [sl_set_req + 8], 1600
        je .get3
.res_bad:
        inc word [fail_count]
.get3:
        mov ax, 23
        mov di, sl_get_req
        call provider_call
        mov [sget3_rc], ax
        test ax, ax
        jnz .cfg2
        cmp dword [sl_get_req + 0], 1600
        jne .g3_bad
        cmp dword [sl_get_req + 4], 800
        je .cfg2
.g3_bad:
        inc word [fail_count]
.cfg2:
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
        mov [cfg2_rc], ax
        test ax, ax
        jz .create3
        inc word [fail_count]
        jmp .release_a
.create3:
        call create_surface
        mov [cs3_rc], ax
        test ax, ax
        jnz .release_a
        call save_handle

.release_a:
        ; 16. Destroy any live surface, then ReleaseHw. (After a
        ; successful adoption surf_live is already 0: the handle
        ; died with the arena, and destroying it would only test
        ; stale-handle handling, which VBESURF owns.)
        cmp byte [surf_live], 0
        je .rel1
        mov eax, [surf_handle + 0]
        mov [destroy_req + 0], eax
        mov eax, [surf_handle + 4]
        mov [destroy_req + 4], eax
        mov ax, 9
        mov di, destroy_req
        call provider_call
        mov [des_rc], ax
        test ax, ax
        jz .rel1
        inc word [fail_count]
.rel1:
        cmp byte [lfb_active], 0
        je .session_b
        mov ax, 6
        xor di, di
        call provider_call
        mov [rel1_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        mov byte [lfb_active], 0

.session_b:
        ; 17. Session B: SetLfb the same mode with lfb_size =
        ; 1,200,000 - enough for the visible frame (960,000) but
        ; not for the widened page (1,228,800). The BIOS mode is
        ; still set; SetLfb is provider state, so no new mode
        ; switch is needed.
        call build_mode_desc
        mov dword [mode_desc + 16], 1200000
        mov ax, 2
        mov di, mode_desc
        call provider_call
        mov [set2_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        test ax, ax
        jnz .restore_text
        mov byte [lfb_active], 1

        ; 18. Baseline get in the small session: firmware pitch.
        mov ax, 23
        mov di, sl_get_req
        call provider_call
        mov [sgetb_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .set_neg
        test ax, ax
        jnz .set_neg
        cmp dword [sl_get_req + 0], 1600
        je .set_neg
        inc word [fail_count]
.set_neg:
        ; 19. The widening request, refused by the page-fit rule
        ; alone on hardware (see header); without a controller
        ; the same code arrives by the controller check instead.
        ; The sgetb/sgeta pair around it keeps the silicon
        ; reading unambiguous.
        mov dword [sl_set_req + 0], 1024
        mov dword [sl_set_req + 4], 0
        mov dword [sl_set_req + 8], 0
        mov dword [sl_set_req + 12], 0
        mov ax, 22
        mov di, sl_set_req
        call provider_call
        mov [sneg_rc], ax
        mov bx, 6
        mov cx, 6
        call expect2

        ; 20. The failed set changed nothing: pitch still 1600.
        mov ax, 23
        mov di, sl_get_req
        call provider_call
        mov [sgeta_rc], ax
        mov bx, 0
        mov cx, 6
        call expect2
        cmp byte [trident], 1
        jne .release_b
        test ax, ax
        jnz .release_b
        cmp dword [sl_get_req + 0], 1600
        je .release_b
        inc word [fail_count]
.release_b:
        mov ax, 6
        xor di, di
        call provider_call
        mov [rel_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        mov byte [lfb_active], 0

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
        mov si, msg_l2_scap
        call append_str
        movzx ax, byte [scan_cap]
        call append_dec16
        mov si, msg_l2_cs1
        call append_str
        mov ax, [cs1_rc]
        call append_dec16
        mov si, msg_l2_sget
        call append_str
        mov ax, [sget_rc]
        call append_dec16
        mov si, msg_l2_sset
        call append_str
        mov ax, [sset_rc]
        call append_dec16
        mov si, msg_l2_actb
        call append_str
        mov eax, [act_bytes]
        call append_dec32
        mov si, msg_l2_actp
        call append_str
        mov eax, [act_pixels]
        call append_dec32
        mov si, msg_l2_sget2
        call append_str
        mov ax, [sget2_rc]
        call append_dec16
        mov si, msg_l2_cs2
        call append_str
        mov ax, [cs2_rc]
        call append_dec16
        mov si, msg_l2_fill
        call append_str
        mov ax, [fill_rc]
        call append_dec16
        mov si, msg_l2_up
        call append_str
        mov ax, [up_rc]
        call append_dec16
        mov si, msg_l2_geomis
        call append_str
        mov eax, [geo_mis]
        call append_dec32
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line3
        call append_str
        mov ax, [sres_rc]
        call append_dec16
        mov si, msg_l3_sget3
        call append_str
        mov ax, [sget3_rc]
        call append_dec16
        mov si, msg_l3_cfg2
        call append_str
        mov ax, [cfg2_rc]
        call append_dec16
        mov si, msg_l3_cs3
        call append_str
        mov ax, [cs3_rc]
        call append_dec16
        mov si, msg_l3_des
        call append_str
        mov ax, [des_rc]
        call append_dec16
        mov si, msg_l3_rel1
        call append_str
        mov ax, [rel1_rc]
        call append_dec16
        mov si, msg_l3_set2
        call append_str
        mov ax, [set2_rc]
        call append_dec16
        mov si, msg_l3_sgetb
        call append_str
        mov ax, [sgetb_rc]
        call append_dec16
        mov si, msg_l3_sneg
        call append_str
        mov ax, [sneg_rc]
        call append_dec16
        mov si, msg_l3_sgeta
        call append_str
        mov ax, [sgeta_rc]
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
        jmp .release_a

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

; --- Build VbeModeDesc from the found mode (lfb_size left to caller) ---
build_mode_desc:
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
        mov ax, [sel_mode]
        or ax, 0x4000
        mov [mode_desc + 20], ax
        mov word [mode_desc + 22], 0
        ret

; --- CreateSurface (op 8) 64x32, flags 0. Returns AX=rc. ---
create_surface:
        mov word [create_req + 0], 64
        mov word [create_req + 2], 32
        mov dword [create_req + 4], 0
        mov dword [create_req + 8], 0
        mov dword [create_req + 12], 0
        mov ax, 8
        mov di, create_req
        call provider_call
        ret

; --- Remember the handle create_surface just returned ---
save_handle:
        mov eax, [create_req + 8]
        mov [surf_handle + 0], eax
        mov eax, [create_req + 12]
        mov [surf_handle + 4], eax
        mov byte [surf_live], 1
        ret

; --- Fill the op 7 payload: 16 words, 0xA000 + index ---
fill_upload_payload:
        push es
        push ds
        pop es
        xor edi, edi
        mov di, upload_packet + 16
        xor ecx, ecx
.fp:
        mov eax, ecx
        add eax, 0xA000
        a32 stosw
        inc ecx
        cmp ecx, 16
        jb .fp
        pop es
        ret

; --- Read back the geometry proof at the adopted 2048-byte pitch ---
; FillRect block (10..13, 5..6) must be solid 0x07E0; the upload
; block (100..107, 20..21) must match the payload word for word.
; Every mismatch increments geo_mis.
verify_geo:
        push es
        mov es, [lfb_sel]
        mov esi, 5                              ; y
.fy:
        mov eax, esi
        shl eax, 11                             ; y * 2048
        lea edi, [eax + 20]                     ; + x=10 at 2 bytes/px
        mov ebx, 10
.fx:
        cmp word [es:edi], 0x07E0
        je .fok
        inc dword [geo_mis]
.fok:
        add edi, 2
        inc ebx
        cmp ebx, 14
        jb .fx
        inc esi
        cmp esi, 7
        jb .fy
        mov esi, 20                             ; y
.uy:
        mov eax, esi
        shl eax, 11
        lea edi, [eax + 200]                    ; + x=100 at 2 bytes/px
        xor ebx, ebx                            ; column
.ux:
        mov eax, esi
        sub eax, 20
        shl eax, 3
        add eax, ebx
        add eax, 0xA000
        cmp ax, [es:edi]
        je .uok
        inc dword [geo_mis]
.uok:
        add edi, 2
        inc ebx
        cmp ebx, 8
        jb .ux
        inc esi
        cmp esi, 22
        jb .uy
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
scan_cap:       db 0
surf_live:      db 0
lfb_active:     db 0
abi_version:    dd 0
act_bytes:      dd 0
act_pixels:     dd 0
geo_mis:        dd 0
surf_handle:    times 8 db 0
; Result codes start at FFFFh so the log distinguishes "op not run"
; (skipped by a branch) from a genuine rc of 0.
cfg_rc:         dw 0xFFFF
cs1_rc:         dw 0xFFFF
sget_rc:        dw 0xFFFF
sset_rc:        dw 0xFFFF
sget2_rc:       dw 0xFFFF
cs2_rc:         dw 0xFFFF
fill_rc:        dw 0xFFFF
up_rc:          dw 0xFFFF
sres_rc:        dw 0xFFFF
sget3_rc:       dw 0xFFFF
cfg2_rc:        dw 0xFFFF
cs3_rc:         dw 0xFFFF
des_rc:         dw 0xFFFF
rel1_rc:        dw 0xFFFF
set2_rc:        dw 0xFFFF
sgetb_rc:       dw 0xFFFF
sneg_rc:        dw 0xFFFF
sgeta_rc:       dw 0xFFFF
rel_rc:         dw 0xFFFF
fail_count:     dw 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
arena_req:      times 12 db 0
create_req:     times 16 db 0
destroy_req:    times 8 db 0
fill_req:       times 16 db 0
upload_packet:  times 48 db 0                   ; 16-byte header + 32 payload
sl_set_req:     times 16 db 0
sl_get_req:     times 20 db 0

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
lfb_lin:        dd 0
lfb_sel:        dw 0

msg_no_provider: db 'VBESCAN: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBESCAN: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBESCAN: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBESCAN: unsupported ABI version (need 1.3+)', 13, 10, '$'
msg_no_mode:    db 'VBESCAN: no 800x600x16 RGB565 LFB mode or aperture too small', 13, 10, '$'
msg_no_dpmi:    db 'VBESCAN: no 32-bit DPMI host', 13, 10, '$'
msg_map_fail:   db 'VBESCAN: LFB physical mapping failed', 13, 10, '$'
msg_sel_fail:   db 'VBESCAN: LFB selector setup failed', 13, 10, '$'
msg_mode_fail:  db 'VBESCAN: VBE mode switch failed', 13, 10, '$'
msg_line1:      db 'VBESCAN mode=$'
msg_l1_rs:      db ' red_shift=$'
msg_l1_backend: db ' backend=$'
msg_l1_abi:     db ' abi=$'
msg_l1_aperture: db ' aperture=$'
msg_l1_trident: db ' trident=$'
msg_line2:      db 'VBESCAN cfg=$'
msg_l2_scap:    db ' scap=$'
msg_l2_cs1:     db ' cs1=$'
msg_l2_sget:    db ' sget=$'
msg_l2_sset:    db ' sset=$'
msg_l2_actb:    db ' actb=$'
msg_l2_actp:    db ' actp=$'
msg_l2_sget2:   db ' sget2=$'
msg_l2_cs2:     db ' cs2=$'
msg_l2_fill:    db ' fill=$'
msg_l2_up:      db ' up=$'
msg_l2_geomis:  db ' geomis=$'
msg_line3:      db 'VBESCAN sres=$'
msg_l3_sget3:   db ' sget3=$'
msg_l3_cfg2:    db ' cfg2=$'
msg_l3_cs3:     db ' cs3=$'
msg_l3_des:     db ' des=$'
msg_l3_rel1:    db ' rel1=$'
msg_l3_set2:    db ' set2=$'
msg_l3_sgetb:   db ' sgetb=$'
msg_l3_sneg:    db ' sneg=$'
msg_l3_sgeta:   db ' sgeta=$'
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
