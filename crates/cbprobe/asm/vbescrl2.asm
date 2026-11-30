; =============================================================================
; VBESCRL2.COM - VBE.JLM downward-BitBlt failure discrimination (H1/H2/H3)
; =============================================================================
; Usage:
;   VBESCRL2   Discover VBE.JLM (DDB 0xFD04), then run three sections.
;              Each section starts from a fresh ReleaseHw + BIOS mode
;              set + SetLfb, re-reads caps, and prints a header naming
;              the configured backend before running two BitBlt cases
;              against the VBESCRL coordinate oracle
;              P(x,y) = ((y & 0xFF) << 8) | (x & 0xFF):
;                case 1: src(32,32) -> dst(32,48), 64x64 (control)
;                case 2: src(0,0) -> dst(0,60), 800x500 (scroll-up
;                        geometry; the downward copy that is broken on
;                        silicon)
;              Sections:
;                A: 800x600x16 RGB565, no fill before the cases.
;                B: 800x600x16 RGB565, ONE full-screen FillRect right
;                   after SetLfb, then seed and cases as usual.
;                C: 800x600x32, no fill before the cases.
;
; Why this exists: on the DynaBook (800x600x16 RGB565, backend=2)
; downward BitBlts (dst_y > src_y) are broken - the destination keeps
; its own data and rows below the rect take damage - while upward
; copies are clean and the software engine is clean at every geometry
; VBESCRL tested. Three candidate mechanisms, one run to separate
; them:
;   H1: the GE ignores the driver's YNEG direction programming.
;       Then every downward case fails in every section, including
;       the 64x64 control.
;   H2: blits only work after a FillRect has written the OPER
;       register's post-fill state (eng_oper | 0x40). VBEBENCH's
;       passing silicon session ran 32 fills before its blits, which
;       would have masked this. Then section A fails and section B
;       (identical except for one fill) passes.
;   H3: the failure is specific to the 16bpp mode programming. Then
;       sections A and B fail and section C (32bpp, VBEBENCH's
;       passing format) passes.
; A section whose mode cannot be configured counts as a failure and
; prints why; the remaining sections still run.
;
; Section C pixel format: the pattern stays the u16 coordinate value,
; stored in the low 16 bits of each 32-bit pixel with 0 in the high
; 16 bits, and verified the same way (full dword compare; the report
; prints the low word of a mismatching pixel, as in 16bpp).
;
; Transport: Ping/GetCaps run in real mode via direct far calls to
; the INT 2Fh AX=1684h entry (VBEDIAG pattern). Once DPMI is entered
; there is no way back to real mode mid-run, so ReleaseHw/SetLfb/
; GetCaps/FillRect/BitBlt/Sync go through a DPMI 0301h simulated
; real-mode far call (VBEBENCH bench_provider pattern). All provider
; buffers live in this COM image, i.e. in conventional memory.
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
        ; 3. GetCaps (op 1): require rc=0 and ABI 1.0. Per-section
        ; backends are re-read after each SetLfb, when they describe
        ; the configured engine rather than the idle one.
        mov di, caps_buf
        mov ax, 0x0001
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .caps_fail
        cmp dword [caps_buf], 0x00010000
        jne .abi_fail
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
        ; 4. Query VBE 2.0 controller info (INT 10h AX=4F00h)
        mov di, vbe_info
        mov cx, 256
        xor ax, ax
        rep stosw
        mov dword [vbe_info], 0x32454256        ; 'VBE2'
        mov ax, 0x4F00
        mov di, vbe_info
        int 0x10
        cmp ax, 0x004F
        jne .no_vbe
        cmp dword [vbe_info], 0x41534556        ; 'VESA'
        jne .no_vbe

        ; Copy VideoModePtr list locally (up to 128 modes)
        mov ax, [vbe_info + 16]
        mov si, [vbe_info + 14]
        mov dx, ax
        or dx, si
        jz .no_vbe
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

        ; Find the two section modes. A missing mode is NOT fatal
        ; here: its section reports the failure in protected mode,
        ; so one run still discriminates the remaining hypotheses.
        mov byte [want_bpp], 16
        mov byte [want_red], 11                 ; RGB565
        call find_mode
        cmp word [sel_mode], 0
        je .skip16
        mov word [save_dest], mode16_params
        call save_params
.skip16:
        mov byte [want_bpp], 32
        mov byte [want_red], 16                 ; red in the third byte
        call find_mode
        cmp word [sel_mode], 0
        je .skip32
        mov word [save_dest], mode32_params
        call save_params
.skip32:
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

        ; 6. Run sections A, B, C in order
        mov word [sec_idx], 0
.sec_loop:
        mov bx, [sec_idx]
        imul bx, bx, 4
        mov al, [sections + bx + 0]
        mov [sec_letter], al
        mov al, [sections + bx + 1]
        mov [sec_fill], al
        mov ax, [sections + bx + 2]
        mov [sec_params], ax
        call run_section
        inc word [sec_idx]
        cmp word [sec_idx], 3
        jb .sec_loop

        ; 7. Final ReleaseHw (op 6): cleanup only. Sections own their
        ; verdicts, so its status is not counted here.
        mov ax, 6
        xor di, di
        call provider_call
        mov byte [lfb_active], 0

        ; 8. Restore 80x25 text mode (INT 10h AX=0003h) via DPMI RM int
        call clear_rmregs
        mov word [rm_eax], 0x0003
        mov bx, 0x0010
        call dpmi_rm_int

        ; Free our LFB selector and physical mapping (verdict-neutral)
        call teardown_mapping

        ; 9. Print the DONE line and exit with the verdict
        mov di, out_buf
        mov si, msg_done
        call append_str
        mov ax, [failures]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov ax, 0x4C01
        cmp word [failures], 0
        jne .exit
        mov ax, 0x4C00
.exit:
        int 0x21

.no_vbe:
        mov si, msg_no_vbe
        call print_str_rm
        mov ax, 0x4C03
        int 0x21

.no_dpmi:
        mov si, msg_no_dpmi
        call print_str_rm
        mov ax, 0x4C03
        int 0x21

; --- One section: fresh ReleaseHw + mode set + SetLfb, then cases ------
; Section descriptor in [sec_letter], [sec_fill], [sec_params]. Any
; configuration failure prints "VBESCRL2 section=<L> failed: <why>",
; counts one failure, and returns so the next section still runs.
run_section:
        mov bx, [sec_params]
        cmp byte [bx + 20], 0
        jne .have_mode
        mov si, rsn_no_mode
        xor ax, ax
        call report_section_fail
        ret
.have_mode:
        call load_params

        ; Fresh ReleaseHw (op 6): resets any mode a previous section
        ; (or a previous program against this resident JLM) left
        ; configured. Its status is ignored by design - on a cold
        ; provider there is nothing to release; the SetLfb below is
        ; the step whose status gates the section.
        mov ax, 6
        xor di, di
        call provider_call
        mov byte [lfb_active], 0

        ; (Re)build our DPMI mapping for this section's framebuffer
        call teardown_mapping
        call setup_mapping
        jnc .mapped
        mov si, rsn_mapping
        xor ax, ax
        call report_section_fail
        ret
.mapped:
        ; BIOS mode set (INT 10h AX=4F02h, LFB bit) via DPMI RM int
        call clear_rmregs
        mov word [rm_eax], 0x4F02
        mov ax, [sel_mode]
        or ax, 0x4000                           ; bit 14 = Linear Framebuffer
        mov [rm_ebx], ax
        mov bx, 0x0010
        call dpmi_rm_int
        jc .mode_fail
        cmp word [rm_eax], 0x004F
        jne .mode_fail
        jmp .mode_ok
.mode_fail:
        mov si, rsn_modeset
        xor ax, ax
        call report_section_fail
        ret
.mode_ok:
        ; Build VbeModeDesc and SetLfb (op 2) via the 0301h transport
        mov ax, [sel_w]
        mov [mode_desc + 0], ax
        mov ax, [sel_h]
        mov [mode_desc + 2], ax
        movzx eax, word [sel_pitch]
        mov [mode_desc + 4], eax
        mov al, [sel_bpp]
        mov [mode_desc + 8], al
        mov al, [sel_red_shift]
        mov [mode_desc + 9], al
        mov al, [sel_green_shift]
        mov [mode_desc + 10], al
        mov al, [sel_blue_shift]
        mov [mode_desc + 11], al
        mov eax, [sel_phys]
        mov [mode_desc + 12], eax
        mov eax, [fb_size]
        mov [mode_desc + 16], eax
        mov ax, [sel_mode]
        or ax, 0x4000
        mov [mode_desc + 20], ax
        mov word [mode_desc + 22], 0
        mov ax, 2
        mov di, mode_desc
        call provider_call
        test ax, ax
        jz .setlfb_ok
        mov si, rsn_setlfb
        call report_section_fail_rc
        ret
.setlfb_ok:
        mov byte [lfb_active], 1

        ; Re-read caps now that the mode is configured: this backend
        ; byte names the engine the cases below actually run on.
        mov ax, 1
        mov di, caps_buf
        call provider_call
        test ax, ax
        jz .caps_ok
        mov si, rsn_caps
        call report_section_fail_rc
        ret
.caps_ok:
        mov al, [caps_buf + 13]
        mov [backend_byte], al

        ; Header: VBESCRL2 section=<L> mode=<hex> red_shift=<n> backend=<n>
        mov di, out_buf
        mov si, msg_section
        call append_str
        mov al, [sec_letter]
        call append_ch
        mov si, msg_mode
        call append_str
        mov ax, [sel_mode]
        call append_hex16
        mov si, msg_red_shift
        call append_str
        movzx ax, byte [sel_red_shift]
        call append_dec16
        mov si, msg_backend
        call append_str
        movzx ax, byte [backend_byte]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        ; Section B only: ONE full-screen FillRect (op 3) immediately
        ; after SetLfb - the H2 probe. The fill's pixels are irrelevant
        ; (the cases re-seed by CPU); what matters is the OPER state a
        ; fill leaves behind. Sync so the CPU seeding cannot race it.
        cmp byte [sec_fill], 0
        je .cases
        mov word [fill_req + 0], 0
        mov word [fill_req + 2], 0
        mov ax, [sel_w]
        mov [fill_req + 4], ax
        mov ax, [sel_h]
        mov [fill_req + 6], ax
        mov dword [fill_req + 8], 0x00001234    ; any native color
        mov dword [fill_req + 12], 0xF0         ; ROP = PATCOPY
        mov ax, 3
        mov di, fill_req
        call provider_call
        test ax, ax
        jnz .fill_fail
        mov ax, 5
        xor di, di
        call provider_call
        test ax, ax
        jz .cases
.fill_fail:
        mov si, rsn_fill
        call report_section_fail_rc
        ret

.cases:
        mov word [case_idx], 0
.case_loop:
        call run_case
        inc word [case_idx]
        cmp word [case_idx], 2
        jb .case_loop
        ret

; --- Report a section configuration failure -----------------------------
; SI = reason fragment. report_section_fail prints without a status
; code; report_section_fail_rc appends " rc=<AX>".
report_section_fail:
        mov word [fail_rc_flag], 0
        jmp build_section_fail
report_section_fail_rc:
        mov [fail_rc], ax
        mov word [fail_rc_flag], 1
build_section_fail:
        inc word [failures]
        mov di, out_buf
        push si                                 ; reason survives the prefix
        mov si, msg_section
        call append_str
        mov al, [sec_letter]
        call append_ch
        mov si, msg_failed
        call append_str
        pop si
        call append_str
        cmp word [fail_rc_flag], 0
        je .no_rc
        mov si, msg_rc
        call append_str
        mov ax, [fail_rc]
        call append_dec16
.no_rc:
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm
        ret

; --- One blit case: seed, blit, sync, verify, report -------------------
; Case geometry comes from the cases table (sx, sy, dx, dy, w, h).
run_case:
        ; Load this case's geometry into the blit request
        mov bx, [case_idx]
        imul bx, bx, 12
        mov ax, [cases + bx + 0]
        mov [blit_req + 0], ax
        mov ax, [cases + bx + 2]
        mov [blit_req + 2], ax
        mov ax, [cases + bx + 4]
        mov [blit_req + 4], ax
        mov ax, [cases + bx + 6]
        mov [blit_req + 6], ax
        mov ax, [cases + bx + 8]
        mov [blit_req + 8], ax
        mov ax, [cases + bx + 10]
        mov [blit_req + 10], ax
        mov dword [blit_req + 12], 0xCC         ; ROP = SRCCOPY

        mov dword [case_mismatches], 0
        call seed_screen

        ; BitBlt (op 4)
        mov ax, 4
        mov di, blit_req
        call provider_call
        test ax, ax
        jnz .provider_error
        ; Sync (op 5): CPU reads of VRAM are only valid after this
        mov ax, 5
        xor di, di
        call provider_call
        test ax, ax
        jnz .provider_error

        call verify_screen

        ; Report: VBESCRL2 case=<L>.<n> mismatches=<m>
        ;         [first=(x,y,exp,got) last=(x,y)]
        mov di, out_buf
        mov si, msg_case
        call append_str
        mov al, [sec_letter]
        call append_ch
        mov al, '.'
        call append_ch
        mov ax, [case_idx]
        inc ax
        call append_dec16
        mov si, msg_case_mismatches
        call append_str
        mov eax, [case_mismatches]
        call append_dec32
        cmp dword [case_mismatches], 0
        je .report_done
        inc word [failures]
        mov si, msg_case_first
        call append_str
        mov ax, [first_x]
        call append_dec16
        mov al, ','
        call append_ch
        mov ax, [first_y]
        call append_dec16
        mov al, ','
        call append_ch
        mov ax, [first_exp]
        call append_hex16
        mov al, ','
        call append_ch
        mov ax, [first_got]
        call append_hex16
        mov al, ')'
        call append_ch
        mov si, msg_case_last
        call append_str
        mov ax, [last_x]
        call append_dec16
        mov al, ','
        call append_ch
        mov ax, [last_y]
        call append_dec16
        mov al, ')'
        call append_ch
.report_done:
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm
        ret

.provider_error:
        ; AX = provider status; abort this case, count it failed
        mov [prov_rc_save], ax
        inc word [failures]
        mov di, out_buf
        mov si, msg_case
        call append_str
        mov al, [sec_letter]
        call append_ch
        mov al, '.'
        call append_ch
        mov ax, [case_idx]
        inc ax
        call append_dec16
        mov si, msg_case_rc
        call append_str
        mov ax, [prov_rc_save]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm
        ret

; --- Load a section's mode parameter block into the sel_* variables ----
; BX = block offset on entry.
load_params:
        mov ax, [bx + 0]
        mov [sel_mode], ax
        mov ax, [bx + 2]
        mov [sel_w], ax
        mov ax, [bx + 4]
        mov [sel_h], ax
        mov ax, [bx + 6]
        mov [sel_pitch], ax
        mov eax, [bx + 8]
        mov [sel_phys], eax
        mov eax, [bx + 12]
        mov [fb_size], eax
        mov al, [bx + 16]
        mov [sel_bpp], al
        mov al, [bx + 17]
        mov [sel_red_shift], al
        mov al, [bx + 18]
        mov [sel_green_shift], al
        mov al, [bx + 19]
        mov [sel_blue_shift], al
        ; Pixel stride for the verify walk: 2 bytes at 16bpp, 4 at 32.
        mov dword [pix_adv], 2
        cmp byte [sel_bpp], 32
        jne .done
        mov dword [pix_adv], 4
.done:
        ret

; --- Copy the sel_* variables into the block at [save_dest] ------------
save_params:
        mov bx, [save_dest]
        mov ax, [sel_mode]
        mov [bx + 0], ax
        mov ax, [sel_w]
        mov [bx + 2], ax
        mov ax, [sel_h]
        mov [bx + 4], ax
        mov ax, [sel_pitch]
        mov [bx + 6], ax
        mov eax, [sel_phys]
        mov [bx + 8], eax
        mov eax, [fb_size]
        mov [bx + 12], eax
        mov al, [sel_bpp]
        mov [bx + 16], al
        mov al, [sel_red_shift]
        mov [bx + 17], al
        mov al, [sel_green_shift]
        mov [bx + 18], al
        mov al, [sel_blue_shift]
        mov [bx + 19], al
        mov byte [bx + 20], 1                   ; found flag
        ret

; --- DPMI mapping for the current sel_phys / fb_size --------------------
; Returns CF set on failure. On success [lfb_mapped] = 1.
setup_mapping:
        ; Map physical LFB via DPMI INT 31h AX=0800h
        mov eax, [sel_phys]
        mov cx, ax
        shr eax, 16
        mov bx, ax
        mov eax, [fb_size]
        mov di, ax
        shr eax, 16
        mov si, ax
        mov ax, 0x0800
        int 0x31
        jc .fail
        mov [lfb_lin + 0], cx
        mov [lfb_lin + 2], bx

        ; Allocate 1 LDT descriptor (INT 31h AX=0000h) for the LFB
        mov ax, 0x0000
        mov cx, 1
        int 0x31
        jc .fail_unmap
        mov [lfb_sel], ax

        ; Set selector base = lfb_lin (INT 31h AX=0007h)
        mov bx, [lfb_sel]
        mov dx, [lfb_lin + 0]
        mov cx, [lfb_lin + 2]
        mov ax, 0x0007
        int 0x31
        jc .fail_sel

        ; Set 32-bit RW data access rights (INT 31h AX=0009h, CX=0xC0F3)
        mov bx, [lfb_sel]
        mov cx, 0xC0F3
        mov ax, 0x0009
        int 0x31
        jc .fail_sel

        ; Set selector limit = fb_size - 1 (page-granular if >= 1 MiB)
        mov eax, [fb_size]
        dec eax
        or eax, 0x00000FFF
        mov dx, ax
        shr eax, 16
        mov cx, ax
        mov bx, [lfb_sel]
        mov ax, 0x0008
        int 0x31
        jc .fail_sel

        mov byte [lfb_mapped], 1
        clc
        ret
.fail_sel:
        mov bx, [lfb_sel]
        mov ax, 0x0001
        int 0x31
.fail_unmap:
        mov cx, [lfb_lin + 0]
        mov bx, [lfb_lin + 2]
        mov ax, 0x0801
        int 0x31
.fail:
        stc
        ret

; --- Free the current DPMI mapping, if any (verdict-neutral) ------------
teardown_mapping:
        cmp byte [lfb_mapped], 0
        je .done
        mov bx, [lfb_sel]
        mov ax, 0x0001
        int 0x31
        mov cx, [lfb_lin + 0]
        mov bx, [lfb_lin + 2]
        mov ax, 0x0801
        int 0x31
        mov byte [lfb_mapped], 0
.done:
        ret

; --- Real-mode helper: find an 800x600 LFB mode --------------------------
; Inputs: [want_bpp], [want_red] (required RedFieldPosition). On success
; sel_mode != 0 and sel_* / fb_size describe the mode; geometry is
; validated before accepting (packed row must fit the pitch, physical
; base must be a sane page-aligned LFB address, end must not wrap).
find_mode:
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
        mov al, [want_bpp]
        cmp [mode_info + 25], al
        jne .fl_next
        mov al, [want_red]
        cmp [mode_info + 32], al                ; RedFieldPosition
        jne .fl_next
        cmp dword [mode_info + 40], 0
        je .fl_next
        ; Geometry validation (same checks VBESCRL applied to its
        ; single mode): framebuffer size, packed row within pitch,
        ; physical base sane and page-aligned, no end wrap.
        movzx eax, word [mode_info + 16]
        movzx edx, word [mode_info + 20]
        mul edx
        mov [fb_size], eax
        movzx eax, word [mode_info + 18]
        movzx edx, byte [mode_info + 25]
        shr edx, 3
        imul eax, edx
        movzx edx, word [mode_info + 16]
        cmp eax, edx
        ja .fl_next
        cmp dword [mode_info + 40], 0x100000
        jb .fl_next
        test dword [mode_info + 40], 0xFFF
        jnz .fl_next
        mov eax, [fb_size]
        add eax, 4095
        jc .fl_next
        and eax, 0xFFFFF000
        add eax, [mode_info + 40]
        jc .fl_next
        ; Accept: record the mode and its parameters
        mov [sel_mode], cx
        mov ax, [mode_info + 18]
        mov [sel_w], ax
        mov ax, [mode_info + 20]
        mov [sel_h], ax
        mov al, [mode_info + 25]
        mov [sel_bpp], al
        mov al, [mode_info + 32]
        mov [sel_red_shift], al
        mov al, [mode_info + 34]
        mov [sel_green_shift], al
        mov al, [mode_info + 36]
        mov [sel_blue_shift], al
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

; --- Seed pattern: the raw coordinate value itself ----------------------
; Input EAX=x, EDX=y; output EAX = ((y & 0xFF) << 8) | (x & 0xFF).
; Deliberately not a hash: a smeared or shifted blit changes the value
; at almost every pixel, and exp/got in the report decode directly to
; the coordinates the value came from.
seed_pattern:
        and eax, 0xFF
        and edx, 0xFF
        shl edx, 8
        or eax, edx
        ret

; --- Fill the whole visible screen with seed_pattern through the LFB ---
; 16bpp stores one u16 per pixel; 32bpp stores the pattern in the low
; 16 bits of each u32 with 0 in the high 16 bits (see header).
seed_screen:
        push es
        mov es, [lfb_sel]
        xor esi, esi
        xor edi, edi
.row:
        push edi
        xor ebx, ebx
.pixel:
        mov eax, ebx
        mov edx, esi
        call seed_pattern
        cmp byte [sel_bpp], 32
        je .st32
        a32 stosw
        jmp .next
.st32:
        a32 stosd
.next:
        inc ebx
        cmp bx, [sel_w]
        jb .pixel
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        inc esi
        cmp si, [sel_h]
        jb .row
        pop es
        ret

; --- Verify the whole screen against the post-blit model ----------------
; Destination rect pixels must hold the pattern of their source
; coordinates; every other pixel (border and outside rows included)
; must still hold the pattern of its own coordinates. The model assumes
; snapshot semantics for overlapping blits, the same oracle VBEBENCH's
; gpu_verify uses. Counts into case_mismatches and records the first
; and last mismatch coordinates (exp/got for the first, as hex).
verify_screen:
        push es
        mov es, [lfb_sel]
        xor esi, esi
        xor edi, edi
.row:
        push edi
        xor ebx, ebx
.pixel:
        mov eax, ebx
        mov edx, esi
        movzx ecx, word [blit_req + 4]          ; dx
        cmp eax, ecx
        jb .expected
        sub eax, ecx
        movzx ecx, word [blit_req + 8]          ; w
        cmp eax, ecx
        jae .original
        movzx ecx, word [blit_req + 6]          ; dy
        cmp edx, ecx
        jb .original
        sub edx, ecx
        movzx ecx, word [blit_req + 10]         ; h
        cmp edx, ecx
        jae .original
        movzx ecx, word [blit_req + 0]          ; sx
        add eax, ecx
        movzx ecx, word [blit_req + 2]          ; sy
        add edx, ecx
        jmp .expected
.original:
        mov eax, ebx
        mov edx, esi
.expected:
        call seed_pattern
        cmp byte [sel_bpp], 32
        je .cmp32
        cmp ax, [es:edi]
        je .next
        mov dx, [es:edi]
        jmp .mismatch
.cmp32:
        cmp eax, [es:edi]
        je .next
        mov edx, [es:edi]
.mismatch:
        cmp dword [case_mismatches], 0
        jne .counted
        mov [first_x], bx
        mov [first_y], si
        mov [first_exp], ax
        mov [first_got], dx
.counted:
        mov [last_x], bx
        mov [last_y], si
        inc dword [case_mismatches]
.next:
        add edi, [pix_adv]
        inc ebx
        cmp bx, [sel_w]
        jb .pixel
        pop edi
        movzx edx, word [sel_pitch]
        add edi, edx
        inc esi
        cmp si, [sel_h]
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

; Append AX as exactly 4 hex digits (exp/got in the case report decode
; as (y << 8) | x, so leading zeros carry information).
append_hex16:
        push ax
        push bx
        push cx
        mov bx, ax
        mov cx, 4
.h16:
        rol bx, 4
        mov al, bl
        and al, 0x0F
        add al, '0'
        cmp al, '9'
        jbe .h16_ok
        add al, 7
.h16_ok:
        call append_ch
        loop .h16
        pop cx
        pop bx
        pop ax
        ret

; --- Data ---
vbejlm_off:     dw 0
vbejlm_seg:     dw 0
backend_byte:   db 0
lfb_active:     db 0
lfb_mapped:     db 0
failures:       dw 0
case_idx:       dw 0
case_mismatches: dd 0
first_x:        dw 0
first_y:        dw 0
first_exp:      dw 0
first_got:      dw 0
last_x:         dw 0
last_y:         dw 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
prov_rc_save:   dw 0
fail_rc:        dw 0
fail_rc_flag:   dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0
blit_req:       times 16 db 0
fill_req:       times 16 db 0

; sx, sy, dx, dy, w, h
cases:
        dw 32, 32, 32, 48, 64, 64               ; 1: VBEBENCH case-3 control
        dw 0, 0, 0, 60, 800, 500                ; 2: scroll-up geometry

; Section table: letter, fill flag, mode parameter block (4 bytes each)
sec_idx:        dw 0
sec_letter:     db 0
sec_fill:       db 0
sec_params:     dw 0
sections:
        db 'A', 0
        dw mode16_params
        db 'B', 1
        dw mode16_params
        db 'C', 0
        dw mode32_params

; Mode parameter blocks (24 bytes): mode, w, h, pitch (words);
; phys, fb_size (dwords); bpp, red, green, blue (bytes); found (byte)
mode16_params:  times 24 db 0
mode32_params:  times 24 db 0
save_dest:      dw 0
want_bpp:       db 0
want_red:       db 0

mode_count:     dw 0
sel_mode:       dw 0
sel_w:          dw 0
sel_h:          dw 0
sel_bpp:        db 0
sel_red_shift:  db 0
sel_green_shift: db 0
sel_blue_shift: db 0
sel_pitch:      dw 0
sel_phys:       dd 0
fb_size:        dd 0
pix_adv:        dd 2
lfb_lin:        dd 0
lfb_sel:        dw 0

dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0

msg_no_provider: db 'VBESCRL2: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBESCRL2: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBESCRL2: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBESCRL2: unsupported ABI version (expected 00010000)', 13, 10, '$'
msg_no_vbe:     db 'VBESCRL2: no VBE 2.0 controller info', 13, 10, '$'
msg_no_dpmi:    db 'VBESCRL2: no 32-bit DPMI host', 13, 10, '$'
msg_section:    db 'VBESCRL2 section=$'
msg_mode:       db ' mode=$'
msg_red_shift:  db ' red_shift=$'
msg_backend:    db ' backend=$'
msg_failed:     db ' failed: $'
msg_rc:         db ' rc=$'
rsn_no_mode:    db 'no suitable mode$'
rsn_mapping:    db 'DPMI LFB mapping$'
rsn_modeset:    db 'VBE mode set$'
rsn_setlfb:     db 'SetLfb$'
rsn_caps:       db 'GetCaps$'
rsn_fill:       db 'FillRect$'
msg_case:       db 'VBESCRL2 case=$'
msg_case_mismatches: db ' mismatches=$'
msg_case_first: db ' first=($'
msg_case_last:  db ' last=($'
msg_case_rc:    db ' provider_rc=$'
msg_done:       db 'VBESCRL2_DONE failures=$'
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
