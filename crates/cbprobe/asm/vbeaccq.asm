; =============================================================================
; VBEACCQ.COM - VBE.JLM v1.4 Phase 5 drawing families silicon leg
;               (ops 0x03/0x04 with the full ROP3 byte, op 0x20
;               PatternFill, op 0x21 DrawLine; section PD prints
;               two rendered pattern tiles as text bitmaps —
;               evidence for the pattern family, not a verdict)
; =============================================================================
; Usage:
;   VBEACCQ    Discover VBE.JLM (DDB 0xFD04), switch to 800x600x16
;              RGB565 LFB, and qualify the three Phase 5 families
;              with pixel readback through the client's own LFB
;              mapping (the provider is synced before every
;              readback, so what is read is what the op wrote):
;
;   Section R (ROP3): fills with codes F0 CC 33 66 88 EE over a
;              CPU-staged destination (P = colour 0xA5C3, D =
;              0x5A5A, S tied to P per the ABI's fill convention),
;              and non-overlapping blits with codes CC 66 88 EE 33
;              BB (S = 0x33CC, D = 0xF00F, P = all-ones per the
;              ABI's blit convention; the source rect must also
;              survive untouched). Every pixel is compared against
;              an asm truth-table evaluation of the ROP3 byte -
;              the same definition the host tests prove the
;              software engine against. A PATCOPY blit probes the
;              one operand the ABI defines but the register map
;              cannot confirm: with P defined as all-ones the
;              destination must come out 0xFFFF; the first actual
;              pixel is logged (patval=) so a disagreement is
;              itself the finding. A fill with rop field 0x1F0
;              (not a byte) must be refused UNSUPPORTED in both
;              worlds.
;   Section P (pattern): the asymmetric pattern rows
;              [C0 40 20 10 08 04 02 01] over a 21x13 rect at
;              (3,5) - odd offset and size on purpose: the ABI
;              anchors the pattern to the framebuffer origin, so
;              a rectangle-anchored implementation shifts the
;              phase and fails the readback. Opaque (fg F800, bg
;              001F over a 0xFFFF stage) and transparent (clear
;              bits must keep the 0x07E0 stage) variants. Unknown
;              flag bits must be refused INVALID_RECT in both
;              worlds.
;   Section L (lines): horizontal, vertical, single-point and
;              reversed-endpoint lines read back exactly,
;              including the one-pixel neighbours that must stay
;              background; a diagonal must be refused
;              INVALID_RECT in both worlds and paint nothing -
;              the op is the reference drivers' 1-pixel fill, and
;              no line algorithm is claimed or wanted.
;
; The three cap bits (15/16/17) are logged from the configured
; caps snapshot but never required: they stay dark in the
; shipped build until this leg passes (the qual-* feature
; pattern), so the log records them either way.
;
; Transport mirrors VBESTART: Ping/GetCaps in real mode, mode
; enumeration in real mode, then DPMI - the client maps the LFB
; itself for staging and readback, and drives the provider
; through the 0301h simulated real-mode far call.
;
; Restore discipline: ReleaseHw before the text-mode restore on
; every path that set a mode; text mode is restored last.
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
        ; 3. GetCaps (op 1): require rc=0 and ABI 1.4+ (this leg
        ; audits v1.4 ops; the earlier clients own the degrade
        ; audits for their own versions).
        mov di, caps_buf
        mov ax, 0x0001
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .caps_fail
        mov eax, [caps_buf]
        mov [abi_version], eax
        cmp eax, 0x00010004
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
        ; visible frame must fit the aperture and the ABI ceiling.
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
        ; transport, with lfb_size the whole aperture as in the
        ; sibling clients.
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

        ; 9. GetCaps again: the Phase 5 cap bits are configuration
        ; state, so read them from the configured snapshot a real
        ; client would consult. They are recorded, not required.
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
        test dword [caps_buf + 4], 0x8000       ; VBE_CAP_ROP3 = 1<<15
        jz .cap2
        mov byte [cap_rop3], 1
.cap2:
        test dword [caps_buf + 4], 0x10000      ; VBE_CAP_PATTERN_FILL = 1<<16
        jz .cap3
        mov byte [cap_pat], 1
.cap3:
        test dword [caps_buf + 4], 0x20000      ; VBE_CAP_DRAW_LINE = 1<<17
        jz .sections
        mov byte [cap_line], 1

.sections:
        ; ================= Section R: ROP3 fills =================
        ; Fill request is constant except the rop field.
        mov word [fill_req + 0], 40
        mov word [fill_req + 2], 10
        mov word [fill_req + 4], 24
        mov word [fill_req + 6], 8
        mov dword [fill_req + 8], 0xA5C3        ; colour (P)
        xor si, si
.rf_loop:
        cmp si, 6
        jae .rf_done
        ; Stage the destination with D = 0x5A5A via the CPU.
        mov word [st_x], 40
        mov word [st_y], 10
        mov word [st_w], 24
        mov word [st_h], 8
        mov word [st_val], 0x5A5A
        call stage_rect
        movzx eax, byte [fill_rops + si]
        mov [fill_req + 12], eax
        mov [chk_rop], al
        mov ax, 3
        mov di, fill_req
        call provider_call
        mov [rf_rc], ax
        test ax, ax
        jz .rf_check
        inc word [fail_count]
.rf_check:
        call sync_op
        mov word [chk_p], 0xA5C3
        mov word [chk_d], 0x5A5A
        call check_fill
        add [rf_mm], ax
        inc si
        jmp .rf_loop
.rf_done:
        cmp word [rf_mm], 0
        je .rbad
        inc word [fail_count]
.rbad:
        ; A rop field that is not a byte: refused UNSUPPORTED in
        ; both worlds (the GE refuses, the provider falls through
        ; to the software engine, which refuses the same way).
        mov dword [fill_req + 12], 0x1F0
        mov ax, 3
        mov di, fill_req
        call provider_call
        mov [rbad_rc], ax
        mov bx, 6
        mov cx, 6
        call expect2

        ; ================= Section R: ROP3 blits =================
        mov word [blit_req + 0], 100            ; src_x
        mov word [blit_req + 2], 100            ; src_y
        mov word [blit_req + 4], 200            ; dst_x
        mov word [blit_req + 6], 100            ; dst_y
        mov word [blit_req + 8], 16
        mov word [blit_req + 10], 8
        xor si, si
.rb_loop:
        cmp si, 6
        jae .rb_done
        mov word [st_x], 100
        mov word [st_y], 100
        mov word [st_w], 16
        mov word [st_h], 8
        mov word [st_val], 0x33CC               ; S
        call stage_rect
        mov word [st_x], 200
        mov word [st_val], 0xF00F               ; D
        call stage_rect
        movzx eax, byte [blit_rops + si]
        mov [blit_req + 12], eax
        mov [chk_rop], al
        mov ax, 4
        mov di, blit_req
        call provider_call
        mov [rb_rc], ax
        test ax, ax
        jz .rb_check
        inc word [fail_count]
.rb_check:
        call sync_op
        mov word [chk_s], 0x33CC
        mov word [chk_d], 0xF00F
        call check_blit
        add [rb_mm], ax
        inc si
        jmp .rb_loop
.rb_done:
        cmp word [rb_mm], 0
        je .pprobe
        inc word [fail_count]
.pprobe:
        ; The pattern-operand probe: a PATCOPY blit must produce
        ; the ABI's defined pattern operand (all-ones) at every
        ; destination pixel. patval logs the first actual pixel
        ; verbatim, so the answer is in the log either way.
        mov word [st_x], 100
        mov word [st_y], 100
        mov word [st_w], 16
        mov word [st_h], 8
        mov word [st_val], 0x33CC
        call stage_rect
        mov word [st_x], 200
        mov word [st_val], 0xF00F
        call stage_rect
        mov dword [blit_req + 12], 0xF0         ; PATCOPY
        mov ax, 4
        mov di, blit_req
        call provider_call
        mov [rp_rc], ax
        test ax, ax
        jz .rp_check
        inc word [fail_count]
.rp_check:
        call sync_op
        mov word [fb_x], 200
        mov word [fb_y], 100
        call fb_rd16
        mov ax, [fb_val]
        mov [patval], ax
        mov word [st_x], 200
        mov word [st_y], 100
        mov word [st_w], 16
        mov word [st_h], 8
        mov word [chk_d], 0xFFFF
        call check_const
        mov [rp_mm], ax
        cmp word [rp_mm], 0
        je .section_p
        inc word [fail_count]

.section_p:
        ; ================= Section P: pattern fill =================
        mov word [pf_req + 0], 3
        mov word [pf_req + 2], 5
        mov word [pf_req + 4], 21
        mov word [pf_req + 6], 13
        mov dword [pf_req + 8], 0xF800          ; fg
        mov dword [pf_req + 12], 0x001F         ; bg
        mov dword [pf_req + 16], 0x102040C0     ; rows 0..3: C0 40 20 10
        mov dword [pf_req + 20], 0x01020408     ; rows 4..7: 08 04 02 01
        mov eax, [pf_req + 16]
        mov [pat_lo], eax
        mov eax, [pf_req + 20]
        mov [pat_hi], eax
        ; Opaque over a 0xFFFF stage.
        mov word [st_x], 3
        mov word [st_y], 5
        mov word [st_w], 21
        mov word [st_h], 13
        mov word [st_val], 0xFFFF
        call stage_rect
        mov dword [pf_req + 24], 0
        mov ax, 32
        mov di, pf_req
        call provider_call
        mov [pf_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        call sync_op
        mov word [chk_fg], 0xF800
        mov word [chk_d], 0x001F
        call check_pattern
        mov [pf_mm], ax
        cmp word [pf_mm], 0
        je .pt_stage
        inc word [fail_count]
.pt_stage:
        ; Leave the opaque result on screen briefly: on hardware
        ; the operator sees the diagonal pattern at the top-left.
        mov ax, 36                              ; ~2 s
        call wait_ticks
        ; Transparent over a 0x07E0 stage: clear bits keep it.
        mov word [st_val], 0x07E0
        call stage_rect
        mov dword [pf_req + 24], 1              ; VBE_PF_TRANSPARENT_BG
        mov ax, 32
        mov di, pf_req
        call provider_call
        mov [pt_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        call sync_op
        mov word [chk_d], 0x07E0
        call check_pattern
        mov [pt_mm], ax
        cmp word [pt_mm], 0
        je .pfbad
        inc word [fail_count]
.pfbad:
        ; Unknown flag bit: INVALID_RECT in both worlds (the
        ; provider validates the field before either engine).
        mov dword [pf_req + 24], 2
        mov ax, 32
        mov di, pf_req
        call provider_call
        mov [pfbad_rc], ax
        mov bx, 4
        mov cx, 4
        call expect2

.pf2_stage:
        ; Second pattern, a deliberately asymmetric corner
        ; glyph (top bar, right stem, empty bottom half). The
        ; first silicon leg's diagonal proved the GE consumes
        ; the pattern rows bottom-up, but a diagonal cannot
        ; separate row reversal from the transforms that
        ; coincide on it; this glyph can — any row or column
        ; reversal, transpose, or phase error moves pixels.
        mov word [pf_req + 0], 5
        mov word [pf_req + 2], 30
        mov word [pf_req + 4], 19
        mov word [pf_req + 6], 11
        mov dword [pf_req + 8], 0xF800          ; fg
        mov dword [pf_req + 12], 0x001F         ; bg
        mov dword [pf_req + 16], 0x020202FE     ; rows 0..3: FE 02 02 02
        mov dword [pf_req + 20], 0x00000000     ; rows 4..7: 00 00 00 00
        mov eax, [pf_req + 16]
        mov [pat_lo], eax
        mov eax, [pf_req + 20]
        mov [pat_hi], eax
        mov word [st_x], 5
        mov word [st_y], 30
        mov word [st_w], 19
        mov word [st_h], 11
        mov word [st_val], 0xFFFF
        call stage_rect
        mov dword [pf_req + 24], 0
        mov ax, 32
        mov di, pf_req
        call provider_call
        mov [pf2_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        call sync_op
        mov word [chk_fg], 0xF800
        mov word [chk_d], 0x001F
        call check_pattern
        mov [pf2_mm], ax
        cmp word [pf2_mm], 0
        je .section_pd
        inc word [fail_count]

.section_pd:
        ; ============ Section PD: pattern bitmap dumps ========
        ; Evidence, not verdicts (nothing here touches
        ; fail_count): two opaque pattern fills whose rendered
        ; tiles are printed as text bitmaps ('#' fg, '.' bg,
        ; '?' other), so the GE's pattern rendering can be read
        ; directly instead of inferred from mismatch counts.
        ; PD1 is the row-tag pattern — every row a distinct,
        ; asymmetric bit pattern (rows 01 23 45 67 / 89 AB CD
        ; EF), so any row/column permutation, reversal,
        ; transpose, or phase error is visible at a glance.
        ; PD2 is the pf2 corner glyph (FE 02 02 02 / 00...).
        mov word [pf_req + 0], 16
        mov word [pf_req + 2], 64
        mov word [pf_req + 4], 24
        mov word [pf_req + 6], 16
        mov dword [pf_req + 8], 0xF800          ; fg
        mov dword [pf_req + 12], 0x001F         ; bg
        mov dword [pf_req + 16], 0x67452301     ; rows 0..3: 01 23 45 67
        mov dword [pf_req + 20], 0xEFCDAB89     ; rows 4..7: 89 AB CD EF
        mov word [st_x], 16
        mov word [st_y], 64
        mov word [st_w], 24
        mov word [st_h], 16
        mov word [st_val], 0xFFFF
        call stage_rect
        mov dword [pf_req + 24], 0
        mov ax, 32
        mov di, pf_req
        call provider_call
        call sync_op
        mov si, msg_pd1
        mov [dmp_tag], si
        mov word [dmp_x], 16
        mov word [dmp_y], 64
        call dump_rect
        ; PD2: the pf2 glyph at (16,96).
        mov word [pf_req + 2], 96
        mov dword [pf_req + 16], 0x020202FE     ; rows 0..3: FE 02 02 02
        mov dword [pf_req + 20], 0x00000000     ; rows 4..7: 00 00 00 00
        mov word [st_y], 96
        call stage_rect
        mov ax, 32
        mov di, pf_req
        call provider_call
        call sync_op
        mov si, msg_pd2
        mov [dmp_tag], si
        mov word [dmp_y], 96
        call dump_rect

.section_l:
        ; ================= Section L: lines =================
        ; Stage the whole line area to background 0 via the CPU.
        mov word [st_x], 0
        mov word [st_y], 290
        mov word [st_w], 520
        mov word [st_h], 240
        mov word [st_val], 0x0000
        call stage_rect
        ; Horizontal (5,300)-(60,300).
        mov word [line_req + 0], 5
        mov word [line_req + 2], 300
        mov word [line_req + 4], 60
        mov word [line_req + 6], 300
        mov dword [line_req + 8], 0xFFFF
        mov dword [line_req + 12], 0
        mov ax, 33
        mov di, line_req
        call provider_call
        mov [lh_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        call sync_op
        mov word [lp_y], 300
        mov word [lp_x], 5
.lh_loop:
        cmp word [lp_x], 60
        ja .lh_ends
        mov ax, [lp_x]
        mov [fb_x], ax
        mov ax, [lp_y]
        mov [fb_y], ax
        mov word [fb_val], 0xFFFF
        call expect_px_l
        dec word [fb_y]
        mov word [fb_val], 0x0000
        call expect_px_l
        add word [fb_y], 2
        call expect_px_l
        inc word [lp_x]
        jmp .lh_loop
.lh_ends:
        mov word [fb_x], 4
        mov word [fb_y], 300
        mov word [fb_val], 0x0000
        call expect_px_l
        mov word [fb_x], 61
        call expect_px_l
        ; Vertical (400,300)-(400,370).
        mov word [line_req + 0], 400
        mov word [line_req + 2], 300
        mov word [line_req + 4], 400
        mov word [line_req + 6], 370
        mov dword [line_req + 8], 0xFFFF
        mov ax, 33
        mov di, line_req
        call provider_call
        mov [lv_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        call sync_op
        mov word [lp_x], 400
        mov word [lp_y], 300
.lv_loop:
        cmp word [lp_y], 370
        ja .lv_ends
        mov ax, [lp_x]
        mov [fb_x], ax
        mov ax, [lp_y]
        mov [fb_y], ax
        mov word [fb_val], 0xFFFF
        call expect_px_l
        dec word [fb_x]
        mov word [fb_val], 0x0000
        call expect_px_l
        add word [fb_x], 2
        call expect_px_l
        inc word [lp_y]
        jmp .lv_loop
.lv_ends:
        mov word [fb_x], 400
        mov word [fb_y], 299
        mov word [fb_val], 0x0000
        call expect_px_l
        mov word [fb_y], 371
        call expect_px_l
        ; Single point (500,500).
        mov word [line_req + 0], 500
        mov word [line_req + 2], 500
        mov word [line_req + 4], 500
        mov word [line_req + 6], 500
        mov dword [line_req + 8], 0x1234
        mov ax, 33
        mov di, line_req
        call provider_call
        mov [lp_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        call sync_op
        mov word [fb_x], 500
        mov word [fb_y], 500
        mov word [fb_val], 0x1234
        call expect_px_l
        mov word [fb_val], 0x0000
        dec word [fb_x]
        call expect_px_l
        add word [fb_x], 2
        call expect_px_l
        dec word [fb_x]
        dec word [fb_y]
        call expect_px_l
        add word [fb_y], 2
        call expect_px_l
        ; Reversed horizontal (60,320)-(5,320): same pixels as
        ; the forward direction.
        mov word [line_req + 0], 60
        mov word [line_req + 2], 320
        mov word [line_req + 4], 5
        mov word [line_req + 6], 320
        mov dword [line_req + 8], 0xAAAA
        mov ax, 33
        mov di, line_req
        call provider_call
        mov [lr_rc], ax
        mov bx, 0
        mov cx, 0
        call expect2
        call sync_op
        mov word [lp_x], 5
.lr_loop:
        cmp word [lp_x], 60
        ja .diag
        mov ax, [lp_x]
        mov [fb_x], ax
        mov word [fb_y], 320
        mov word [fb_val], 0xAAAA
        call expect_px_l
        dec word [fb_y]
        mov word [fb_val], 0x0000
        call expect_px_l
        add word [fb_y], 2
        call expect_px_l
        inc word [lp_x]
        jmp .lr_loop
.diag:
        ; Diagonal (10,400)-(40,430): refused INVALID_RECT in
        ; both worlds, and nothing painted along it.
        mov word [line_req + 0], 10
        mov word [line_req + 2], 400
        mov word [line_req + 4], 40
        mov word [line_req + 6], 430
        mov dword [line_req + 8], 0xFFFF
        mov ax, 33
        mov di, line_req
        call provider_call
        mov [ld_rc], ax
        mov bx, 4
        mov cx, 4
        call expect2
        mov word [fb_x], 10
        mov word [fb_y], 400
        mov word [fb_val], 0x0000
        call expect_px_l
        mov word [fb_x], 25
        mov word [fb_y], 415
        call expect_px_l
        mov word [fb_x], 40
        mov word [fb_y], 430
        call expect_px_l
        cmp word [l_mm], 0
        je .release
        inc word [fail_count]

.release:
        ; ReleaseHw (op 6) before the INT 10h text restore.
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
        ; Restore 80x25 text mode (INT 10h AX=0003h) via DPMI RM int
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

        ; Print the four summary lines and exit with the verdict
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
        movzx ax, byte [cap_rop3]
        call append_dec16
        mov si, msg_l2_cappat
        call append_str
        movzx ax, byte [cap_pat]
        call append_dec16
        mov si, msg_l2_capline
        call append_str
        movzx ax, byte [cap_line]
        call append_dec16
        mov si, msg_l2_rfrc
        call append_str
        mov ax, [rf_rc]
        call append_dec16
        mov si, msg_l2_rfmm
        call append_str
        mov ax, [rf_mm]
        call append_dec16
        mov si, msg_l2_rbad
        call append_str
        mov ax, [rbad_rc]
        call append_dec16
        mov si, msg_l2_rbrc
        call append_str
        mov ax, [rb_rc]
        call append_dec16
        mov si, msg_l2_rbmm
        call append_str
        mov ax, [rb_mm]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line3
        call append_str
        mov ax, [rp_rc]
        call append_dec16
        mov si, msg_l3_rpmm
        call append_str
        mov ax, [rp_mm]
        call append_dec16
        mov si, msg_l3_patval
        call append_str
        mov ax, [patval]
        call append_dec16
        mov si, msg_l3_pfrc
        call append_str
        mov ax, [pf_rc]
        call append_dec16
        mov si, msg_l3_pfmm
        call append_str
        mov ax, [pf_mm]
        call append_dec16
        mov si, msg_l3_ptrc
        call append_str
        mov ax, [pt_rc]
        call append_dec16
        mov si, msg_l3_ptmm
        call append_str
        mov ax, [pt_mm]
        call append_dec16
        mov si, msg_l3_pfbad
        call append_str
        mov ax, [pfbad_rc]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov di, out_buf
        mov si, msg_line4
        call append_str
        mov ax, [lh_rc]
        call append_dec16
        mov si, msg_l4_lv
        call append_str
        mov ax, [lv_rc]
        call append_dec16
        mov si, msg_l4_lp
        call append_str
        mov ax, [lp_rc]
        call append_dec16
        mov si, msg_l4_lr
        call append_str
        mov ax, [lr_rc]
        call append_dec16
        mov si, msg_l4_ld
        call append_str
        mov ax, [ld_rc]
        call append_dec16
        mov si, msg_l4_lmm
        call append_str
        mov ax, [l_mm]
        call append_dec16
        mov si, msg_l4_rel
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

        mov di, out_buf
        mov si, msg_line5
        call append_str
        mov ax, [pf2_rc]
        call append_dec16
        mov si, msg_l5_pf2mm
        call append_str
        mov ax, [pf2_mm]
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

; --- Sync the provider (op 5) so readbacks see completed ops ---
sync_op:
        mov ax, 5
        xor di, di
        call provider_call
        ret

; --- Framebuffer word access through the client's own mapping ---
; fb_x/fb_y address the pixel, fb_val carries the value. All
; registers preserved; ES is set and restored internally.
fb_wr16:
        pushad
        push es
        mov es, [lfb_sel]
        movzx eax, word [fb_y]
        movzx ecx, word [sel_pitch]
        mul ecx
        movzx edx, word [fb_x]
        lea edi, [eax + edx*2]
        mov ax, [fb_val]
        mov [es:edi], ax
        pop es
        popad
        ret

fb_rd16:
        pushad
        push es
        mov es, [lfb_sel]
        movzx eax, word [fb_y]
        movzx ecx, word [sel_pitch]
        mul ecx
        movzx edx, word [fb_x]
        lea edi, [eax + edx*2]
        mov ax, [es:edi]
        mov [fb_val], ax
        pop es
        popad
        ret

; --- Stage a rectangle with a uniform word (st_x/st_y/st_w/st_h/st_val) ---
stage_rect:
        mov word [lp_y], 0
.sy:
        mov ax, [lp_y]
        cmp ax, [st_h]
        jae .done
        mov word [lp_x], 0
.sx:
        mov ax, [lp_x]
        cmp ax, [st_w]
        jae .nx
        mov ax, [st_x]
        add ax, [lp_x]
        mov [fb_x], ax
        mov ax, [st_y]
        add ax, [lp_y]
        mov [fb_y], ax
        mov ax, [st_val]
        mov [fb_val], ax
        call fb_wr16
        inc word [lp_x]
        jmp .sx
.nx:
        inc word [lp_y]
        jmp .sy
.done:
        ret

; --- ROP3 truth-table evaluation for one 16-bit pixel ---
; AL = rop byte, BX = P, CX = S, DX = D. Returns AX = result.
; One bit at a time from the ABI's definition (result bit =
; bit (P<<2)|(S<<1)|D of the byte), evaluated independently of
; the driver's own minterm code, so the readback comparison is
; a real cross-check.
rop3_word:
        push bx
        push cx
        push dx
        push si
        push di
        push bp
        mov ah, al                      ; rop byte, consumed LSB-first
        xor di, di                      ; result
        xor si, si                      ; truth-table index
.rl:
        cmp si, 8
        jae .dn
        shr ah, 1
        jnc .nx
        mov bp, bx                      ; P operand
        test si, 4
        jnz .p1
        not bp
.p1:
        test si, 2
        jnz .s1
        push cx
        not cx
        and bp, cx
        pop cx
        jmp .d1
.s1:
        and bp, cx
.d1:
        test si, 1
        jnz .dd1
        push dx
        not dx
        and bp, dx
        pop dx
        jmp .acc
.dd1:
        and bp, dx
.acc:
        or di, bp
.nx:
        inc si
        jmp .rl
.dn:
        mov ax, di
        pop bp
        pop di
        pop si
        pop dx
        pop cx
        pop bx
        ret

; --- Pattern bit at framebuffer coords (fb_x/fb_y) -> AX = 0/1 ---
; The ABI layout: rows 0..=3 in pat_lo, 4..=7 in pat_hi, one
; byte per row lowest-first, bit 7 = leftmost pixel; anchored
; to the framebuffer origin.
pat_bit:
        push bx
        push cx
        push dx
        mov cx, [fb_y]
        and cx, 7
        cmp cx, 4
        jae .hi
        mov eax, [pat_lo]
        jmp .have
.hi:
        sub cx, 4
        mov eax, [pat_hi]
.have:
        shl cx, 3
        shr eax, cl
        mov cx, [fb_x]
        and cx, 7
        mov dx, 7
        sub dx, cx
        mov cl, dl
        shr eax, cl
        and ax, 1
        pop dx
        pop cx
        pop bx
        ret

; --- Readback checks over the st_* rectangle; AX = mismatches ---
; check_fill: expected = ROP3(chk_rop, P=chk_p, S=chk_p, D=chk_d)
check_fill:
        mov word [mm_count], 0
        mov word [lp_y], 0
.y:
        mov ax, [lp_y]
        cmp ax, [st_h]
        jae .done
        mov word [lp_x], 0
.x:
        mov ax, [lp_x]
        cmp ax, [st_w]
        jae .nx
        mov ax, [st_x]
        add ax, [lp_x]
        mov [fb_x], ax
        mov ax, [st_y]
        add ax, [lp_y]
        mov [fb_y], ax
        call fb_rd16
        mov al, [chk_rop]
        mov bx, [chk_p]
        mov cx, [chk_p]
        mov dx, [chk_d]
        call rop3_word
        cmp ax, [fb_val]
        je .ok
        inc word [mm_count]
.ok:
        inc word [lp_x]
        jmp .x
.nx:
        inc word [lp_y]
        jmp .y
.done:
        mov ax, [mm_count]
        ret

; check_blit: the st_* rect is the DESTINATION (chk_s at
; st_sx/st_sy is its source); expected dst = ROP3(chk_rop,
; P=0xFFFF, S=chk_s, D=chk_d), and every source pixel must
; still equal chk_s.
check_blit:
        mov word [mm_count], 0
        mov word [lp_y], 0
.y:
        mov ax, [lp_y]
        cmp ax, [st_h]
        jae .done
        mov word [lp_x], 0
.x:
        mov ax, [lp_x]
        cmp ax, [st_w]
        jae .nx
        mov ax, [st_sx]
        add ax, [lp_x]
        mov [fb_x], ax
        mov ax, [st_sy]
        add ax, [lp_y]
        mov [fb_y], ax
        call fb_rd16
        mov ax, [fb_val]
        cmp ax, [chk_s]
        je .src_ok
        inc word [mm_count]
.src_ok:
        mov ax, [st_x]
        add ax, [lp_x]
        mov [fb_x], ax
        mov ax, [st_y]
        add ax, [lp_y]
        mov [fb_y], ax
        call fb_rd16
        mov al, [chk_rop]
        mov bx, 0xFFFF
        mov cx, [chk_s]
        mov dx, [chk_d]
        call rop3_word
        cmp ax, [fb_val]
        je .ok
        inc word [mm_count]
.ok:
        inc word [lp_x]
        jmp .x
.nx:
        inc word [lp_y]
        jmp .y
.done:
        mov ax, [mm_count]
        ret

; check_const: every pixel of the st_* rect must equal chk_d.
check_const:
        mov word [mm_count], 0
        mov word [lp_y], 0
.y:
        mov ax, [lp_y]
        cmp ax, [st_h]
        jae .done
        mov word [lp_x], 0
.x:
        mov ax, [lp_x]
        cmp ax, [st_w]
        jae .nx
        mov ax, [st_x]
        add ax, [lp_x]
        mov [fb_x], ax
        mov ax, [st_y]
        add ax, [lp_y]
        mov [fb_y], ax
        call fb_rd16
        mov ax, [fb_val]
        cmp ax, [chk_d]
        je .ok
        inc word [mm_count]
.ok:
        inc word [lp_x]
        jmp .x
.nx:
        inc word [lp_y]
        jmp .y
.done:
        mov ax, [mm_count]
        ret

; check_pattern: set bits must be chk_fg, clear bits chk_d
; (bg for the opaque pass, the staged keep-value for the
; transparent pass).
check_pattern:
        mov word [mm_count], 0
        mov word [lp_y], 0
.y:
        mov ax, [lp_y]
        cmp ax, [st_h]
        jae .done
        mov word [lp_x], 0
.x:
        mov ax, [lp_x]
        cmp ax, [st_w]
        jae .nx
        mov ax, [st_x]
        add ax, [lp_x]
        mov [fb_x], ax
        mov ax, [st_y]
        add ax, [lp_y]
        mov [fb_y], ax
        call pat_bit
        test ax, ax
        jz .clear
        mov ax, [chk_fg]
        jmp .cmp
.clear:
        mov ax, [chk_d]
.cmp:
        mov [exp_val], ax
        call fb_rd16
        mov ax, [fb_val]
        cmp ax, [exp_val]
        je .ok
        inc word [mm_count]
.ok:
        inc word [lp_x]
        jmp .x
.nx:
        inc word [lp_y]
        jmp .y
.done:
        mov ax, [mm_count]
        ret

; --- Print the dmp_w x dmp_h tile at (dmp_x, dmp_y) as text --
; '#' = [dmp_fg], '.' = [dmp_bg], '?' = anything else. The line
; prefix is the $-string whose offset is in [dmp_tag], followed
; by the decimal row index. Evidence for the pattern sections;
; reads the framebuffer only, changes no verdict state.
dump_rect:
        mov word [lp_y], 0
.row:
        mov ax, [lp_y]
        cmp ax, [dmp_h]
        jae .done
        mov di, out_buf
        mov si, [dmp_tag]
        call append_str
        mov ax, [lp_y]
        call append_dec16
        mov si, msg_pd_colon
        call append_str
        mov word [lp_x], 0
.col:
        mov ax, [lp_x]
        cmp ax, [dmp_w]
        jae .eol
        mov ax, [dmp_x]
        add ax, [lp_x]
        mov [fb_x], ax
        mov ax, [dmp_y]
        add ax, [lp_y]
        mov [fb_y], ax
        call fb_rd16
        mov ax, [fb_val]
        cmp ax, [dmp_fg]
        je .fgc
        cmp ax, [dmp_bg]
        je .bgc
        mov al, '?'
        jmp .put
.fgc:
        mov al, '#'
        jmp .put
.bgc:
        mov al, '.'
.put:
        call append_ch
        inc word [lp_x]
        jmp .col
.eol:
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm
        inc word [lp_y]
        jmp .row
.done:
        ret

; --- Line-section pixel expectation: fb_x/fb_y must hold fb_val ---
; Counts into l_mm (the section reports one failure for any
; nonzero count, and the count itself is in the log).
expect_px_l:
        push ax
        mov ax, [fb_val]
        mov [exp_val], ax
        call fb_rd16
        mov ax, [fb_val]
        cmp ax, [exp_val]
        je .ok
        inc word [l_mm]
.ok:
        pop ax
        ret

; --- Real-mode helper: find the 800x600x16 RGB565 LFB mode ---
; Mirrors VBESURF's finder, including the RGB565 requirement (red
; field at 11) from the VBESCRL lesson.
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

; --- BIOS tick helpers for the visible pause ---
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
cap_rop3:       db 0
cap_pat:        db 0
cap_line:       db 0
lfb_active:     db 0
abi_version:    dd 0
wt_start:       dd 0
; Result codes start at FFFFh so the log distinguishes "op not run"
; (skipped by a branch) from a genuine rc of 0.
rf_rc:          dw 0xFFFF
rbad_rc:        dw 0xFFFF
rb_rc:          dw 0xFFFF
rp_rc:          dw 0xFFFF
pf_rc:          dw 0xFFFF
pt_rc:          dw 0xFFFF
pfbad_rc:       dw 0xFFFF
lh_rc:          dw 0xFFFF
lv_rc:          dw 0xFFFF
lp_rc:          dw 0xFFFF
lr_rc:          dw 0xFFFF
ld_rc:          dw 0xFFFF
rel_rc:         dw 0xFFFF
patval:         dw 0xFFFF
rf_mm:          dw 0
rb_mm:          dw 0
rp_mm:          dw 0
pf_mm:          dw 0
pt_mm:          dw 0
pf2_rc:         dw 0xFFFF
pf2_mm:         dw 0
dmp_tag:        dw 0
dmp_x:          dw 0
dmp_y:          dw 0
dmp_w:          dw 24
dmp_h:          dw 16
dmp_fg:         dw 0xF800
dmp_bg:         dw 0x001F
l_mm:           dw 0
fail_count:     dw 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
; Staging / checking scratch (all loop state lives in memory so
; the helpers can preserve every register).
st_x:           dw 0
st_y:           dw 0
st_w:           dw 0
st_h:           dw 0
st_val:         dw 0
st_sx:          dw 100
st_sy:          dw 100
lp_x:           dw 0
lp_y:           dw 0
fb_x:           dw 0
fb_y:           dw 0
fb_val:         dw 0
exp_val:        dw 0
mm_count:       dw 0
chk_rop:        db 0
chk_p:          dw 0
chk_s:          dw 0
chk_d:          dw 0
chk_fg:         dw 0
pat_lo:         dd 0
pat_hi:         dd 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
fill_req:       times 16 db 0
blit_req:       times 16 db 0
pf_req:         times 28 db 0
line_req:       times 16 db 0
fill_rops:      db 0xF0, 0xCC, 0x33, 0x66, 0x88, 0xEE
blit_rops:      db 0xCC, 0x66, 0x88, 0xEE, 0x33, 0xBB

mode_count:     dw 0
sel_mode:       dw 0
sel_w:          dw 0
sel_h:          dw 0
sel_bpp:        db 0
sel_pitch:      dw 0
sel_phys:       dd 0
fb_size:        dd 0
aperture:       dd 0

dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0
lfb_lin:        dd 0
lfb_sel:        dw 0

msg_no_provider: db 'VBEACCQ: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBEACCQ: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBEACCQ: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBEACCQ: unsupported ABI version (need 1.4+)', 13, 10, '$'
msg_no_mode:    db 'VBEACCQ: no 800x600x16 RGB565 LFB mode or aperture too small', 13, 10, '$'
msg_no_dpmi:    db 'VBEACCQ: no 32-bit DPMI host', 13, 10, '$'
msg_map_fail:   db 'VBEACCQ: LFB physical mapping failed', 13, 10, '$'
msg_sel_fail:   db 'VBEACCQ: LFB selector setup failed', 13, 10, '$'
msg_mode_fail:  db 'VBEACCQ: VBE mode switch failed', 13, 10, '$'
msg_line1:      db 'VBEACCQ mode=$'
msg_l1_rs:      db ' red_shift=$'
msg_l1_backend: db ' backend=$'
msg_l1_abi:     db ' abi=$'
msg_l1_aperture: db ' aperture=$'
msg_l1_trident: db ' trident=$'
msg_line2:      db 'VBEACCQ caprop=$'
msg_l2_cappat:  db ' cappat=$'
msg_l2_capline: db ' capline=$'
msg_l2_rfrc:    db ' rf_rc=$'
msg_l2_rfmm:    db ' rf_mm=$'
msg_l2_rbad:    db ' rbad=$'
msg_l2_rbrc:    db ' rb_rc=$'
msg_l2_rbmm:    db ' rb_mm=$'
msg_line3:      db 'VBEACCQ rp_rc=$'
msg_l3_rpmm:    db ' rp_mm=$'
msg_l3_patval:  db ' patval=$'
msg_l3_pfrc:    db ' pf_rc=$'
msg_l3_pfmm:    db ' pf_mm=$'
msg_l3_ptrc:    db ' pt_rc=$'
msg_l3_ptmm:    db ' pt_mm=$'
msg_l3_pfbad:   db ' pfbad=$'
msg_line5:      db 'VBEACCQ pf2_rc=$'
msg_pd1:        db 'PD1 r$'
msg_pd2:        db 'PD2 r$'
msg_pd_colon:   db ': $'
msg_l5_pf2mm:   db ' pf2_mm=$'
msg_line4:      db 'VBEACCQ lh=$'
msg_l4_lv:      db ' lv=$'
msg_l4_lp:      db ' lp=$'
msg_l4_lr:      db ' lr=$'
msg_l4_ld:      db ' ld=$'
msg_l4_lmm:     db ' l_mm=$'
msg_l4_rel:     db ' rel=$'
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
