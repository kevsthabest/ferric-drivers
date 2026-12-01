; =============================================================================
; VBECURP2.COM - Phase 3 hardware-cursor qualification probes, v2
; (diagnostic only). v1 (VBECURP.COM) is kept untouched as evidence
; tooling; v2 repeats its two probes verbatim and adds probe 3.
; =============================================================================
; Usage:
;   VBECURP2   Scan PCI for the Trident CyberBlade XP (1023:8820). If it
;             is absent, log that and exit cleanly. If it is present,
;             run the two register probes below and log every result to
;             stdout (the harness redirects stdout into the result log,
;             the VBESCRL2 style: VBECURP2.COM >> RESULT.LOG).
;
; Why this exists: the driver's cursor session code
; (crates/ferric-vbe/src/trident_cursor.rs) is complete but not enabled
; or advertised, because two hardware behaviours are unproven on the
; 8820. This client gathers the silicon evidence for both; it enables
; nothing and changes no driver state permanently.
;
; Probe 1 - cursor colour layout at CRTC 0x48-0x4F.
;   X.Org trident_dac.c TridentSetCursorColors writes FOUR bytes per
;   colour (fg -> CursorFG1..4 at 0x48-0x4B, bg -> CursorBG1..4 at
;   0x4C-0x4F, matching trident_regs.h / Linux include/video/trident.h),
;   and the driver's set_colors copies that. But the X server passes
;   24-bit colours, so the 4th byte X.Org writes is always 0x00: no
;   upstream code ever proves the 4th register stores data, aliases an
;   earlier byte of the same colour (a 3-byte RGB ring), or ignores
;   writes. This probe writes distinctive non-zero bytes in every slot,
;   reads them back, then writes the 1st and 4th slots of each colour
;   in sequence and re-reads the 1st slot: if the 4th write changed the
;   1st slot's value, the slots alias and the layout is not 4
;   independent bytes. Raw readbacks are logged; the verdict is read
;   off the log by a human, not decided here.
;
; Probe 2 - CRTC index readback through the BAR1 MMIO mirror.
;   MmioCursorRegs saves/restores the CRTC index by READing the MMIO
;   mirror of port 0x3D4 (BAR1 + 0x03D4). On classic VGA the index
;   port is write-only, and no upstream driver reads it back: X.Org
;   uses legacy ports for every cursor register and never reads the
;   index, and Linux tridentfb (which has no hardware cursor at all)
;   accesses CRTC registers through MMIO data ports without ever
;   reading the index either. If the 8820 mirror does not return the
;   live index, every MmioCursorRegs read/write silently disturbs the
;   caller's index. For several index values this probe logs four
;   reads: legacy-write/legacy-read, legacy-write/MMIO-read,
;   MMIO-write/MMIO-read, MMIO-write/legacy-read. The cross pairs show
;   whether both paths share one index latch at all; the same-path
;   pairs show whether either path can read its own latch back.
;
; Probe 3 (v2) - CRTC 0x39 data readback and the release_hw
;   read-modify-write. Reviewing the cursor wiring surfaced a third
;   question v1 did not ask: Trident2dEngine::release_hw clears bit
;   0 of CRTC 0x39 with a read-modify-write through the same BAR1
;   MMIO mirror probe 2 proved broken for neighbouring indices. If
;   the mirror's data read of 0x39 returns FF like the others, the
;   write-back becomes 0xFE whatever the live value was. This probe
;   runs the same four-way readback pattern on the DATA registers
;   0x38, 0x39 and 0x3A (neighbours for context), then simulates
;   the release_hw RMW on 0x39: read through the mirror, clear bit
;   0, and log what WOULD be written back next to the legacy-read
;   live value. The simulated write is never performed - on real
;   hardware it is exactly the potentially destructive operation
;   under investigation.
;
; Safety bar (the Phase 3 audit): every CRTC register this client
; touches (the save range 0x40-0x50, plus 0x38-0x3A for probe 3) is
; saved before the first write and restored before exit, with the
; cursor control register 0x50 restored LAST, and the restore is
; verified byte-identical and the verdict logged. The cursor is forced hidden (control = 0x41, the
; driver's CURSOR_HIDDEN value) before any colour probing so a live
; cursor never displays probe colours; the saved control value comes
; back with the restore. Nothing else is written: PCI config is only
; read, and the framebuffer is never touched.
;
; Transport: legacy-port probes run in real mode. The MMIO mirror is a
; physical BAR1 address above 1 MiB, so the mirror probes run after a
; DPMI entry with the BAR mapped through INT 31h AX=0800h (the
; VBESCRL2 mapping pattern). Port I/O from protected mode reaches the
; same VGA ports under the DPMI hosts this project's DOS provides.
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
        ; Own stack before the memory shrink that DPMI entry needs.
        mov sp, stack_top
        cld

        mov si, msg_title
        call print_line_rm

        ; -----------------------------------------------------------------
        ; PCI scan for 1023:8820. Config mechanism #1 reads only, and
        ; function 0 only: a VGA-class device is always function 0 of
        ; its slot, so a miss there settles the slot.
        ; -----------------------------------------------------------------
        mov byte [pci_bus], 0
.bus_loop:
        mov byte [pci_dev], 0
.dev_loop:
        mov byte [pci_fn], 0
.fn_loop:
        mov eax, 0x80000000
        movzx ecx, byte [pci_bus]
        shl ecx, 16
        or eax, ecx
        movzx ecx, byte [pci_dev]
        shl ecx, 11
        or eax, ecx
        movzx ecx, byte [pci_fn]
        shl ecx, 8
        or eax, ecx
        mov [cfg_base], eax
        xor al, al
        call pci_read32
        cmp eax, 0x88201023             ; device 0x8820, vendor 0x1023
        je .found
        cmp byte [pci_fn], 0
        jne .next_fn
        ; No device at function 0 means no device at all here.
        jmp .next_dev
.next_fn:
        inc byte [pci_fn]
        cmp byte [pci_fn], 8
        jb .fn_loop
        jmp .next_dev
.found:
        jmp found_device
.next_dev:
        inc byte [pci_dev]
        cmp byte [pci_dev], 32
        jb .dev_loop
        inc byte [pci_bus]
        jnz .bus_loop

        ; Absent hardware is the QEMU case: a clean, explicit skip is
        ; the designed outcome, not a failure. Nothing was touched.
        mov di, out_buf
        mov si, msg_absent
        call append_str
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_rm_buf
        mov di, out_buf
        mov si, msg_done
        call append_str
        xor ax, ax
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_rm_buf
        mov ax, 0x4C00
        int 0x21

found_device:
        ; Record identity and BAR1. BAR0/BAR1 are read as dwords; the
        ; MMIO physical base masks the BAR flag bits like the driver
        ; does for its BAR1 mapping.
        mov al, 0x08
        call pci_read32
        mov [pci_rev], al               ; revision is the low byte
        mov al, 0x10
        call pci_read32
        mov [bar0_raw], eax
        mov al, 0x14
        call pci_read32
        mov [bar1_raw], eax
        and eax, 0xFFFFFFF0
        mov [bar1_phys], eax

        mov di, out_buf
        mov si, msg_pci
        call append_str
        movzx ax, byte [pci_bus]
        call append_dec16
        mov si, msg_dev
        call append_str
        movzx ax, byte [pci_dev]
        call append_dec16
        mov si, msg_fn
        call append_str
        movzx ax, byte [pci_fn]
        call append_dec16
        mov si, msg_rev
        call append_str
        movzx ax, byte [pci_rev]
        call append_hex8
        mov si, msg_bar1
        call append_str
        mov eax, [bar1_phys]
        call append_hex32
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_rm_buf

        ; -----------------------------------------------------------------
        ; Save the whole probe range 0x40-0x50 through the legacy ports
        ; before any write, then force the cursor hidden so probe
        ; colours can never appear on a live cursor.
        ; -----------------------------------------------------------------
        xor bx, bx
.save_loop:
        mov ax, bx
        add ax, 0x40
        call crtc_read_legacy
        mov [saved + bx], al
        inc bx
        cmp bx, 17
        jb .save_loop

        mov di, out_buf
        mov si, msg_saved
        call append_str
        xor bx, bx
.saved_print:
        movzx ax, byte [saved + bx]
        call append_hex8
        inc bx
        cmp bx, 17
        jb .saved_print
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_rm_buf

        mov ax, 0x50
        mov bl, 0x41                    ; CURSOR_HIDDEN in the driver
        call crtc_write_legacy

        ; -----------------------------------------------------------------
        ; Legacy-path index reads, stored for the combined report in
        ; the protected-mode phase: write the index to port 0x3D4 and
        ; read port 0x3D4 straight back. Classic VGA returns bus junk
        ; here; whatever the 8820 returns is evidence.
        ; -----------------------------------------------------------------
        xor bx, bx
.idx_store:
        movzx ax, byte [idx_table + bx]
        mov dx, 0x3D4
        out dx, al
        in al, dx
        mov [idx_legacy_read + bx], al
        inc bx
        cmp bx, IDX_COUNT
        jb .idx_store

        ; -----------------------------------------------------------------
        ; Probe 1, pattern A: a distinct non-zero byte in every colour
        ; slot, so a stored byte, a dropped byte and an aliased byte
        ; all read back differently.
        ; -----------------------------------------------------------------
        xor bx, bx
.p1_write:
        mov ax, bx
        add ax, 0x48
        mov cx, bx
        mov bl, [pattern_a + bx]
        call crtc_write_legacy          ; AX=index, BL=value; keeps BX
        mov bx, cx
        inc bx
        cmp bx, 8
        jb .p1_write
        xor bx, bx
.p1_read:
        mov ax, bx
        add ax, 0x48
        call crtc_read_legacy
        mov [readback + bx], al
        inc bx
        cmp bx, 8
        jb .p1_read
        mov si, msg_color_a
        call print_color_line

        ; Probe 1, pattern B: reversed bytes. A second, different
        ; pattern rules out a readback that merely echoes pattern A's
        ; leftovers in a write-through cache sense.
        xor bx, bx
.p2_write:
        mov ax, bx
        add ax, 0x48
        mov cx, bx
        mov bl, [pattern_b + bx]
        call crtc_write_legacy
        mov bx, cx
        inc bx
        cmp bx, 8
        jb .p2_write
        xor bx, bx
.p2_read:
        mov ax, bx
        add ax, 0x48
        call crtc_read_legacy
        mov [readback + bx], al
        inc bx
        cmp bx, 8
        jb .p2_read
        mov si, msg_color_b
        call print_color_line

        ; Probe 1, alias test: write slot 1, then slot 4, then re-read
        ; slot 1 of each colour. Independent registers keep the slot-1
        ; value; a 3-byte ring overwrites it with the slot-4 value.
        mov ax, 0x48
        mov bl, 0xA1
        call crtc_write_legacy
        mov ax, 0x4B
        mov bl, 0xB2
        call crtc_write_legacy
        mov ax, 0x48
        call crtc_read_legacy
        mov [alias_fg1], al
        mov ax, 0x4B
        call crtc_read_legacy
        mov [alias_fg4], al
        mov ax, 0x4C
        mov bl, 0xC3
        call crtc_write_legacy
        mov ax, 0x4F
        mov bl, 0xD4
        call crtc_write_legacy
        mov ax, 0x4C
        call crtc_read_legacy
        mov [alias_bg1], al
        mov ax, 0x4F
        call crtc_read_legacy
        mov [alias_bg4], al

        mov di, out_buf
        mov si, msg_alias
        call append_str
        movzx ax, byte [alias_fg1]
        call append_hex8
        mov si, msg_alias_fg4
        call append_str
        movzx ax, byte [alias_fg4]
        call append_hex8
        mov si, msg_alias_bg1
        call append_str
        movzx ax, byte [alias_bg1]
        call append_hex8
        mov si, msg_alias_bg4
        call append_str
        movzx ax, byte [alias_bg4]
        call append_hex8
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_rm_buf

        ; Restore through the legacy path now, so the protected-mode
        ; phase starts from the machine's own values even if DPMI
        ; entry fails below; the MMIO phase re-saves before it writes.
        call restore_legacy
        call verify_legacy
        mov si, msg_audit_legacy
        call print_audit_line_rm

        ; -----------------------------------------------------------------
        ; DPMI entry for the MMIO mirror phase (VBESCRL2 pattern).
        ; -----------------------------------------------------------------
        push cs
        pop es
        mov bx, prog_end
        add bx, 15
        shr bx, 4
        mov ah, 0x4A
        int 0x21
        jc .no_dpmi
        mov ax, 0x1687
        int 0x2F
        test ax, ax
        jnz .no_dpmi
        test bl, 1
        jz .no_dpmi
        mov [dpmi_off], di
        mov [dpmi_seg], es
        mov [rm_cs], cs
        test si, si
        jz .enter_dpmi
        mov bx, si
        mov ah, 0x48
        int 0x21
        jc .no_dpmi
        mov es, ax
.enter_dpmi:
        mov ax, 0x0001
        call far [dpmi_off]
        jc .no_dpmi

        ; =================================================================
        ; Protected mode. DS/SS are this COM image; ES is set per use.
        ; =================================================================

        ; Map BAR1 (128 KiB, the driver's TRIDENT_MMIO_PAGES span).
        call setup_mapping
        jnc .mapped
        mov di, out_buf
        mov si, msg_mmio_fail
        call append_str
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_pm_buf
        inc word [failures]
        jmp .finish_pm
.mapped:
        ; Re-save through the mirror before writing through it: the
        ; MMIO phase owes the same byte-identical restore as the
        ; legacy phase, judged on values read the same way it writes.
        xor bx, bx
.msave:
        mov ax, bx
        add ax, 0x40
        call crtc_read_mmio
        mov [saved_mmio + bx], al
        inc bx
        cmp bx, 17
        jb .msave
        mov ax, 0x50
        mov bl, 0x41
        call crtc_write_mmio

        ; Probe 2: the four index reads per index value.
        xor bx, bx
.idx_loop:
        movzx ax, byte [idx_table + bx]
        mov [cur_idx], al
        ; legacy write, MMIO read (cross)
        mov dx, 0x3D4
        out dx, al
        push es
        mov es, [mmio_sel]
        mov al, [es:0x03D4]
        pop es
        mov [rd_cross_l2m], al
        ; MMIO write, MMIO read (same path)
        push es
        mov es, [mmio_sel]
        mov al, [cur_idx]
        mov [es:0x03D4], al
        mov al, [es:0x03D4]
        pop es
        mov [rd_mmio], al
        ; MMIO write, legacy read (cross the other way)
        push es
        mov es, [mmio_sel]
        mov al, [cur_idx]
        mov [es:0x03D4], al
        pop es
        mov dx, 0x3D4
        in al, dx
        mov [rd_cross_m2l], al

        mov di, out_buf
        mov si, msg_idx
        call append_str
        movzx ax, byte [cur_idx]
        call append_hex8
        mov si, msg_idx_legacy
        call append_str
        movzx ax, byte [idx_legacy_read + bx]
        call append_hex8
        mov si, msg_idx_l2m
        call append_str
        movzx ax, byte [rd_cross_l2m]
        call append_hex8
        mov si, msg_idx_mmio
        call append_str
        movzx ax, byte [rd_mmio]
        call append_hex8
        mov si, msg_idx_m2l
        call append_str
        movzx ax, byte [rd_cross_m2l]
        call append_hex8
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_pm_buf
        inc bx
        cmp bx, IDX_COUNT
        jb .idx_loop

        ; Probe 1 cross-check through the mirror: write pattern A via
        ; MMIO, read it back via MMIO and via the legacy ports. If the
        ; two paths disagree, they are not the same registers and no
        ; colour verdict from one path transfers to the other.
        xor bx, bx
.xw:
        mov ax, bx
        add ax, 0x48
        mov cx, bx
        mov bl, [pattern_a + bx]
        call crtc_write_mmio
        mov bx, cx
        inc bx
        cmp bx, 8
        jb .xw
        xor bx, bx
.xr_m:
        mov ax, bx
        add ax, 0x48
        call crtc_read_mmio
        mov [readback + bx], al
        inc bx
        cmp bx, 8
        jb .xr_m
        mov si, msg_color_mmio
        call print_color_line_pm
        xor bx, bx
.xr_l:
        mov ax, bx
        add ax, 0x48
        call crtc_read_legacy_pm
        mov [readback + bx], al
        inc bx
        cmp bx, 8
        jb .xr_l
        mov si, msg_color_xread
        call print_color_line_pm

        ; -------------------------------------------------------------
        ; Probe 3 (v2 only): CRTC data readback at 0x38-0x3A, four
        ; ways, plus a report-only read-modify-write simulation for
        ; 0x39. The driver's release_hw clears bit 0 of CRTC 0x39
        ; with a read-modify-write through the MMIO mirror; probe 2
        ; showed the mirror's data reads returning FFFFFFFF for
        ; neighbouring indices, so if 0x39 reads the same way, the
        ; write-back is computed from junk (0xFE) instead of from
        ; the live value. The neighbours ride along for context: if
        ; 0x38/0x3A behave differently from 0x39, the fault is
        ; per-register, not per-path.
        ;
        ; The three registers sit outside the 0x40-0x50 save range,
        ; so the section saves them through the legacy ports first
        ; and restores and verifies them the same way at its end.
        ; Write values are the saved value XORed with a per-path
        ; mask, so each path's value is distinctive and neither
        ; equals the saved one. The RMW step never performs the
        ; write it computes: on real hardware that write-back is
        ; exactly the potentially destructive operation under
        ; investigation, so the probe reports the would-be value
        ; next to the legacy-read live value and leaves the verdict
        ; to the human reading the log.
        ; -------------------------------------------------------------
        xor bx, bx
.lo_save:
        movzx ax, byte [reg_table + bx]
        call crtc_read_legacy_pm
        mov [saved_lo + bx], al
        inc bx
        cmp bx, REG_COUNT
        jb .lo_save

        xor bx, bx
.reg_loop:
        movzx ax, byte [reg_table + bx]
        mov [cur_reg], al
        movzx ax, byte [saved_lo + bx]
        mov [reg_orig], al
        xor al, 0x5A
        mov [reg_wleg], al
        movzx ax, byte [saved_lo + bx]
        xor al, 0xA5
        mov [reg_wmmio], al
        ; legacy write, legacy read (same path)
        movzx ax, byte [cur_reg]
        mov cx, bx
        mov bl, [reg_wleg]
        call crtc_write_legacy
        mov bx, cx
        movzx ax, byte [cur_reg]
        call crtc_read_legacy_pm
        mov [rd_leg], al
        ; the legacy-written value is still in place: MMIO read (cross)
        movzx ax, byte [cur_reg]
        call crtc_read_mmio
        mov [rd_l2m], al
        ; MMIO write, MMIO read (same path)
        movzx ax, byte [cur_reg]
        mov cx, bx
        mov bl, [reg_wmmio]
        call crtc_write_mmio
        mov bx, cx
        movzx ax, byte [cur_reg]
        call crtc_read_mmio
        mov [rd_mmio2], al
        ; the MMIO-written value is still in place: legacy read (cross)
        movzx ax, byte [cur_reg]
        call crtc_read_legacy_pm
        mov [rd_m2l], al

        mov di, out_buf
        mov si, msg_reg
        call append_str
        movzx ax, byte [cur_reg]
        call append_hex8
        mov si, msg_reg_orig
        call append_str
        movzx ax, byte [reg_orig]
        call append_hex8
        mov si, msg_reg_wleg
        call append_str
        movzx ax, byte [reg_wleg]
        call append_hex8
        mov si, msg_reg_rleg
        call append_str
        movzx ax, byte [rd_leg]
        call append_hex8
        mov si, msg_reg_rl2m
        call append_str
        movzx ax, byte [rd_l2m]
        call append_hex8
        mov si, msg_reg_wmmio
        call append_str
        movzx ax, byte [reg_wmmio]
        call append_hex8
        mov si, msg_reg_rmmio
        call append_str
        movzx ax, byte [rd_mmio2]
        call append_hex8
        mov si, msg_reg_rm2l
        call append_str
        movzx ax, byte [rd_m2l]
        call append_hex8
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_pm_buf
        inc bx
        cmp bx, REG_COUNT
        jb .reg_loop

        ; Restore the three registers through the legacy ports and
        ; verify, so the simulation below reads the machine's own
        ; value — the one release_hw would actually meet.
        xor bx, bx
.lo_restore:
        movzx ax, byte [reg_table + bx]
        mov cx, bx
        mov bl, [saved_lo + bx]
        call crtc_write_legacy
        mov bx, cx
        inc bx
        cmp bx, REG_COUNT
        jb .lo_restore
        mov word [audit_mismatch], 0
        xor bx, bx
.lo_verify:
        movzx ax, byte [reg_table + bx]
        call crtc_read_legacy_pm
        cmp al, [saved_lo + bx]
        je .lv_ok
        inc word [audit_mismatch]
.lv_ok:
        inc bx
        cmp bx, REG_COUNT
        jb .lo_verify
        mov si, msg_audit_lo
        call print_audit_line_pm

        ; RMW simulation for 0x39, report-only: read the live value
        ; both ways, clear bit 0 of the MMIO-read value exactly as
        ; release_hw does, and log what WOULD be written back. The
        ; write itself is never performed.
        mov ax, 0x39
        call crtc_read_legacy_pm
        mov [rmw_legacy], al
        mov ax, 0x39
        call crtc_read_mmio
        mov [rmw_mmio], al
        and al, 0xFE
        mov [rmw_would], al
        mov di, out_buf
        mov si, msg_rmw
        call append_str
        movzx ax, byte [rmw_legacy]
        call append_hex8
        mov si, msg_rmw_mmio
        call append_str
        movzx ax, byte [rmw_mmio]
        call append_hex8
        mov si, msg_rmw_would
        call append_str
        movzx ax, byte [rmw_would]
        call append_hex8
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_pm_buf

        ; Restore through the mirror, control register last, and
        ; verify byte-identical against the mirror's own save.
        xor bx, bx
.mrestore:
        cmp bx, 16
        je .mrestore_ctl
        mov ax, bx
        add ax, 0x40
        mov cx, bx
        mov bl, [saved_mmio + bx]
        call crtc_write_mmio
        mov bx, cx
        inc bx
        jmp .mrestore
.mrestore_ctl:
        mov ax, 0x50
        mov bl, [saved_mmio + 16]
        call crtc_write_mmio
        mov word [audit_mismatch], 0
        xor bx, bx
.mverify:
        mov ax, bx
        add ax, 0x40
        call crtc_read_mmio
        cmp al, [saved_mmio + bx]
        je .mv_ok
        inc word [audit_mismatch]
.mv_ok:
        inc bx
        cmp bx, 17
        jb .mverify
        mov si, msg_audit_mmio
        call print_audit_line_pm
        call teardown_mapping

.finish_pm:
        mov di, out_buf
        mov si, msg_done
        call append_str
        mov ax, [failures]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_pm_buf
        mov ax, 0x4C01
        cmp word [failures], 0
        jne .exit_pm
        mov ax, 0x4C00
.exit_pm:
        int 0x21

.no_dpmi:
        ; The legacy evidence is already logged and restored; only
        ; the mirror questions stay open, which is a failed probe run
        ; (exit 1) rather than a silent partial pass.
        mov di, out_buf
        mov si, msg_no_dpmi
        call append_str
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_rm_buf
        mov di, out_buf
        mov si, msg_done
        call append_str
        mov ax, 1
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        call print_line_rm_buf
        mov ax, 0x4C01
        int 0x21

; --- Restore / verify through the legacy ports (real mode) --------------
; Registers 0x40-0x4F first, control 0x50 last: a restore that revives
; the cursor mid-sequence could flash probe colours for a frame.
restore_legacy:
        xor bx, bx
.rl:
        cmp bx, 16
        je .rl_ctl
        mov ax, bx
        add ax, 0x40
        mov cx, bx
        mov bl, [saved + bx]
        call crtc_write_legacy
        mov bx, cx
        inc bx
        jmp .rl
.rl_ctl:
        mov ax, 0x50
        mov bl, [saved + 16]
        call crtc_write_legacy
        ret

verify_legacy:
        mov word [audit_mismatch], 0
        xor bx, bx
.vl:
        mov ax, bx
        add ax, 0x40
        call crtc_read_legacy
        cmp al, [saved + bx]
        je .vl_ok
        inc word [audit_mismatch]
.vl_ok:
        inc bx
        cmp bx, 17
        jb .vl
        cmp word [audit_mismatch], 0
        je .vl_done
        inc word [failures]
.vl_done:
        ret

; --- CRTC accessors ------------------------------------------------------
; crtc_read_legacy: AX = index, returns AL = value. Ports work the same
; in real and protected mode here, so one body serves both phases; the
; _pm alias exists only to make call sites state their phase honestly.
crtc_read_legacy:
        push dx
        mov dx, 0x3D4
        out dx, al
        inc dx
        in al, dx
        pop dx
        ret
crtc_read_legacy_pm:
        jmp crtc_read_legacy

; crtc_write_legacy: AX = index, BL = value. BX is preserved because
; the colour loops carry their counter in BX across the call.
crtc_write_legacy:
        push ax
        push dx
        mov dx, 0x3D4
        out dx, al
        inc dx
        mov al, bl
        out dx, al
        pop dx
        pop ax
        ret

; MMIO variants: the index goes through BAR1 + 0x03D4 exactly as
; MmioCursorRegs does it, including its read-modify pattern of the
; data port at BAR1 + 0x03D5.
crtc_read_mmio:
        push es
        push bx
        mov es, [mmio_sel]
        mov bx, ax
        mov [es:0x03D4], bl
        mov al, [es:0x03D5]
        pop bx
        pop es
        ret

crtc_write_mmio:
        push es
        push ax
        mov es, [mmio_sel]
        mov [es:0x03D4], al
        mov al, bl
        mov [es:0x03D5], al
        pop ax
        pop es
        ret

; --- DPMI mapping for BAR1 (VBESCRL2 pattern, BAR-sized) ----------------
setup_mapping:
        mov eax, [bar1_phys]
        mov cx, ax
        shr eax, 16
        mov bx, ax
        ; INT 31h AX=0800h wants the size in SI:DI; 128 KiB = 0x20000.
        mov di, 0x0000
        mov si, 0x0002
        mov ax, 0x0800
        int 0x31
        jc .fail
        mov [mmio_lin + 0], cx
        mov [mmio_lin + 2], bx
        mov ax, 0x0000
        mov cx, 1
        int 0x31
        jc .fail_unmap
        mov [mmio_sel], ax
        mov bx, ax
        mov dx, [mmio_lin + 0]
        mov cx, [mmio_lin + 2]
        mov ax, 0x0007
        int 0x31
        jc .fail_sel
        mov bx, [mmio_sel]
        mov cx, 0xC0F3
        mov ax, 0x0009
        int 0x31
        jc .fail_sel
        mov dx, 0xFFFF
        mov cx, 0x0001                  ; limit 0x1FFFF = 128 KiB - 1
        mov bx, [mmio_sel]
        mov ax, 0x0008
        int 0x31
        jc .fail_sel
        mov byte [mmio_mapped], 1
        clc
        ret
.fail_sel:
        mov bx, [mmio_sel]
        mov ax, 0x0001
        int 0x31
.fail_unmap:
        mov cx, [mmio_lin + 0]
        mov bx, [mmio_lin + 2]
        mov ax, 0x0801
        int 0x31
.fail:
        stc
        ret

teardown_mapping:
        cmp byte [mmio_mapped], 0
        je .done
        mov bx, [mmio_sel]
        mov ax, 0x0001
        int 0x31
        mov cx, [mmio_lin + 0]
        mov bx, [mmio_lin + 2]
        mov ax, 0x0801
        int 0x31
        mov byte [mmio_mapped], 0
.done:
        ret

; --- PCI config read ------------------------------------------------------
; pci_read32: AL = config offset; returns EAX = containing dword.
pci_read32:
        push ecx
        push edx
        movzx ecx, al
        and ecx, 0xFC
        mov eax, [cfg_base]
        or eax, ecx
        mov dx, 0xCF8
        out dx, eax
        mov dx, 0xCFC
        in eax, dx
        pop edx
        pop ecx
        ret

; --- Line printers --------------------------------------------------------
; A colour line is "<label> fg=<8 hex> bg=<8 hex>" over [readback].
print_color_line:                       ; real mode; SI = label
        mov di, out_buf
        call append_str
        mov si, msg_fg
        call append_str
        xor bx, bx
.fg:
        movzx ax, byte [readback + bx]
        call append_hex8
        inc bx
        cmp bx, 4
        jb .fg
        mov si, msg_bg
        call append_str
        mov bx, 4
.bg:
        movzx ax, byte [readback + bx]
        call append_hex8
        inc bx
        cmp bx, 8
        jb .bg
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        jmp print_line_rm_buf

print_color_line_pm:                    ; protected mode; SI = label
        mov di, out_buf
        call append_str
        mov si, msg_fg
        call append_str
        xor bx, bx
.fg:
        movzx ax, byte [readback + bx]
        call append_hex8
        inc bx
        cmp bx, 4
        jb .fg
        mov si, msg_bg
        call append_str
        mov bx, 4
.bg:
        movzx ax, byte [readback + bx]
        call append_hex8
        inc bx
        cmp bx, 8
        jb .bg
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        jmp print_line_pm_buf

; An audit line is "<label> mismatches=<n>"; SI = label.
print_audit_line_rm:
        mov di, out_buf
        call append_str
        mov si, msg_audit_mid
        call append_str
        mov ax, [audit_mismatch]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        jmp print_line_rm_buf

print_audit_line_pm:
        cmp word [audit_mismatch], 0
        je .ok
        inc word [failures]
.ok:
        mov di, out_buf
        call append_str
        mov si, msg_audit_mid
        call append_str
        mov ax, [audit_mismatch]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        jmp print_line_pm_buf

print_line_rm:                          ; SI = '$'-terminated string
        push ax
        push dx
        mov dx, si
        mov ah, 0x09
        int 0x21
        pop dx
        pop ax
        ret

print_line_rm_buf:                      ; out_buf holds a '$' line
        push ax
        push dx
        mov dx, out_buf
        mov ah, 0x09
        int 0x21
        pop dx
        pop ax
        ret

; Print out_buf from protected mode via a DPMI simulated RM INT 21h.
print_line_pm_buf:
        pushad
        call clear_rmregs
        mov word [rm_eax], 0x0900
        mov word [rm_edx], out_buf
        mov ax, [rm_cs]
        mov [rm_ds], ax
        mov [rm_ss], ax
        mov word [rm_sp], rm_stack_top
        push ds
        pop es
        xor edi, edi
        mov di, rm_regs
        xor cx, cx
        mov bx, 0x0021
        mov ax, 0x0300
        int 0x31
        popad
        ret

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

; --- String formatting helpers writing to [DI] (VBESCRL2 idiom) ----------
append_ch:
        mov [di], al
        inc di
        ret

append_str:                             ; SI = '$'-terminated fragment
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

append_hex8:                            ; AL as exactly 2 hex digits
        push ax
        push bx
        mov bl, al
        shr al, 4
        call append_nibble
        mov al, bl
        and al, 0x0F
        call append_nibble
        pop bx
        pop ax
        ret

append_hex32:                           ; EAX as exactly 8 hex digits
        push eax
        shr eax, 16
        call append_hex16_eax
        pop eax
        call append_hex16_eax
        ret

append_hex16_eax:                       ; low word of EAX as 4 hex digits
        push eax
        push bx
        push cx
        mov bx, ax
        mov cx, 4
.h:
        rol bx, 4
        mov al, bl
        and al, 0x0F
        call append_nibble
        loop .h
        pop cx
        pop bx
        pop eax
        ret

append_nibble:                          ; AL (0-15) as one hex digit
        and al, 0x0F
        add al, '0'
        cmp al, '9'
        jbe append_ch
        add al, 7
        jmp append_ch

; --- Data ---
cfg_base:       dd 0
pci_bus:        db 0
pci_dev:        db 0
pci_fn:         db 0
pci_rev:        db 0
bar0_raw:       dd 0
bar1_raw:       dd 0
bar1_phys:      dd 0
failures:       dw 0
audit_mismatch: dw 0
saved:          times 17 db 0
saved_mmio:     times 17 db 0
readback:       times 8 db 0
alias_fg1:      db 0
alias_fg4:      db 0
alias_bg1:      db 0
alias_bg4:      db 0
cur_idx:        db 0
rd_cross_l2m:   db 0
rd_mmio:        db 0
rd_cross_m2l:   db 0
saved_lo:       times 3 db 0
REG_COUNT equ 3
reg_table:      db 0x38, 0x39, 0x3A
cur_reg:        db 0
reg_orig:       db 0
reg_wleg:       db 0
reg_wmmio:      db 0
rd_leg:         db 0
rd_l2m:         db 0
rd_mmio2:       db 0
rd_m2l:         db 0
rmw_legacy:     db 0
rmw_mmio:       db 0
rmw_would:      db 0
idx_legacy_read: times 5 db 0
IDX_COUNT equ 5
idx_table:      db 0x00, 0x10, 0x40, 0x48, 0x50
pattern_a:      db 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88
pattern_b:      db 0x44, 0x33, 0x22, 0x11, 0x88, 0x77, 0x66, 0x55
mmio_mapped:    db 0
mmio_lin:       dd 0
mmio_sel:       dw 0
dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0

msg_title:      db 'VBECURP2: Phase 3 hardware-cursor qualification probes v2', 13, 10, '$'
msg_absent:     db 'VBECURP2 pci=absent (1023:8820 not found) register probes skipped: no Trident hardware$'
msg_pci:        db 'VBECURP2 pci=present bus=$'
msg_dev:        db ' dev=$'
msg_fn:         db ' fn=$'
msg_rev:        db ' rev=$'
msg_bar1:       db ' bar1=$'
msg_saved:      db 'VBECURP2 saved40_50=$'
msg_color_a:    db 'VBECURP2 colorA legacy$'
msg_color_b:    db 'VBECURP2 colorB legacy$'
msg_color_mmio: db 'VBECURP2 colorA mmio$'
msg_color_xread: db 'VBECURP2 colorA mmio-written legacy-read$'
msg_fg:         db ' fg=$'
msg_bg:         db ' bg=$'
msg_alias:      db 'VBECURP2 alias fg1=$'
msg_alias_fg4:  db ' fg4=$'
msg_alias_bg1:  db ' bg1=$'
msg_alias_bg4:  db ' bg4=$'
msg_audit_legacy: db 'VBECURP2 audit legacy restore$'
msg_audit_mmio: db 'VBECURP2 audit mmio restore$'
msg_audit_mid:  db ' mismatches=$'
msg_idx:        db 'VBECURP2 idx=$'
msg_idx_legacy: db ' legacy_read=$'
msg_idx_l2m:    db ' cross_l2m=$'
msg_idx_mmio:   db ' mmio_read=$'
msg_idx_m2l:    db ' cross_m2l=$'
msg_reg:        db 'VBECURP2 reg=$'
msg_reg_orig:   db ' orig=$'
msg_reg_wleg:   db ' wleg=$'
msg_reg_rleg:   db ' r_leg=$'
msg_reg_rl2m:   db ' r_l2m=$'
msg_reg_wmmio:  db ' wmmio=$'
msg_reg_rmmio:  db ' r_mmio=$'
msg_reg_rm2l:   db ' r_m2l=$'
msg_audit_lo:   db 'VBECURP2 audit reg38_3A restore$'
msg_rmw:        db 'VBECURP2 rmw39 legacy=$'
msg_rmw_mmio:   db ' mmio=$'
msg_rmw_would:  db ' would_write=$'
msg_mmio_fail:  db 'VBECURP2 mmio=map-failed mirror probes skipped$'
msg_no_dpmi:    db 'VBECURP2 mmio=unavailable (no 32-bit DPMI host) mirror probes skipped$'
msg_done:       db 'VBECURP2_DONE failures=$'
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
stack_base:     times 2048 db 0
stack_top:
        align 16
rm_stack_base:  times 2048 db 0
rm_stack_top:
prog_end:
