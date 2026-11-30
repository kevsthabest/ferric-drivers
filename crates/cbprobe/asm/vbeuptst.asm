; =============================================================================
; VBEUPTST.COM - VBE.JLM negotiated upload (op 7) test against any backend
; =============================================================================
; Usage:
;   VBEUPTST   Discover VBE.JLM (DDB 0xFD04), require the upload cap,
;              switch to 800x600x16 LFB, SetLfb, upload a 16x16 rect at
;              (48,48) via op 7, verify readback plus the untouched
;              1-pixel border, verify a malformed upload is rejected
;              without touching VRAM, ReleaseHw, restore text mode.
;
; Why this exists: VBEBENCH /G also exercises op 7 (gpu_check_upload),
; but its bench_preflight is Trident-gated by design - it requires the
; caps PCI dword to be 0x88201023 - so it can never run against the
; software engine under QEMU std VGA. This client accepts any backend
; that advertises VBE_CAP_UPLOAD, which is what the QEMU smoke needs.
;
; Transport: Ping/GetCaps run in real mode via direct far calls to the
; INT 2Fh AX=1684h entry (VBEDIAG pattern). Once DPMI is entered for
; the LFB mapping there is no way back to real mode mid-run, so
; SetLfb/Upload/ReleaseHw go through a DPMI 0301h simulated real-mode
; far call (VBEBENCH bench_provider pattern). All provider buffers
; live in this COM image, i.e. in conventional memory.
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
        ; 3. GetCaps (op 1): require rc=0, ABI 1.0, upload cap advertised
        mov di, caps_buf
        mov ax, 0x0001
        call far [vbejlm_off]
        push cs
        pop es
        test ax, ax
        jnz .caps_fail
        cmp dword [caps_buf], 0x00010000
        jne .abi_fail
        test dword [caps_buf + 4], 0x80         ; VBE_CAP_UPLOAD = 1<<7
        jz .not_advertised
        mov al, [caps_buf + 13]
        mov [backend_byte], al
        ; Report the backend byte so the log shows what was exercised.
        mov di, out_buf
        mov si, msg_backend
        call append_str
        movzx ax, byte [backend_byte]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov si, out_buf
        call print_str_rm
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
.not_advertised:
        ; A skip must never look like a pass: fail loudly.
        mov si, msg_not_advertised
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
        jne .no_mode
        cmp dword [vbe_info], 0x41534556        ; 'VESA'
        jne .no_mode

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

        ; Find 800x600x16 with LFB support
        call find_lfb_mode
        cmp word [sel_mode], 0
        jne .have_mode
.no_mode:
        mov si, msg_no_mode
        call print_str_rm
        mov ax, 0x4C03
        int 0x21

.have_mode:
        ; Framebuffer size = pitch * height; validate geometry before
        ; any mapping or write (same checks as VBECTL).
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
        mov eax, [fb_size]
        add eax, 4095
        jc .no_mode
        and eax, 0xFFFFF000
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

        ; 6. Map physical LFB via DPMI INT 31h AX=0800h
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

        ; 8. Build VbeModeDesc and SetLfb (op 2) via the 0301h transport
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
        jnz .setlfb_fail
        mov byte [lfb_active], 1

        ; 9. Build the upload packet: header + 16x16x2 payload pattern
        mov word [upload_packet + 0], 48
        mov word [upload_packet + 2], 48
        mov word [upload_packet + 4], 16
        mov word [upload_packet + 6], 16
        mov dword [upload_packet + 8], 512
        mov dword [upload_packet + 12], 0
        call fill_payload

        ; 10. Seed rect + border with the background pattern via the LFB
        call seed_block

        ; 11. Upload (op 7) the 16x16 rect at (48,48)
        mov ax, 7
        mov di, upload_packet
        call provider_call
        test ax, ax
        jnz .upload_fail
        mov byte [upload_verified], 1
        jmp .verify1
.upload_fail:
        inc word [err_count]
.verify1:
        ; 12. Readback: rect must hold the upload pattern, border the bg
        call verify_block

        ; 13. Rejection case: payload_bytes one short must fail and
        ; leave the first upload's pixels untouched.
        mov dword [upload_packet + 8], 511
        mov ax, 7
        mov di, upload_packet
        call provider_call
        test ax, ax
        jnz .reject_ok
        inc word [err_count]                    ; malformed upload accepted
.reject_ok:
        mov dword [upload_packet + 8], 512
        call verify_block

        ; 14. ReleaseHw (op 6) before the INT 10h text restore
        cmp byte [lfb_active], 0
        je .restore_text
        mov ax, 6
        xor di, di
        call provider_call
        test ax, ax
        jz .restore_text
        inc word [err_count]
        jmp .restore_text

.setlfb_fail:
        inc word [err_count]
        jmp .restore_text

.restore_text:
        ; 15. Restore 80x25 text mode (INT 10h AX=0003h) via DPMI RM int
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

        ; 16. Print exactly one summary line and exit with the verdict
        mov di, out_buf
        mov si, msg_summary
        call append_str
        movzx ax, byte [backend_byte]
        call append_dec16
        mov si, msg_sum_upload
        call append_str
        movzx ax, byte [upload_verified]
        call append_dec16
        mov si, msg_sum_mismatch
        call append_str
        mov eax, [mismatch_count]
        call append_dec32
        mov si, msg_sum_errors
        call append_str
        mov ax, [err_count]
        call append_dec16
        mov si, msg_crlf
        call append_str
        mov byte [di], '$'
        mov dx, out_buf
        call print_str_pm

        mov ax, 0x4C01
        cmp byte [upload_verified], 1
        jne .exit
        cmp dword [mismatch_count], 0
        jne .exit
        cmp word [err_count], 0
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

; --- Real-mode helper: find the 800x600x16 LFB mode (VBECTL pattern) ---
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

; --- Background pattern, coordinate-derived (gpu_pattern 16bpp form) ---
; Input EAX=x, EDX=y; output EAX. Never derived from VRAM contents.
bg_pattern:
        imul edx, edx, 257
        xor eax, edx
        xor eax, 0x1234
        ret

; --- Upload pattern: distinct from bg_pattern at every coordinate ---
; (bg high byte is y^0x12, this one is y^0xA5, so they can never agree.)
up_pattern:
        shl edx, 8
        or eax, edx
        xor eax, 0xA5A5
        ret

; --- Fill the packet payload with up_pattern over (48..63, 48..63) ---
fill_payload:
        push es
        push ds
        pop es
        xor edi, edi
        mov di, upload_packet + 16
        mov esi, 48
.row:
        mov ebx, 48
.pixel:
        mov eax, ebx
        mov edx, esi
        call up_pattern
        a32 stosw
        inc ebx
        cmp ebx, 64
        jb .pixel
        inc esi
        cmp esi, 64
        jb .row
        pop es
        ret

; --- Seed the 18x18 block (47..64) with bg_pattern through the LFB ---
seed_block:
        push es
        mov es, [lfb_sel]
        mov esi, 47
.row:
        mov eax, esi
        movzx edx, word [sel_pitch]
        mul edx
        mov edi, eax
        add edi, 94                             ; x=47 at 2 bytes/pixel
        mov ebx, 47
.pixel:
        mov eax, ebx
        mov edx, esi
        call bg_pattern
        a32 stosw
        inc ebx
        cmp ebx, 65
        jb .pixel
        inc esi
        cmp esi, 65
        jb .row
        pop es
        ret

; --- Verify the 18x18 block: upload pattern inside the 16x16 rect, ---
; --- background pattern on the border. Counts into mismatch_count.  ---
verify_block:
        push es
        mov es, [lfb_sel]
        mov esi, 47
.row:
        mov eax, esi
        movzx edx, word [sel_pitch]
        mul edx
        mov edi, eax
        add edi, 94
        mov ebx, 47
.pixel:
        cmp ebx, 48
        jb .bg
        cmp ebx, 64
        jae .bg
        cmp esi, 48
        jb .bg
        cmp esi, 64
        jae .bg
        mov eax, ebx
        mov edx, esi
        call up_pattern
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
        cmp ebx, 65
        jb .pixel
        inc esi
        cmp esi, 65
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

; --- Data ---
vbejlm_off:     dw 0
vbejlm_seg:     dw 0
backend_byte:   db 0
upload_verified: db 0
lfb_active:     db 0
err_count:      dw 0
mismatch_count: dd 0
prov_op:        dw 0
prov_arg:       dw 0
prov_rc:        dw 0
caps_buf:       times 40 db 0
mode_desc:      times 24 db 0

mode_count:     dw 0
sel_mode:       dw 0
sel_w:          dw 0
sel_h:          dw 0
sel_bpp:        db 0
sel_pitch:      dw 0
sel_phys:       dd 0
fb_size:        dd 0
lfb_lin:        dd 0
lfb_sel:        dw 0

dpmi_off:       dw 0
dpmi_seg:       dw 0
rm_cs:          dw 0

msg_no_provider: db 'VBEUPTST: no provider', 13, 10, '$'
msg_ping_fail:  db 'VBEUPTST: ping failed', 13, 10, '$'
msg_caps_fail:  db 'VBEUPTST: GetCaps failed', 13, 10, '$'
msg_abi_fail:   db 'VBEUPTST: unsupported ABI version (expected 00010000)', 13, 10, '$'
msg_not_advertised: db 'VBEUPTST: upload not advertised', 13, 10, '$'
msg_backend:    db 'VBEUPTST: backend=$'
msg_no_mode:    db 'VBEUPTST: no 800x600x16 LFB mode', 13, 10, '$'
msg_no_dpmi:    db 'VBEUPTST: no 32-bit DPMI host', 13, 10, '$'
msg_map_fail:   db 'VBEUPTST: DPMI LFB mapping failed', 13, 10, '$'
msg_sel_fail:   db 'VBEUPTST: DPMI selector setup failed', 13, 10, '$'
msg_mode_fail:  db 'VBEUPTST: VBE mode switch failed', 13, 10, '$'
msg_summary:    db 'VBEUPTST mode=800x600x16 backend=$'
msg_sum_upload: db ' upload_verified=$'
msg_sum_mismatch: db ' mismatches=$'
msg_sum_errors: db ' errors=$'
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
upload_packet:  times 528 db 0                  ; 16-byte header + 512 payload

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
