; Ferric DOS Gate 4a — Visual Audio Mixer TUI (MIXER.COM)
;
; Pure 16-bit NASM DOS .COM utility with two backends chosen at startup:
;   Ferric backend     — resident FERRIC.JLM via V86 API AX=0x002A
;                        (gate1_sb_mixer_ctl), as before.
;   Standalone backend — no Ferric core resident (the standalone boot
;                        profile): the SB channels live in VSBHDA's
;                        trapped SB Pro mixer ports and the AC'97 level
;                        lives in the ALi M5451 codec itself, so the
;                        tool drives that hardware directly, using the
;                        same register maps and the same AC'97
;                        attenuation table the Ferric core uses.
; Controls:
;   Up / Down         Select channel (AC'97 Speaker, SB Master, Voice/SFX, FM/Music)
;   Left / Right (-/+) Adjust selected channel live
;   M                 Mute / unmute selected channel
;   R                 Reset all channels to defaults (7 / 12 / 12 / 12)
;   Q / ESC           Exit cleanly

org 0x0100
bits 16
cpu 386

GATE1_DEVICE_ID equ 0xFD01

start:
        ; Locate FERRIC.JLM V86 entry point (INT 2Fh AX=1684h BX=0xFD01)
        xor di, di
        mov es, di
        mov ax, 0x1684
        mov bx, GATE1_DEVICE_ID
        int 0x2F
        mov ax, es
        or ax, di
        jnz .have_jlm

        ; No Ferric core resident. Refusing to run would leave the
        ; standalone profile with no mixer at all, and everything the
        ; Ferric verb would have set is reachable hardware state there,
        ; so fall back to the standalone backend if its hardware probes
        ; pass.
        call detect_standalone
        jnc .have_sa
        mov dx, msg_no_stack
        mov ah, 0x09
        int 0x21
        mov ax, 0x4C01
        int 0x21

.have_sa:
        mov byte [backend], 1
        jmp .fetch_state

.have_jlm:
        mov [jlm_off], di
        mov [jlm_seg], es

.fetch_state:
        ; Fetch initial mixer state (cmd=0)
        xor bx, bx
        xor cx, cx
        call call_mixer

        ; Hide text cursor (INT 10h AH=01h, CH=0x20)
        mov ah, 0x01
        mov cx, 0x2000
        int 0x10

        ; Clear screen with deep-blue background (attr 0x17)
        call clear_screen

.ui_loop:
        call draw_ui

        ; Wait for keystroke (INT 16h AH=00h -> AH=scan, AL=ascii)
        xor ah, ah
        int 0x16

        cmp al, 27              ; ESC
        je .exit_ok
        cmp al, 'q'
        je .exit_ok
        cmp al, 'Q'
        je .exit_ok

        cmp ah, 0x48            ; Up arrow
        je .key_up
        cmp ah, 0x50            ; Down arrow
        je .key_down
        cmp ah, 0x4B            ; Left arrow
        je .key_dec
        cmp al, '-'
        je .key_dec
        cmp ah, 0x4D            ; Right arrow
        je .key_inc
        cmp al, '+'
        je .key_inc
        cmp al, '='
        je .key_inc
        cmp al, 'm'
        je .key_mute
        cmp al, 'M'
        je .key_mute
        cmp al, 'r'
        je .key_reset
        cmp al, 'R'
        je .key_reset
        jmp .ui_loop

.key_up:
        cmp byte [sel_ch], 0
        je .ui_loop
        dec byte [sel_ch]
        jmp .ui_loop

.key_down:
        cmp byte [sel_ch], 3
        jae .ui_loop
        inc byte [sel_ch]
        jmp .ui_loop

.key_dec:
        movzx si, byte [sel_ch]
        mov al, [ch_vals + si]
        or al, al
        jz .ui_loop
        dec al
        jmp .apply_val

.key_inc:
        movzx si, byte [sel_ch]
        mov al, [ch_vals + si]
        cmp al, [ch_max + si]
        jae .ui_loop
        inc al
        jmp .apply_val

.key_mute:
        movzx si, byte [sel_ch]
        mov al, [ch_vals + si]
        or al, al
        jz .unmute
        mov [ch_saved + si], al
        xor al, al
        jmp .apply_val
.unmute:
        mov al, [ch_saved + si]
        or al, al
        jnz .apply_val
        mov al, [ch_def + si]
        jmp .apply_val

.key_reset:
        mov bx, 5               ; cmd=5: reset defaults
        xor cx, cx
        call call_mixer
        jmp .ui_loop

.apply_val:
        ; si = channel 0..3, al = new value
        mov bx, si
        inc bx                  ; cmd = 1..4
        movzx cx, al
        call call_mixer
        jmp .ui_loop

.exit_ok:
        ; Restore normal DOS screen (white on black) and cursor
        mov ax, 0x0600
        mov bh, 0x07
        xor cx, cx
        mov dx, 0x184F
        int 0x10
        mov ah, 0x02
        xor bh, bh
        xor dx, dx
        int 0x10
        mov ah, 0x01
        mov cx, 0x0607
        int 0x10
        mov ax, 0x4C00
        int 0x21

; Call FERRIC.JLM AX=0x002A (BX=cmd, CX=val) and also sync with the live
; Sound Blaster Pro/16 mixer ports (0x224/0x225) so MIXER works seamlessly
; under both VSBHDA (Menu 1) and FERRIC.JLM's internal SB engine (Menu 9).
SB_MIX_ADDR     equ 0x224
SB_MIX_DATA     equ 0x225

call_mixer:
        cmp byte [backend], 0
        jne sa_mixer
        push bx
        push cx
        mov ax, 0x002A
        call far [jlm_off]
        mov [ch_vals + 0], al
        mov [ch_vals + 1], ah
        shr eax, 16
        mov [ch_vals + 2], al
        mov [ch_vals + 3], ah
        pop cx
        pop bx

        cmp bx, 0
        je .cm_query_sb
        cmp bx, 2
        je .cm_set_master
        cmp bx, 3
        je .cm_set_voice
        cmp bx, 4
        je .cm_set_fm
        cmp bx, 5
        je .cm_reset_sb
        ret

.cm_query_sb:
        ; Probe SB Pro Output/Filter register (0x0E): returns non-0xFF when
        ; VSBHDA or AUDPROBE traps ports 0x224/0x225.
        mov al, 0x0E
        call sb_mix_read
        cmp al, 0xFF
        je .cm_done
        mov al, 0x22            ; SB Master (LLLLRRRR)
        call sb_mix_read
        shr al, 4
        mov [ch_vals + 1], al
        mov al, 0x04            ; SB Voice / SFX
        call sb_mix_read
        shr al, 4
        mov [ch_vals + 2], al
        mov al, 0x26            ; SB FM / Music
        call sb_mix_read
        shr al, 4
        mov [ch_vals + 3], al
        ret

.cm_set_master:
        mov al, 0x22
        mov ah, cl
        call sb_mix_write_nibble
        mov [ch_vals + 1], cl
        ret

.cm_set_voice:
        mov al, 0x04
        mov ah, cl
        call sb_mix_write_nibble
        mov [ch_vals + 2], cl
        ret

.cm_set_fm:
        mov al, 0x26
        mov ah, cl
        call sb_mix_write_nibble
        mov [ch_vals + 3], cl
        ret

.cm_reset_sb:
        mov al, 0x22
        mov ah, 12
        call sb_mix_write_nibble
        mov al, 0x04
        mov ah, 12
        call sb_mix_write_nibble
        mov al, 0x26
        mov ah, 12
        call sb_mix_write_nibble
        mov byte [ch_vals + 1], 12
        mov byte [ch_vals + 2], 12
        mov byte [ch_vals + 3], 12
.cm_done:
        ret

; Read SB mixer register AL from 0x224/0x225 -> AL.
sb_mix_read:
        mov dx, SB_MIX_ADDR
        out dx, al
        mov dx, SB_MIX_DATA
        in al, dx
        ret

; Write 4-bit level AH (0..15) duplicated to both stereo nibbles of SB mixer reg AL.
sb_mix_write_nibble:
        push ax
        mov dx, SB_MIX_ADDR
        out dx, al
        mov al, ah
        and al, 0x0F
        mov ah, al
        shl al, 4
        or al, ah
        mov dx, SB_MIX_DATA
        out dx, al
        pop ax
        ret

; ---------------------------------------------------------------------
; Standalone backend
;
; Used only when no FERRIC.JLM is resident. The SB channels are read
; and written through the SB Pro mixer registers at the BLASTER base
; (the same registers the Ferric path syncs against hardware), and the
; AC'97 channel goes straight to the M5451 codec over its PCI I/O
; space, mirroring gate1_audio_set_vol in the Ferric core: registers
; 0x02 (master), 0x04 (headphone), 0x06 (mono), mute = 0x8000, and
; attenuation = (9 - level) * 3 in 1.5 dB steps. Nothing here touches
; DMA, IRQ or voice state — only mixer registers — so it is safe to
; run while VSBHDA owns playback.
; ---------------------------------------------------------------------

; Probe for the standalone hardware: an SB DSP at the BLASTER base and
; an ALi M5451 with an I/O BAR. Carry set = not available.
detect_standalone:
        call parse_blaster
        call dsp_reset
        jc .ds_fail
        call pci_find_m5451
        jc .ds_fail
        clc
        ret
.ds_fail:
        stc
        ret

; Standalone mixer dispatch. Same contract as the Ferric path:
; BX=cmd (0=fetch, 1..4=set channel with CX=value, 5=reset defaults),
; results land in ch_vals[0..3].
sa_mixer:
        push si
        cmp bx, 0
        je .sa_query
        cmp bx, 1
        je .sa_set_ac97
        cmp bx, 2
        je .sa_set_master
        cmp bx, 3
        je .sa_set_voice
        cmp bx, 4
        je .sa_set_fm
        cmp bx, 5
        je .sa_reset
        pop si
        ret

.sa_set_master:
        mov al, 0x22
        mov ah, cl
        call sa_mix_write_nibble
        mov [ch_vals + 1], cl
        pop si
        ret

.sa_set_voice:
        mov al, 0x04
        mov ah, cl
        call sa_mix_write_nibble
        mov [ch_vals + 2], cl
        pop si
        ret

.sa_set_fm:
        mov al, 0x26
        mov ah, cl
        call sa_mix_write_nibble
        mov [ch_vals + 3], cl
        pop si
        ret

.sa_set_ac97:
        call sa_ac97_set        ; CL = level 0..9
        mov [ch_vals + 0], cl
        pop si
        ret

.sa_reset:
        ; Same defaults the Ferric verb applies: AC'97 7, SB 12/12/12.
        mov cx, 7
        call sa_ac97_set
        mov byte [ch_vals + 0], 7
        mov al, 0x22
        mov ah, 12
        call sa_mix_write_nibble
        mov al, 0x04
        mov ah, 12
        call sa_mix_write_nibble
        mov al, 0x26
        mov ah, 12
        call sa_mix_write_nibble
        mov byte [ch_vals + 1], 12
        mov byte [ch_vals + 2], 12
        mov byte [ch_vals + 3], 12
        pop si
        ret

.sa_query:
        mov al, 0x22            ; SB Master (LLLLRRRR)
        call sa_mix_read
        shr al, 4
        mov [ch_vals + 1], al
        mov al, 0x04            ; SB Voice / SFX
        call sa_mix_read
        shr al, 4
        mov [ch_vals + 2], al
        mov al, 0x26            ; SB FM / Music
        call sa_mix_read
        shr al, 4
        mov [ch_vals + 3], al
        ; AC'97 level: read the codec master register back and invert
        ; the set-path attenuation table. A failed read keeps the last
        ; known value rather than showing garbage.
        mov al, 0x02
        call ac97_read
        cmp ax, 0xFFFF
        je .sa_q_done
        test ax, 0x8000         ; mute bit -> level 0
        jnz .sa_q_mute
        and ax, 0x001F          ; attenuation, 1.5 dB steps
        inc ax                  ; (atten + 1) / 3 rounds to the table
        mov bl, 3
        div bl                  ; AL = steps down from maximum
        cmp al, 9
        ja .sa_q_mute
        mov ah, 9
        sub ah, al
        mov [ch_vals + 0], ah
        pop si
        ret
.sa_q_mute:
        mov byte [ch_vals + 0], 0
.sa_q_done:
        pop si
        ret

; Read SB mixer register AL at the BLASTER base -> AL.
sa_mix_read:
        push dx
        mov dx, [sb_base]
        add dx, 4
        out dx, al
        inc dx
        in al, dx
        pop dx
        ret

; Write 4-bit level AH (0..15) duplicated to both stereo nibbles of
; SB mixer register AL at the BLASTER base.
sa_mix_write_nibble:
        push ax
        push dx
        mov dx, [sb_base]
        add dx, 4
        out dx, al
        mov al, ah
        and al, 0x0F
        mov ah, al
        shl al, 4
        or al, ah
        inc dx
        out dx, al
        pop dx
        pop ax
        ret

; Set the AC'97 output level (CL = 0..9) exactly as the Ferric core's
; gate1_audio_set_vol does: level 0 mutes master/headphone/mono,
; otherwise attenuation (9 - level) * 3 goes to all three registers
; (stereo value duplicated into both channels, mono gets the plain
; attenuation byte).
sa_ac97_set:
        push ax
        push bx
        push cx
        push dx
        push si
        cmp cl, 9
        jbe .ac_lvl_ok
        mov cl, 9
.ac_lvl_ok:
        or cl, cl
        jnz .ac_not_mute
        mov bx, 0x8000
        mov al, 0x02
        call ac97_write
        mov al, 0x04
        call ac97_write
        mov al, 0x06
        call ac97_write
        jmp .ac_done
.ac_not_mute:
        mov al, 9
        sub al, cl
        mov ah, 3
        mul ah                  ; AX = attenuation (0..24)
        mov [codec_atten], al
        mov bl, al
        mov bh, al              ; BX = (atten << 8) | atten
        mov al, 0x02
        call ac97_write
        mov al, 0x04
        call ac97_write
        movzx bx, byte [codec_atten]
        mov al, 0x06
        call ac97_write
.ac_done:
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; --- SB DSP detection -------------------------------------------------

; Find BLASTER= in the environment and take the A value as the SB
; base port; default 0x220 when absent or unparsable, matching the
; base both boot profiles configure.
parse_blaster:
        push es
        push di
        push si
        push bx
        mov es, [0x2C]          ; environment segment from the PSP
        xor di, di
.pb_scan:
        cmp byte [es:di], 0
        je .pb_done             ; empty entry = end of environment
        mov si, str_blaster
        push di
        mov cx, 8
.pb_cmp:
        lodsb
        cmp al, [es:di]
        jne .pb_skip
        inc di
        loop .pb_cmp
        pop ax                  ; matched: discard saved offset
        ; DI is just past "BLASTER="; scan the value for the A field.
.pb_find_a:
        mov al, [es:di]
        or al, al
        jz .pb_done
        cmp al, 'A'
        je .pb_hex
        cmp al, 'a'
        je .pb_hex
        inc di
        jmp .pb_find_a
.pb_hex:
        inc di
        xor bx, bx
        mov cx, 4
.pb_hex_lp:
        mov al, [es:di]
        call hex_val
        jc .pb_set
        shl bx, 4
        or bl, al
        inc di
        loop .pb_hex_lp
.pb_set:
        or bx, bx
        jz .pb_done
        mov [sb_base], bx
        jmp .pb_done
.pb_skip:
        pop di
.pb_next:
        cmp byte [es:di], 0
        je .pb_next_done
        inc di
        jmp .pb_next
.pb_next_done:
        inc di
        jmp .pb_scan
.pb_done:
        pop bx
        pop si
        pop di
        pop es
        ret

; AL = ASCII hex digit -> AL = value, carry set when not hex.
hex_val:
        cmp al, '0'
        jb .hv_bad
        cmp al, '9'
        jbe .hv_digit
        cmp al, 'A'
        jb .hv_bad
        cmp al, 'F'
        jbe .hv_upper
        cmp al, 'a'
        jb .hv_bad
        cmp al, 'f'
        ja .hv_bad
        sub al, 'a' - 10
        clc
        ret
.hv_digit:
        sub al, '0'
        clc
        ret
.hv_upper:
        sub al, 'A' - 10
        clc
        ret
.hv_bad:
        stc
        ret

; Reset the DSP and require the 0xAA ready byte plus DSP version >= 2
; (the SB Pro mixer map this tool drives arrived with the 2.0 DSP).
; Carry set = no usable DSP.
dsp_reset:
        push ax
        push bx
        push cx
        push dx
        mov dx, [sb_base]
        add dx, 0x06
        mov al, 1
        out dx, al
        mov cx, 0x0800          ; ~3 ms of ISA bus delay cycles
.dr_delay1:
        in al, 0x80
        loop .dr_delay1
        xor al, al
        out dx, al
        mov cx, 1000
.dr_poll:
        mov dx, [sb_base]
        add dx, 0x0E
        in al, dx
        test al, 0x80
        jnz .dr_ready
        loop .dr_poll
        jmp .dr_fail
.dr_ready:
        mov dx, [sb_base]
        add dx, 0x0A
        in al, dx
        cmp al, 0xAA
        jne .dr_fail
        mov bl, 0xE1            ; get DSP version
        call dsp_write
        call dsp_read
        mov [sb_ver], al
        call dsp_read           ; minor version, not needed
        cmp byte [sb_ver], 2
        jb .dr_fail
        pop dx
        pop cx
        pop bx
        pop ax
        clc
        ret
.dr_fail:
        pop dx
        pop cx
        pop bx
        pop ax
        stc
        ret

; Write DSP command BL (bounded wait for the write buffer).
dsp_write:
        push ax
        push cx
        push dx
        mov dx, [sb_base]
        add dx, 0x0C
        mov cx, 1000
.dw_poll:
        in al, dx
        test al, 0x80
        jz .dw_go
        loop .dw_poll
        jmp .dw_done
.dw_go:
        mov al, bl
        out dx, al
.dw_done:
        pop dx
        pop cx
        pop ax
        ret

; Read one DSP byte -> AL (bounded wait; 0xFF on timeout).
dsp_read:
        push cx
        push dx
        mov dx, [sb_base]
        add dx, 0x0E
        mov cx, 1000
.drd_poll:
        in al, dx
        test al, 0x80
        jnz .drd_go
        loop .drd_poll
        mov al, 0xFF
        jmp .drd_done
.drd_go:
        mov dx, [sb_base]
        add dx, 0x0A
        in al, dx
.drd_done:
        pop dx
        pop cx
        ret

; --- M5451 PCI + AC'97 codec access -----------------------------------
; The command protocol below mirrors the Ferric core's ali5451
; implementation (itself from the ALSA 5451 driver): a codec access is
; a 32-bit command dword written to I/O +0x40 (write) or +0x44 (read,
; +0x40 on revision 0x02 silicon), gated on the port's busy bit
; clearing and on the chip's sample timer running.

; Find the M5451 (10B9:5451) via PCI BIOS and record its I/O base and
; revision. Carry set = not found or no usable I/O BAR.
pci_find_m5451:
        push ax
        push bx
        push cx
        push dx
        push di
        mov ax, 0xB101          ; PCI BIOS present?
        int 0x1A
        jc .pf_fail
        or ah, ah
        jnz .pf_fail
        mov ax, 0xB102          ; find device
        mov cx, 0x5451
        mov dx, 0x10B9
        xor si, si
        int 0x1A
        jc .pf_fail
        mov [pci_bdf], bx
        mov ax, 0xB10A          ; read BAR0 (dword)
        mov di, 0x10
        int 0x1A
        jc .pf_fail
        test cl, 1              ; must be an I/O BAR
        jz .pf_fail
        and cx, 0xFFFC
        jcxz .pf_fail
        mov [io_base], cx
        mov ax, 0xB108          ; read revision (byte)
        mov di, 0x08
        int 0x1A
        jc .pf_fail
        mov [pci_rev], cl
        pop di
        pop dx
        pop cx
        pop bx
        pop ax
        clc
        ret
.pf_fail:
        pop di
        pop dx
        pop cx
        pop bx
        pop ax
        stc
        ret

; Wait (DX = microseconds, CX must be 0) via the BIOS wait service.
; The codec polls below are all bounded, so a BIOS that shortens the
; wait only costs extra poll iterations, never a hang.
delay_us:
        push ax
        push cx
        mov ax, 0x8600
        xor cx, cx
        int 0x15
        pop cx
        pop ax
        ret

; Wait for the codec command port at [io_base]+SI to go idle (busy
; bit 0x8000 clear). Mirrors the reference: 250 polls, then force the
; bit clear and report failure with carry set.
codec_ready:
        push bx
        push cx
        push dx
        mov bx, 250
.cr_lp:
        mov dx, [io_base]
        add dx, si
        in eax, dx
        test eax, 0x8000
        jz .cr_ok
        push dx
        mov dx, 200
        call delay_us
        pop dx
        dec bx
        jnz .cr_lp
        mov dx, [io_base]
        add dx, si
        in eax, dx
        and eax, 0xFFFF7FFF
        out dx, eax
        stc
        jmp .cr_out
.cr_ok:
        clc
.cr_out:
        pop dx
        pop cx
        pop bx
        ret

; The codec only answers while the chip's sample timer runs; if it
; never ticks, codec commands would be accepted into a void, so the
; reference gates every access on seeing the timer move.
stimer_ready:
        push bx
        push cx
        push dx
        mov dx, [io_base]
        add dx, 0xC8
        in eax, dx
        mov ebx, eax
        mov cx, 500
.st_lp:
        push dx
        mov dx, 50
        call delay_us
        pop dx
        mov dx, [io_base]
        add dx, 0xC8
        in eax, dx
        cmp eax, ebx
        jne .st_ok
        loop .st_lp
        stc
        jmp .st_out
.st_ok:
        clc
.st_out:
        pop dx
        pop cx
        pop bx
        ret

; Write codec register AL = value BX, through the +0x40 command
; port. A port that never goes ready skips the write, matching the
; reference implementation's refusal rather than forcing the issue.
ac97_write:
        push ax
        push bx
        push cx
        push dx
        push si
        mov [codec_reg], al
        movzx ecx, bx           ; value, zero-extended for the dword
        mov si, 0x40
        call codec_ready
        jc .aw_done
        call stimer_ready
        jc .aw_done
        movzx eax, byte [codec_reg]
        and eax, 0x7F
        or eax, 0x8000
        cmp byte [pci_rev], 2   ; rev 0x02 silicon needs the extra flag
        jne .aw_pack
        or eax, 0x0100
.aw_pack:
        shl ecx, 16
        or eax, ecx
        mov dx, [io_base]
        add dx, 0x40
        out dx, eax
.aw_done:
        pop si
        pop dx
        pop cx
        pop bx
        pop ax
        ret

; Read codec register AL -> AX (0xFFFF when the codec does not
; answer). Read commands go to +0x44, or +0x40 on rev 0x02 silicon.
ac97_read:
        push bx
        push cx
        push dx
        push si
        mov [codec_reg], al
        mov si, 0x44
        cmp byte [pci_rev], 2
        jne .ar_port
        mov si, 0x40
.ar_port:
        call codec_ready
        jc .ar_fail
        call stimer_ready
        jc .ar_fail
        movzx eax, byte [codec_reg]
        and eax, 0x7F
        or eax, 0x8000
        mov dx, [io_base]
        add dx, si
        out dx, eax
        call stimer_ready
        jc .ar_fail
        call codec_ready
        jc .ar_fail
        mov dx, [io_base]
        add dx, si
        in eax, dx
        shr eax, 16
        pop si
        pop dx
        pop cx
        pop bx
        ret
.ar_fail:
        mov ax, 0xFFFF
        pop si
        pop dx
        pop cx
        pop bx
        ret

clear_screen:
        mov ax, 0x0600
        mov bh, 0x17
        xor cx, cx
        mov dx, 0x184F
        int 0x10
        ret

; Draw the full TUI frame + 4 channel sliders directly to text video RAM (0xB800).
draw_ui:
        push es
        mov ax, 0xB800
        mov es, ax

        ; Top border (row 3, col 10..69)
        mov dh, 3
        mov dl, 10
        mov bh, 0x1F
        mov si, str_top
        call put_str_xy

        ; Title row (row 4)
        mov dh, 4
        mov dl, 10
        mov bh, 0x30            ; black on cyan title bar
        mov si, str_title
        call put_str_xy

        ; Separator (row 5)
        mov dh, 5
        mov dl, 10
        mov bh, 0x1F
        mov si, str_sep
        call put_str_xy

        ; Blank padding rows & 4 channel rows (rows 7, 10, 13, 16)
        mov dh, 6
        call draw_empty_row
        mov dh, 8
        call draw_empty_row
        mov dh, 9
        call draw_empty_row
        mov dh, 11
        call draw_empty_row
        mov dh, 12
        call draw_empty_row
        mov dh, 14
        call draw_empty_row
        mov dh, 15
        call draw_empty_row
        mov dh, 17
        call draw_empty_row

        xor cl, cl              ; channel index 0..3
.ch_loop:
        push cx
        call draw_channel_row
        pop cx
        inc cl
        cmp cl, 4
        jb .ch_loop

        ; Footer separator (row 18) & help bar (row 19) & bottom border (row 20)
        mov dh, 18
        mov dl, 10
        mov bh, 0x1F
        mov si, str_sep
        call put_str_xy

        mov dh, 19
        mov dl, 10
        mov bh, 0x1E            ; yellow on blue help text
        mov si, str_help
        call put_str_xy

        mov dh, 20
        mov dl, 10
        mov bh, 0x1F
        mov si, str_bot
        call put_str_xy

        pop es
        ret

; Draw empty interior box row at DH
draw_empty_row:
        mov dl, 10
        mov bh, 0x17
        mov si, str_empty
        call put_str_xy
        ret

; Draw one channel slider row for CL = 0..3.
draw_channel_row:
        movzx si, cl
        mov dh, [ch_rows + si]
        ; Pick highlight attribute if selected
        mov bh, 0x17            ; unselected: light gray on blue
        cmp cl, [sel_ch]
        jne .not_sel
        mov bh, 0x70            ; selected: black on light gray
.not_sel:
        ; Fill interior of row (cols 11..68) with row attribute
        mov dl, 10
        mov al, '|'
        push bx
        mov bh, 0x1F
        call put_char_xy
        pop bx
        mov dl, 69
        mov al, '|'
        push bx
        mov bh, 0x1F
        call put_char_xy
        pop bx

        mov dl, 11
        mov cx, 58
.fill_sp:
        mov al, ' '
        call put_char_xy
        inc dl
        loop .fill_sp

        ; Save channel index in DI (0..3) before using SI for string pointers
        mov di, si

        ; Selection pointer '>' at col 12
        mov dl, 12
        mov ax, di
        cmp al, [sel_ch]
        mov al, ' '
        jne .no_ptr
        mov al, '>'
.no_ptr:
        call put_char_xy

        ; Channel label at col 14 (BH already holds row attribute)
        mov si, di
        shl si, 1
        mov si, [ch_names + si]
        mov dl, 14
        call put_str_xy

        ; Draw slider bracket '[' at col 32, 28-cell bar (cols 33..60), ']' at col 61
        mov dl, 32
        mov al, '['
        call put_char_xy

        ; Filled cells = (val * 28) / max (preserve DX: DH=row!)
        push dx
        movzx ax, byte [ch_vals + di]
        mov cx, 28
        mul cx
        movzx cx, byte [ch_max + di]
        div cx                  ; AX = filled count (0..28)
        mov bp, ax              ; BP = filled count
        pop dx

        mov dl, 33
        xor cx, cx              ; cell 0..27
.bar_lp:
        mov al, '#'
        cmp cx, bp
        jb .bar_draw
        mov al, '.'
.bar_draw:
        call put_char_xy
        inc dl
        inc cx
        cmp cx, 28
        jb .bar_lp

        mov dl, 61
        mov al, ']'
        call put_char_xy

        ; Numeric value "NN/MM" at cols 63..67 (or "MUTE" at cols 64..67 when 0)
        mov al, [ch_vals + di]
        or al, al
        jnz .show_num
        mov dl, 64
        mov si, str_mute
        call put_str_xy
        ret

.show_num:
        mov dl, 63
        call put_dec2_xy
        mov al, '/'
        call put_char_xy
        inc dl
        mov al, [ch_max + di]
        cmp al, 10
        jb .one_dig
        call put_dec2_xy
        ret
.one_dig:
        add al, '0'
        call put_char_xy
        ret

; Print 2-digit decimal AL (0..99) at (DH, DL), advancing DL by 2.
put_dec2_xy:
        xor ah, ah
        mov bl, 10
        div bl                  ; AL = tens, AH = ones
        push ax
        or al, al
        jnz .tens_dig
        mov al, ' '
        jmp .tens_out
.tens_dig:
        add al, '0'
.tens_out:
        call put_char_xy
        inc dl
        pop ax
        mov al, ah
        add al, '0'
        call put_char_xy
        inc dl
        ret

; Write NUL-terminated string DS:SI at row DH, col DL with attribute BH.
put_str_xy:
        push ax
        push dx
.ps_lp:
        lodsb
        or al, al
        jz .ps_done
        call put_char_xy
        inc dl
        jmp .ps_lp
.ps_done:
        pop dx
        pop ax
        ret

; Write character AL with attribute BH at row DH, col DL into ES=0xB800.
put_char_xy:
        push ax
        push bx
        push dx
        push di
        push ax
        movzx ax, dh
        imul ax, ax, 80
        movzx di, dl
        add di, ax
        shl di, 1
        pop ax
        mov ah, bh
        stosw
        pop di
        pop dx
        pop bx
        pop ax
        ret

; ---------------------------------------------------------------------
; Data
; ---------------------------------------------------------------------
jlm_off:        dw 0
jlm_seg:        dw 0
backend:        db 0            ; 0 = Ferric verb, 1 = standalone hardware
sb_base:        dw 0x220
sb_ver:         db 0
pci_bdf:        dw 0
io_base:        dw 0
pci_rev:        db 0
codec_reg:      db 0
codec_atten:    db 0
sel_ch:         db 0
ch_vals:        db 7, 12, 12, 12
ch_saved:       db 7, 12, 12, 12
ch_max:         db 9, 15, 15, 15
ch_def:         db 7, 12, 12, 12
ch_rows:        db 7, 10, 13, 16
ch_names:       dw lbl_ac97, lbl_master, lbl_voice, lbl_fm

lbl_ac97:       db "AC'97 Speaker  ", 0
lbl_master:     db "SB Master      ", 0
lbl_voice:      db "SB Voice / SFX ", 0
lbl_fm:         db "SB FM / Music  ", 0
str_mute:       db "MUTE", 0

str_top:        db "+----------------------------------------------------------+", 0
str_title:      db "|          Ferric DOS Audio Mixer (ALi M5451 + SB)         |", 0
str_sep:        db "+----------------------------------------------------------+", 0
str_empty:      db "|                                                          |", 0
str_help:       db "| Up/Dn:Select  Lt/Rt:Vol  M:Mute  R:Reset  Q/ESC:Quit     |", 0
str_bot:        db "+----------------------------------------------------------+", 0

str_blaster:    db "BLASTER=", 0
msg_no_stack:   db "MIXER: no supported audio stack found (FERRIC.JLM, or SB DSP + ALi M5451).", 13, 10, "$"
