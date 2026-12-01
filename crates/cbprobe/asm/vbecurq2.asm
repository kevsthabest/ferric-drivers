; =============================================================================
; VBECURQ2.COM - VBE.JLM v1.2 cursor audit: the ConfigureArena offset ladder
; =============================================================================
; Usage:
;   VBECURQ2   Discover VBE.JLM (DDB 0xFD04), require ABI 1.2+,
;              switch to 800x600x16 RGB565 LFB, SetLfb with the full
;              aperture, then walk a ladder of ConfigureArena
;              offsets - 1, 2, 3, then 4 mode pages (a mode page is
;              pitch*height = 960,000 bytes here) - reading the cap
;              bits after every accepted configuration. The first
;              configuration advertising VBE_CAP_HW_CURSOR (bit 9)
;              runs VBECURQ's full cursor sequence unchanged. If no
;              ladder offset offers the bit, finish with the
;              original top-derived configuration as a control and
;              run VBECURQ's single probe acquire there. The silicon
;              runner redirects this client's output to VCURQ2.LOG,
;              in the RUNVQ idiom (client > logfile).
;
; Why this exists: VBECURQ configures the arena with the derived
; region at the TOP of the 16 MiB aperture (offset 16,363,520),
; because the BIOS reports its offscreen offset/size as zero and
; the derivation anchors the region against the aperture's end.
; On silicon that configuration succeeded - but the cursor cap
; bit stayed clear: the driver's cursor reservation (1,024 bytes,
; 1024-aligned, ending below CURSOR_LIMIT = 4 MiB - 4,096) must
; lie inside the configured arena, and the top region holds no
; sub-limit space at all. VBECURQ took the designed degrade path
; (probe acquire refused NOT_CONFIGURED, failures=0) and the
; cursor sequence has still never run on hardware.
;
; The open question this client answers is narrow: will the
; driver accept a ConfigureArena whose offset is LOW - just past
; the scanout pages? ConfigureArena validates the offset against
; the driver's scanout_end, whose value on the real Trident BIOS
; is unknown (the top offset being accepted only proves it is no
; higher than 16,363,520). If a low offset is accepted, the
; region spans the cursor limit and the reservation fits. If
; every low offset is refused, the driver's scanout reservation
; consumes the low aperture and no client-side configuration can
; place the reservation - that outcome needs a driver-side
; design amendment, not a different client.
;
; Ladder discipline: every attempt is printed as it happens (so a
; hang mid-ladder still leaves a usable log), with the cap bits
; whenever the configure was accepted. A refusal is the probe's
; data, not a failure, and the ladder climbs on. A successful
; configure replaces the previous one (the driver's ConfigureArena
; contract: validate, tear down, configure, reserve), so the
; configuration in force when the ladder stops is the last one
; accepted. The control configuration is the exact region
; VBECURQ used on silicon (413,696 bytes anchored at the aperture
; end), re-attempted after the ladder: its acceptance with the
; cursor bit still clear and the probe acquire still refused is
; what makes a negative ladder result self-verifying instead of
; a client bug suspect. If the control itself were refused, that
; would contradict the recorded silicon behaviour of the same
; driver build, so it IS counted as a failure.
;
; The full cursor sequence and the probe acquire below are
; VBECURQ's, unchanged: acquire, second acquire (must answer
; BUSY), move, show, timed visible pauses for the operator (about
; 3 s after the first show, 2 s after the recolour, 1 s hidden,
; 2 s shown again), move, recolour, hide, show, release, acquire
; again, release, ReleaseHw. The cursor image is VBECURQ's bold
; plus-sign cross with a border frame, both bitplanes carrying
; the same bitmap (see vbecurq.asm for why the pattern is built
; robust to the plane order). Cap-bit discipline is likewise
; inherited: the sequence runs only where the cap bit is set;
; where it is clear, one probe acquire must be refused
; fail-closed (NOT_CONFIGURED or UNSUPPORTED) - success without
; the bit, or any other code, counts as a failure.
;
; Mode selection requires RedFieldPosition=11 (RGB565): an x16
; mode whose red field sits at 10 is RGB555, which the driver
; keeps software-only by design (the VBESCRL lesson).
;
; Transport mirrors VBESURF: Ping/GetCaps in real mode via direct
; far calls, everything after the DPMI transition through the
; 0301h simulated real-mode far call, all buffers in conventional
; memory. The visible pauses read the BIOS tick count (INT 1Ah
; AH=00h) through the same DPMI real-mode interrupt helper.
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
        ; 3. GetCaps (op 1): require rc=0 and ABI 1.2 or later (the
        ; cursor ops do not exist in a v1.0/v1.1 provider; failing
        ; here keeps a stale JLM from producing a confusing stop).
        mov di, caps_buf
        mov ax, 0x0001
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .caps_fail
        mov eax, [caps_buf]
        mov [abi_version], eax
        cmp eax, 0x00010002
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
        ; Geometry validation before any mapping or write (VBESURF
        ; checks): the visible frame must fit the aperture, and
        ; the aperture must fit the ABI ceiling and the ladder.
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

        ; The image-page count every ConfigureArena request below
        ; carries (the firmware byte + 1), exactly as VBECURQ
        ; passes it: the ladder varies offset and size only, so
        ; each attempt asks the driver to validate against the
        ; same scanout reservation this count implies.
        movzx edx, byte [fw_pages_raw]
        inc edx
        mov [image_pages], dx

        ; Ladder feasibility: the highest ladder offset plus one
        ; minimum arena must fit inside the aperture, or there is
        ; nothing to probe.
        cmp dword [aperture], 3891200           ; 3,840,000 + 51,200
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

        ; 9. Print the log header line now, while every field is
        ; at hand: the ladder below prints each attempt as it
        ; happens, and this line has to precede them. Then paint
        ; the visible frame a solid dark blue so a cursor shows
        ; against a known background, and build the cursor image
        ; (both bitplanes carry the same bitmap).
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
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm
        call fill_visible
        call fill_cursor_image

        ; 10. The ConfigureArena ladder: offsets of 1, 2, 3, then
        ; 4 mode pages, each spanning to the end of the aperture.
        ; An accepted configuration replaces the previous one, so
        ; the ladder can climb past configurations that hold no
        ; cursor reservation; it stops at the first one whose cap
        ; bits offer the cursor.
        mov byte [ladder_idx], 0
.ladder_loop:
        movzx bx, byte [ladder_idx]
        cmp bx, 4
        jae .ladder_exhausted
        shl bx, 2
        mov eax, [ladder_offsets + bx]
        mov [arena_offset], eax
        mov edx, [aperture]
        sub edx, eax
        mov [arena_size], edx
        mov si, msg_try_prefix
        call attempt_configure
        cmp ax, 2
        je .release
        cmp ax, 0
        jne .ladder_next
        cmp byte [cursor_cap], 1
        je .cursor_seq
.ladder_next:
        inc byte [ladder_idx]
        jmp .ladder_loop
.ladder_exhausted:
        ; 11. Control attempt: the exact configuration VBECURQ
        ; used on silicon - 413,696 bytes anchored at the end of
        ; the aperture - re-attempted after the ladder. Its
        ; recorded behaviour there (accepted, cursor bit clear,
        ; probe acquire refused NOT_CONFIGURED) is the baseline a
        ; negative ladder result is checked against; a refusal
        ; here would contradict that record, so unlike a ladder
        ; refusal it counts as a failure. If the bit were somehow
        ; set here, the configuration is audited like any other:
        ; the full sequence runs.
        mov eax, [aperture]
        sub eax, CONTROL_SIZE
        mov [arena_offset], eax
        mov dword [arena_size], CONTROL_SIZE
        mov si, msg_ctl_prefix
        call attempt_configure
        cmp ax, 2
        je .release
        cmp ax, 0
        je .control_configured
        inc word [fail_count]
        jmp .release
.control_configured:
        cmp byte [cursor_cap], 1
        je .cursor_seq
        jmp .cursor_probe

.cursor_seq:
        ; 12. CursorAcquire (op 0x0D): magenta foreground, cyan
        ; background, hotspot (0,0) - the ABI takes the position
        ; post-hotspot, and this client's moves are its top-left.
        mov dword [acquire_packet + 0], 0x00FF00FF
        mov dword [acquire_packet + 4], 0x0000FFFF
        mov dword [acquire_packet + 8], 0
        mov ax, 13
        mov di, acquire_packet
        call provider_call
        mov [acq_rc], ax
        test ax, ax
        jz .acq_ok
        inc word [fail_count]
        jmp .release
.acq_ok:
        ; 13. Second acquire while the session is held: the driver
        ; must answer BUSY (8) and change nothing.
        mov ax, 13
        mov di, acquire_packet
        call provider_call
        mov [acq2_rc], ax
        cmp ax, 8
        je .move1
        inc word [fail_count]
.move1:
        ; 14. CursorMove (op 0x10) to (100,100); moving also shows.
        mov dword [move_req + 0], 100
        mov dword [move_req + 4], 100
        mov dword [move_req + 8], 0
        mov ax, 16
        mov di, move_req
        call provider_call
        mov [move_rc], ax
        test ax, ax
        jz .show1
        inc word [fail_count]
.show1:
        ; 15. CursorShow (op 0x11), then about 3 s visible so the
        ; operator can see the cross at (100,100).
        mov ax, 17
        xor di, di
        call provider_call
        mov [show_rc], ax
        test ax, ax
        jz .wait1
        inc word [fail_count]
.wait1:
        mov ax, 55                              ; ~3 s at 18.2 Hz
        call wait_ticks
        ; 16. CursorMove to (400,300).
        mov dword [move_req + 0], 400
        mov dword [move_req + 4], 300
        mov dword [move_req + 8], 0
        mov ax, 16
        mov di, move_req
        call provider_call
        mov [move2_rc], ax
        test ax, ax
        jz .colors
        inc word [fail_count]
.colors:
        ; 17. CursorSetColors (op 0x0F): yellow foreground, blue
        ; background; then about 2 s so the operator sees the change.
        mov dword [colors_req + 0], 0x00FFFF00
        mov dword [colors_req + 4], 0x000000FF
        mov dword [colors_req + 8], 0
        mov ax, 15
        mov di, colors_req
        call provider_call
        mov [colors_rc], ax
        test ax, ax
        jz .wait2
        inc word [fail_count]
.wait2:
        mov ax, 36                              ; ~2 s
        call wait_ticks
        ; 18. CursorHide (op 0x12); about 1 s hidden.
        mov ax, 18
        xor di, di
        call provider_call
        mov [hide_rc], ax
        test ax, ax
        jz .wait3
        inc word [fail_count]
.wait3:
        mov ax, 18                              ; ~1 s
        call wait_ticks
        ; 19. CursorShow again; about 2 s visible at (400,300).
        mov ax, 17
        xor di, di
        call provider_call
        mov [show2_rc], ax
        test ax, ax
        jz .wait4
        inc word [fail_count]
.wait4:
        mov ax, 36                              ; ~2 s
        call wait_ticks
        ; 20. CursorRelease (op 0x13): registers restored.
        mov ax, 19
        xor di, di
        call provider_call
        mov [rel_rc], ax
        test ax, ax
        jz .acq3
        inc word [fail_count]
.acq3:
        ; 21. Acquire again after release: a fresh session must be
        ; grantable immediately (no leaked held state).
        mov ax, 13
        mov di, acquire_packet
        call provider_call
        mov [acq3_rc], ax
        test ax, ax
        jz .rel2
        inc word [fail_count]
        jmp .release
.rel2:
        ; 22. Release the second session.
        mov ax, 19
        xor di, di
        call provider_call
        mov [rel2_rc], ax
        test ax, ax
        jz .release
        inc word [fail_count]
        jmp .release

.cursor_probe:
        ; Cap bit clear: one probe acquire, which must be refused
        ; fail-closed - NOT_CONFIGURED (2) when the arena holds no
        ; cursor reservation, UNSUPPORTED (6) when no Trident is
        ; probed. Success here would mean the caps bit lies; any
        ; other code is off-contract. Neither is a client failure
        ; of the designed path, so failures only grows off-contract.
        mov dword [acquire_packet + 0], 0x00FF00FF
        mov dword [acquire_packet + 4], 0x0000FFFF
        mov dword [acquire_packet + 8], 0
        mov ax, 13
        mov di, acquire_packet
        call provider_call
        mov [acq_rc], ax
        cmp ax, 2
        je .release
        cmp ax, 6
        je .release
        inc word [fail_count]
        jmp .release

.setlfb_fail:
        inc word [fail_count]
        jmp .restore_text

.release:
        ; 23. ReleaseHw (op 6) before the INT 10h text restore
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

        ; 25. Print the summary line (the header line went out at
        ; step 9, ahead of the ladder attempts), then the DONE
        ; line, and exit with the verdict.
        mov di, out_buf
        mov si, msg_line2
        call append_str
        mov ax, [cfg_rc]
        call append_dec16
        mov si, msg_l2_cap
        call append_str
        movzx ax, byte [cursor_cap]
        call append_dec16
        mov si, msg_l2_acq
        call append_str
        mov ax, [acq_rc]
        call append_dec16
        mov si, msg_l2_acq2
        call append_str
        mov ax, [acq2_rc]
        call append_dec16
        mov si, msg_l2_move
        call append_str
        mov ax, [move_rc]
        call append_dec16
        mov si, msg_l2_show
        call append_str
        mov ax, [show_rc]
        call append_dec16
        mov si, msg_l2_move2
        call append_str
        mov ax, [move2_rc]
        call append_dec16
        mov si, msg_l2_colors
        call append_str
        mov ax, [colors_rc]
        call append_dec16
        mov si, msg_l2_hide
        call append_str
        mov ax, [hide_rc]
        call append_dec16
        mov si, msg_l2_show2
        call append_str
        mov ax, [show2_rc]
        call append_dec16
        mov si, msg_l2_rel
        call append_str
        mov ax, [rel_rc]
        call append_dec16
        mov si, msg_l2_acq3
        call append_str
        mov ax, [acq3_rc]
        call append_dec16
        mov si, msg_l2_rel2
        call append_str
        mov ax, [rel2_rc]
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

        mov di, out_buf
        mov si, msg_done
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

; --- Read the caps block and extract the Phase 2/3 cap bits ---
; Returns AX = provider rc. On rc=0, surfaces_cap / cursor_cap
; hold VBE_CAP_SURFACES (bit 8) and VBE_CAP_HW_CURSOR (bit 9):
; both are configuration state, so they can only be read after a
; ConfigureArena has succeeded.
read_caps:
        mov di, caps_buf
        mov ax, 0x0001
        call provider_call
        test ax, ax
        jnz .rc_done
        mov byte [surfaces_cap], 0
        mov byte [cursor_cap], 0
        test dword [caps_buf + 4], 0x100        ; VBE_CAP_SURFACES = 1<<8
        jz .no_surf
        mov byte [surfaces_cap], 1
.no_surf:
        test dword [caps_buf + 4], 0x200        ; VBE_CAP_HW_CURSOR = 1<<9
        jz .rc_done
        mov byte [cursor_cap], 1
.rc_done:
        ret

; --- One ConfigureArena attempt against [arena_offset]/[arena_size] ---
; SI = the attempt line's prefix (ladder or control). The attempt
; line is always printed, with the cap bits appended when the
; configure succeeded and the caps could be read. Returns:
;   AX=0  configured; surfaces_cap / cursor_cap are valid
;   AX=1  refused (any nonzero rc other than the FFFFh transport
;         sentinel): the refusal is the probe's data, so no
;         failure is counted here - the caller decides what a
;         refusal means for its attempt
;   AX=2  fatal (transport failure, or GetCaps failed after a
;         successful configure): a failure has been counted and
;         the run must stop, because nothing later could be
;         trusted to describe the driver
attempt_configure:
        mov [att_prefix], si
        mov byte [att_caps_valid], 0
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
        cmp ax, 0xFFFF
        je .att_fatal
        test ax, ax
        jnz .att_refused
        call read_caps
        test ax, ax
        jnz .att_fatal
        mov byte [att_caps_valid], 1
        call print_attempt_line
        xor ax, ax
        ret
.att_refused:
        call print_attempt_line
        mov ax, 1
        ret
.att_fatal:
        inc word [fail_count]
        call print_attempt_line
        mov ax, 2
        ret

; --- Print one attempt line from the attempt state ---
; The cap fields appear only when att_caps_valid is set, so a
; refused or half-completed attempt never prints caps it did not
; actually read.
print_attempt_line:
        mov di, out_buf
        mov si, [att_prefix]
        call append_str
        mov eax, [arena_offset]
        call append_dec32
        mov si, msg_att_cfg
        call append_str
        mov ax, [cfg_rc]
        call append_dec16
        cmp byte [att_caps_valid], 0
        je .no_caps
        mov si, msg_att_surf
        call append_str
        movzx ax, byte [surfaces_cap]
        call append_dec16
        mov si, msg_att_cap
        call append_str
        movzx ax, byte [cursor_cap]
        call append_dec16
.no_caps:
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm
        ret

; --- Fill the visible frame with solid dark blue (RGB565 0x0010) ---
; A known background matters: the operator must be able to tell the
; hardware cursor apart from whatever the mode switch left in VRAM.
fill_visible:
        push es
        mov es, [lfb_sel]
        mov ecx, [fb_size]
        shr ecx, 2
        mov eax, 0x00100010                     ; two dark-blue pixels
        xor edi, edi
        a32 rep stosd
        pop es
        ret

; --- Cursor pixel predicate: EDX=x, ESI=y -> CF=1 when lit ---
; Lit = the plus-sign cross (16-pixel arms through the centre) or
; the 4-pixel border frame. Registers preserved; flags are the result.
pixel_on:
        cmp edx, 4
        jb .on
        cmp edx, 60
        jae .on
        cmp edx, 24
        jb .check_y
        cmp edx, 40
        jb .on
.check_y:
        cmp esi, 4
        jb .on
        cmp esi, 60
        jae .on
        cmp esi, 24
        jb .off
        cmp esi, 40
        jb .on
.off:
        clc
        ret
.on:
        stc
        ret

; --- Build the 1024-byte cursor image ---
; Each row is 16 bytes: two 8-byte planes, and both planes receive
; the same bitmap (see the header for why). MSB-first within a byte.
fill_cursor_image:
        push es
        push ds
        pop es
        xor edi, edi
        mov di, cursor_image
        xor esi, esi                            ; y
.y_loop:
        xor ebx, ebx                            ; byte group 0..7
.g_loop:
        xor eax, eax                            ; byte accumulator
        mov ecx, 8                              ; bit counter 8..1
.b_loop:
        shl al, 1
        mov edx, ebx
        shl edx, 3
        add edx, 8
        sub edx, ecx                            ; x = group*8 + (8 - counter)
        call pixel_on
        jnc .no_bit
        or al, 1
.no_bit:
        loop .b_loop
        mov [edi + ebx], al
        mov [edi + ebx + 8], al
        inc ebx
        cmp ebx, 8
        jb .g_loop
        add edi, 16
        inc esi
        cmp esi, 64
        jb .y_loop
        pop es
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
; Size of the control configuration: the region VBECURQ used on
; silicon, anchored at the end of the aperture.
CONTROL_SIZE    equ 413696
vbejlm_off:     dw 0
vbejlm_seg:     dw 0
backend_byte:   db 0
cursor_cap:     db 0
surfaces_cap:   db 0
ladder_idx:     db 0
att_caps_valid: db 0
att_prefix:     dw 0
lfb_active:     db 0
; The ladder offsets: 1, 2, 3, then 4 mode pages of 960,000
; bytes (pitch*height for 800x600x16 at pitch 1600).
ladder_offsets: dd 960000, 1920000, 2880000, 3840000
abi_version:    dd 0
; Result codes start at FFFFh so the log distinguishes "op not run"
; (skipped by the cap-bit branch) from a genuine rc of 0.
cfg_rc:         dw 0xFFFF
acq_rc:         dw 0xFFFF
acq2_rc:        dw 0xFFFF
move_rc:        dw 0xFFFF
show_rc:        dw 0xFFFF
move2_rc:       dw 0xFFFF
colors_rc:      dw 0xFFFF
hide_rc:        dw 0xFFFF
show2_rc:       dw 0xFFFF
rel_rc:         dw 0xFFFF
acq3_rc:        dw 0xFFFF
rel2_rc:        dw 0xFFFF
release_rc:     dw 0xFFFF
fail_count:     dw 0
wt_start:       dd 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
arena_req:      times 12 db 0
colors_req:     times 12 db 0
move_req:       times 12 db 0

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

msg_no_provider: db 'VBECURQ2: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBECURQ2: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBECURQ2: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBECURQ2: unsupported ABI version (need 1.2+)', 13, 10, '$'
msg_no_mode:    db 'VBECURQ2: no 800x600x16 RGB565 LFB mode or aperture too small', 13, 10, '$'
msg_no_dpmi:    db 'VBECURQ2: no 32-bit DPMI host', 13, 10, '$'
msg_map_fail:   db 'VBECURQ2: DPMI LFB mapping failed', 13, 10, '$'
msg_sel_fail:   db 'VBECURQ2: DPMI selector setup failed', 13, 10, '$'
msg_mode_fail:  db 'VBECURQ2: VBE mode switch failed', 13, 10, '$'
msg_line1:      db 'VBECURQ2 mode=$'
msg_l1_rs:      db ' red_shift=$'
msg_l1_backend: db ' backend=$'
msg_l1_abi:     db ' abi=$'
msg_l1_aperture: db ' aperture=$'
msg_try_prefix: db 'VBECURQ2 try offset=$'
msg_ctl_prefix: db 'VBECURQ2 control offset=$'
msg_att_cfg:    db ' cfg_rc=$'
msg_att_surf:   db ' surfaces_cap=$'
msg_att_cap:    db ' cursor_cap=$'
msg_done:       db 'VBECURQ2_DONE failures=$'
msg_line2:      db 'VBECURQ2 cfg_rc=$'
msg_l2_cap:     db ' cursor_cap=$'
msg_l2_acq:     db ' acq_rc=$'
msg_l2_acq2:    db ' acq2_rc=$'
msg_l2_move:    db ' move_rc=$'
msg_l2_show:    db ' show_rc=$'
msg_l2_move2:   db ' move2_rc=$'
msg_l2_colors:  db ' colors_rc=$'
msg_l2_hide:    db ' hide_rc=$'
msg_l2_show2:   db ' show2_rc=$'
msg_l2_rel:     db ' rel_rc=$'
msg_l2_acq3:    db ' acq3_rc=$'
msg_l2_rel2:    db ' rel2_rc=$'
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

; The acquire packet is the 12-byte request header immediately
; followed by the 1024-byte image: the two declarations must stay
; adjacent and in this order, because the driver reads the image
; from header+12 in the caller's buffer.
        align 4
acquire_packet: times 12 db 0
cursor_image:   times 1024 db 0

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
