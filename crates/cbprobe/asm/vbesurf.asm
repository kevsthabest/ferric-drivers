; =============================================================================
; VBESURF.COM - VBE.JLM v1.1 surface ops (8-12) dispatched-path test
; =============================================================================
; Usage:
;   VBESURF    Discover VBE.JLM (DDB 0xFD04), require ABI 1.1+, switch
;              to 800x600x16 RGB565 LFB, SetLfb with the full aperture,
;              ConfigureArena, CreateSurface, UploadSurface a 64x32
;              coordinate pattern, BlitSurface it to the visible
;              frame, verify readback plus the untouched 1-pixel
;              border, require STALE_HANDLE for a forged handle and
;              for the destroyed handle, ReleaseHw, restore text mode.
;
; Why this exists: the Phase 2 surface ops were proven at host level
; (arena unit tests) and in the provider's dispatch tests, but no
; client had ever driven them through the JLM dispatch surface end
; to end. This client is that proof, and it is backend-agnostic like
; VBEUPTST: under QEMU std VGA the software engine serves the ops,
; which is exactly the path ruling 8 (Phase 2 decisions) says must
; work - the cap bit promises functioning ops, not a hardware engine.
;
; ConfigureArena is attempted twice, deliberately. SeaBIOS (QEMU std
; VGA) reports OffScreenMemOffset=0 and OffScreenMemSize=0 for this
; mode (measured, VBEPROBE): firmware that reports no offscreen
; memory must be refused, so the verbatim attempt is expected to
; fail with INVALID_MODE (3) and the arena must stay unconfigured.
; The client then derives the region the way a client on such
; firmware has to: the offscreen region begins after the reserved
; scanout page set (page-rounded scanline size times the image-page
; count, where the firmware byte counts additional pages) and runs
; to the end of the mapped aperture. The driver still cross-checks
; every bound; the second attempt must succeed.
;
; Mode selection requires RedFieldPosition=11 (RGB565): an x16 mode
; whose red field sits at 10 is RGB555, which the driver keeps
; software-only by design (the VBESCRL lesson - its first silicon
; run silently tested the wrong engine for exactly this reason).
;
; Transport mirrors VBEUPTST: Ping/GetCaps in real mode via direct
; far calls, everything after the DPMI transition through the 0301h
; simulated real-mode far call, all buffers in conventional memory.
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
        ; 3. GetCaps (op 1): require rc=0 and ABI 1.1 or later (the
        ; surface ops do not exist in a v1.0 provider; failing here
        ; keeps a stale JLM from producing a confusing mid-test stop).
        mov di, caps_buf
        mov ax, 0x0001
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .caps_fail
        mov eax, [caps_buf]
        mov [abi_version], eax
        cmp eax, 0x00010001
        jb .abi_fail
        cmp eax, 0x00020000
        jae .abi_fail
        mov al, [caps_buf + 13]
        mov [backend_byte], al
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
        ; Geometry validation before any mapping or write (VBECTL
        ; checks, extended to the aperture): the visible frame must
        ; fit the aperture, the aperture must fit the ABI ceiling,
        ; and the derived arena must leave room for one surface.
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

        ; Derived arena geometry: one scanout page is the visible
        ; frame rounded up to whole pages; the reserved set is that
        ; page times the image-page count (firmware byte + 1).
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

        ; 9. ConfigureArena attempt A: the firmware fields verbatim.
        ; Firmware that reports no offscreen memory must be refused
        ; (fail-closed); any other outcome here is a driver bug.
        mov eax, [fw_offscreen]
        mov [arena_req + 0], eax
        movzx eax, word [fw_off_kib]
        shl eax, 10
        mov [arena_req + 4], eax
        mov ax, [image_pages]
        mov [arena_req + 8], ax
        mov word [arena_req + 10], 0
        mov ax, 12
        mov di, arena_req
        call provider_call
        mov [cfg_fw_rc], ax
        cmp dword [fw_offscreen], 0
        jne .cfg_a_done
        cmp word [fw_off_kib], 0
        jne .cfg_a_done
        test ax, ax
        jnz .cfg_a_done
        inc word [fail_count]                   ; zero arena accepted
.cfg_a_done:
        ; 10. ConfigureArena attempt B: derived region (see header).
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
        ; 11. GetCaps again: the surfaces cap bit is configuration
        ; state, so it must be set now that the arena is configured.
        mov di, caps_buf
        mov ax, 0x0001
        call provider_call
        test ax, ax
        jnz .caps2_fail
        test dword [caps_buf + 4], 0x100        ; VBE_CAP_SURFACES = 1<<8
        jz .caps2_fail
        mov byte [surfaces_cap], 1
        jmp .create
.caps2_fail:
        inc word [fail_count]
        jmp .release
.create:
        ; 12. CreateSurface (op 8): 64x32, flags 0. The handle is
        ; returned in the request block itself (offset 8).
        mov word [create_req + 0], 64
        mov word [create_req + 2], 32
        mov dword [create_req + 4], 0
        mov dword [create_req + 8], 0
        mov dword [create_req + 12], 0
        mov ax, 8
        mov di, create_req
        call provider_call
        mov [create_rc], ax
        test ax, ax
        jnz .create_fail
        mov eax, [create_req + 8]
        mov [handle_lo], eax
        mov eax, [create_req + 12]
        mov [handle_hi], eax
        or eax, [handle_lo]
        jz .create_fail
        mov byte [handle_ok], 1
        jmp .upload
.create_fail:
        inc word [fail_count]
        jmp .release
.upload:
        ; 13. Build the UploadSurface packet: 24-byte header plus
        ; the full 64x32 surface as packed payload (4096 bytes,
        ; exactly the ABI payload ceiling).
        mov eax, [handle_lo]
        mov [upload_packet + 0], eax
        mov eax, [handle_hi]
        mov [upload_packet + 4], eax
        mov word [upload_packet + 8], 0
        mov word [upload_packet + 10], 0
        mov word [upload_packet + 12], 64
        mov word [upload_packet + 14], 32
        mov dword [upload_packet + 16], 4096
        mov dword [upload_packet + 20], 0
        call fill_payload

        ; 14. Seed the blit destination block plus its 1-pixel
        ; border with the background pattern via the LFB.
        call seed_block

        ; 15. UploadSurface (op 11)
        mov ax, 11
        mov di, upload_packet
        call provider_call
        mov [upload_rc], ax
        test ax, ax
        jz .blit
        inc word [fail_count]
        jmp .destroy
.blit:
        ; 16. BlitSurface (op 10): surface (0,0) 64x32 to visible
        ; (100,100), straight copy.
        call build_blit_req
        mov ax, 10
        mov di, blit_req
        call provider_call
        mov [blit_rc], ax
        test ax, ax
        jz .verify
        inc word [fail_count]
        jmp .stale
.verify:
        ; 17. Readback: destination holds the surface pattern, the
        ; border still holds the background pattern.
        call verify_block
.stale:
        ; 18. Forged handle: the real handle with its serial bumped
        ; (handles pack as (serial << 8) | slot) must be refused
        ; with STALE_HANDLE (9) before any pixel moves.
        call build_blit_req
        add dword [blit_req + 0], 0x100
        mov ax, 10
        mov di, blit_req
        call provider_call
        mov [stale_rc], ax
        cmp ax, 9
        je .destroy
        inc word [fail_count]
.destroy:
        ; 19. DestroySurface (op 9)
        cmp byte [handle_ok], 0
        je .release
        mov eax, [handle_lo]
        mov [destroy_req + 0], eax
        mov eax, [handle_hi]
        mov [destroy_req + 4], eax
        mov ax, 9
        mov di, destroy_req
        call provider_call
        mov [destroy_rc], ax
        test ax, ax
        jz .reuse
        inc word [fail_count]
        jmp .release
.reuse:
        ; 20. The destroyed handle is dead: the same blit must now
        ; fail with STALE_HANDLE (9).
        call build_blit_req
        mov ax, 10
        mov di, blit_req
        call provider_call
        mov [reuse_rc], ax
        cmp ax, 9
        je .release
        inc word [fail_count]
        jmp .release

.setlfb_fail:
        inc word [fail_count]
        jmp .restore_text

.release:
        ; 21. ReleaseHw (op 6) before the INT 10h text restore
        cmp byte [lfb_active], 0
        je .restore_text
        mov ax, 6
        xor di, di
        call provider_call
        mov [release_rc], ax
        test ax, ax
        jz .restore_text
        inc word [fail_count]
        jmp .restore_text

.restore_text:
        ; 22. Restore 80x25 text mode (INT 10h AX=0003h) via DPMI RM int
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

        ; 23. Print the two summary lines and exit with the verdict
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
        mov si, msg_l1_fw_off
        call append_str
        mov eax, [fw_offscreen]
        call append_dec32
        mov si, msg_l1_fw_kib
        call append_str
        mov ax, [fw_off_kib]
        call append_dec16
        mov si, msg_l1_fw_pages
        call append_str
        movzx ax, byte [fw_pages_raw]
        call append_dec16
        mov si, msg_l1_aperture
        call append_str
        mov eax, [aperture]
        call append_dec32
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line2
        call append_str
        mov ax, [cfg_fw_rc]
        call append_dec16
        mov si, msg_l2_cfg
        call append_str
        mov ax, [cfg_rc]
        call append_dec16
        mov si, msg_l2_cap
        call append_str
        movzx ax, byte [surfaces_cap]
        call append_dec16
        mov si, msg_l2_create
        call append_str
        mov ax, [create_rc]
        call append_dec16
        mov si, msg_l2_handle
        call append_str
        movzx ax, byte [handle_ok]
        call append_dec16
        mov si, msg_l2_upload
        call append_str
        mov ax, [upload_rc]
        call append_dec16
        mov si, msg_l2_blit
        call append_str
        mov ax, [blit_rc]
        call append_dec16
        mov si, msg_l2_mismatch
        call append_str
        mov eax, [mismatch_count]
        call append_dec32
        mov si, msg_l2_stale
        call append_str
        mov ax, [stale_rc]
        call append_dec16
        mov si, msg_l2_destroy
        call append_str
        mov ax, [destroy_rc]
        call append_dec16
        mov si, msg_l2_reuse
        call append_str
        mov ax, [reuse_rc]
        call append_dec16
        mov si, msg_l2_release
        call append_str
        mov ax, [release_rc]
        call append_dec16
        mov si, msg_l2_failures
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
        cmp dword [mismatch_count], 0
        jne .exit
        mov ax, 0x4C00
.exit:
        int 0x21

.no_dpmi:
        mov si, msg_no_dpmi
        call print_str_rm
        mov ax, 0x4C03
        int 0x21

.pm_map_fail:
        mov dx, msg_map_fail
        call print_str_pm
        mov ax, 0x4C04
        int 0x21

.pm_sel_fail:
        mov dx, msg_sel_fail
        call print_str_pm
        mov ax, 0x4C04
        int 0x21

.pm_mode_fail:
        mov dx, msg_mode_fail
        call print_str_pm
        mov ax, 0x4C05
        int 0x21

; --- Real-mode helper: find the 800x600x16 RGB565 LFB mode ---
; Mirrors VBEUPTST's finder, plus the RGB565 requirement (red field
; at 11) from the VBESCRL lesson, and captures the firmware
; offscreen fields of the winning mode for ConfigureArena.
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

; --- Build the BlitSurface request for the live handle ---
build_blit_req:
        mov eax, [handle_lo]
        mov [blit_req + 0], eax
        mov eax, [handle_hi]
        mov [blit_req + 4], eax
        mov word [blit_req + 8], 0              ; src_x
        mov word [blit_req + 10], 0             ; src_y
        mov word [blit_req + 12], 100           ; dst_x
        mov word [blit_req + 14], 100           ; dst_y
        mov word [blit_req + 16], 64            ; w
        mov word [blit_req + 18], 32            ; h
        mov dword [blit_req + 20], 0xCC         ; VBE_ROP_SRCCOPY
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

; --- Background pattern, coordinate-derived (VBEUPTST 16bpp form) ---
; Input EAX=x, EDX=y; output EAX. Never derived from VRAM contents.
bg_pattern:
        imul edx, edx, 257
        xor eax, edx
        xor eax, 0x1234
        ret

; --- Surface pattern: distinct from bg_pattern at every coordinate ---
; (bg high byte is y^0x12, this one is y^0x5A, so they can never agree.)
surf_pattern:
        shl edx, 8
        or eax, edx
        xor eax, 0x5A5A
        ret

; --- Fill the packet payload with surf_pattern over (0..63, 0..31) ---
fill_payload:
        push es
        push ds
        pop es
        xor edi, edi
        mov di, upload_packet + 24
        mov esi, 0
.row:
        mov ebx, 0
.pixel:
        mov eax, ebx
        mov edx, esi
        call surf_pattern
        a32 stosw
        inc ebx
        cmp ebx, 64
        jb .pixel
        inc esi
        cmp esi, 32
        jb .row
        pop es
        ret

; --- Seed the 66x34 block (99..164, 99..132) with bg_pattern ---
seed_block:
        push es
        mov es, [lfb_sel]
        mov esi, 99
.row:
        mov eax, esi
        movzx edx, word [sel_pitch]
        mul edx
        mov edi, eax
        add edi, 198                            ; x=99 at 2 bytes/pixel
        mov ebx, 99
.pixel:
        mov eax, ebx
        mov edx, esi
        call bg_pattern
        a32 stosw
        inc ebx
        cmp ebx, 165
        jb .pixel
        inc esi
        cmp esi, 133
        jb .row
        pop es
        ret

; --- Verify the 66x34 block: surface pattern inside the 64x32 ---
; --- destination, background pattern on the border.          ---
verify_block:
        push es
        mov es, [lfb_sel]
        mov esi, 99
.row:
        mov eax, esi
        movzx edx, word [sel_pitch]
        mul edx
        mov edi, eax
        add edi, 198
        mov ebx, 99
.pixel:
        cmp ebx, 100
        jb .bg
        cmp ebx, 164
        jae .bg
        cmp esi, 100
        jb .bg
        cmp esi, 132
        jae .bg
        mov eax, ebx
        sub eax, 100
        mov edx, esi
        sub edx, 100
        call surf_pattern
        jmp .compare
.bg:
        mov eax, ebx
        mov edx, esi
        call bg_pattern
.compare:
        cmp ax, [es:edi]
        je .next
        inc dword [mismatch_count]
.next:
        lea edi, [edi + 2]
        inc ebx
        cmp ebx, 165
        jb .pixel
        inc esi
        cmp esi, 133
        jb .row
        pop es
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
surfaces_cap:   db 0
handle_ok:      db 0
lfb_active:     db 0
abi_version:    dd 0
cfg_fw_rc:      dw 0
cfg_rc:         dw 0
create_rc:      dw 0
upload_rc:      dw 0
blit_rc:        dw 0
stale_rc:       dw 0
destroy_rc:     dw 0
reuse_rc:       dw 0
release_rc:     dw 0
fail_count:     dw 0
mismatch_count: dd 0
handle_lo:      dd 0
handle_hi:      dd 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
arena_req:      times 12 db 0
create_req:     times 16 db 0
destroy_req:    times 8 db 0
blit_req:       times 24 db 0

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
lfb_lin:        dd 0
lfb_sel:        dw 0

dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0

msg_no_provider: db 'VBESURF: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBESURF: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBESURF: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBESURF: unsupported ABI version (need 1.1+)', 13, 10, '$'
msg_no_mode:    db 'VBESURF: no 800x600x16 RGB565 LFB mode or aperture too small', 13, 10, '$'
msg_no_dpmi:    db 'VBESURF: no 32-bit DPMI host', 13, 10, '$'
msg_map_fail:   db 'VBESURF: DPMI LFB mapping failed', 13, 10, '$'
msg_sel_fail:   db 'VBESURF: DPMI selector setup failed', 13, 10, '$'
msg_mode_fail:  db 'VBESURF: VBE mode switch failed', 13, 10, '$'
msg_line1:      db 'VBESURF mode=$'
msg_l1_rs:      db ' red_shift=$'
msg_l1_backend: db ' backend=$'
msg_l1_abi:     db ' abi=$'
msg_l1_fw_off:  db ' fw_off=$'
msg_l1_fw_kib:  db ' fw_kib=$'
msg_l1_fw_pages: db ' fw_pages=$'
msg_l1_aperture: db ' aperture=$'
msg_line2:      db 'VBESURF cfg_fw_rc=$'
msg_l2_cfg:     db ' cfg_rc=$'
msg_l2_cap:     db ' surfaces_cap=$'
msg_l2_create:  db ' create_rc=$'
msg_l2_handle:  db ' handle_ok=$'
msg_l2_upload:  db ' upload_rc=$'
msg_l2_blit:    db ' blit_rc=$'
msg_l2_mismatch: db ' mismatches=$'
msg_l2_stale:   db ' stale_rc=$'
msg_l2_destroy: db ' destroy_rc=$'
msg_l2_reuse:   db ' reuse_rc=$'
msg_l2_release: db ' release_rc=$'
msg_l2_failures: db ' failures=$'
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

        align 4
upload_packet:  times 4120 db 0                 ; 24-byte header + 4096 payload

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
