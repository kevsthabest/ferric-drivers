; EEDUMP.COM - read-only 82550 EEPROM dump and checksum verdict.
;
; Mirrors gate1-svc's ee_read_mac selection logic exactly: for each
; candidate address width (6, 8, 7) read the first 64 EEPROM words by
; bit-banged Microwire through the NIC's SCB EEPROM control register
; and sum them; a width is trusted only when the sum is 0xBABA.
; Prints every word read plus a final verdict line:
;   EEDUMP: cksum=OK width=N mac=XX-XX-XX-XX-XX-XX
;   EEDUMP: cksum=FAIL all widths
; Exit code 0 when a width validated, 1 otherwise (or no NIC found).
; Read-only: issues only the Microwire READ opcode; writes nothing to
; the EEPROM and nothing to PCI config space.

bits 16
org 0x100

%define EECTRL_OFF 0x0E
%define EE_CS 0x02
%define EE_SK 0x01
%define EE_DI 0x04
%define EE_DO 0x08

start:
    ; ---- find the 82550 (8086:1229 hardware, 8086:1209 in QEMU)
    xor bx, bx                  ; BX = device number
.scan:
    xor cl, cl                  ; reg 0 (ID)
    call pci_read32
    mov eax, [pci_val]
    mov dx, ax                  ; vendor
    shr eax, 16
    cmp dx, 0x8086
    jne .next
    cmp ax, 0x1229
    je .found
    cmp ax, 0x1209
    je .found
.next:
    inc bx
    cmp bx, 32
    jb .scan
    mov si, msg_nonic
    call puts
    mov ax, 0x4C01
    int 0x21
.found:
    mov [dev], bx
    mov cl, 0x14                ; BAR1 (I/O)
    call pci_read32
    mov eax, [pci_val]
    and ax, 0xFFFC
    mov [io_base], ax
    mov cl, 0x04                ; command/status
    call pci_read32
    mov eax, [pci_val]
    mov [pci_cmd], ax
    mov si, msg_dev
    call puts
    mov ax, [dev]
    call print_hex8
    mov si, msg_io
    call puts
    mov ax, [io_base]
    call print_hex16
    mov si, msg_cmd
    call puts
    mov ax, [pci_cmd]
    call print_hex16
    call print_crlf

    ; ---- try widths 6, 8, 7 in the driver's order
    xor bp, bp                  ; BP = width index
.width_loop:
    mov al, [widths + bp]
    mov [cur_width], al
    mov si, msg_width
    call puts
    mov al, [cur_width]
    call print_dec8
    call print_crlf
    mov word [ee_sum], 0
    xor di, di                  ; DI = word address
.addr_loop:
    mov ax, di
    mov [cur_addr], al
    call ee_read_word           ; AX = word
    mov bx, di
    shl bx, 1
    mov [ee_words + bx], ax
    add [ee_sum], ax
    inc di
    cmp di, 64
    jb .addr_loop
    call dump_words
    mov si, msg_sum
    call puts
    mov ax, [ee_sum]
    call print_hex16
    call print_crlf
    cmp word [ee_sum], 0xBABA
    je .validated
    inc bp
    cmp bp, 3
    jb .width_loop
    mov si, msg_fail
    call puts
    mov ax, 0x4C01
    int 0x21
.validated:
    mov si, msg_ok
    call puts
    mov al, [cur_width]
    call print_dec8
    mov si, msg_mac
    call puts
    xor di, di
.mac_loop:
    mov bx, di
    shl bx, 1
    mov ax, [ee_words + bx]
    call print_hex8             ; low byte first, as on the wire
    mov al, '-'
    call putc
    mov ax, [ee_words + bx]
    shr ax, 8
    call print_hex8
    inc di
    cmp di, 3
    jae .mac_done
    mov al, '-'
    call putc
    jmp .mac_loop
.mac_done:
    call print_crlf
    mov ax, 0x4C00
    int 0x21

; ---- dump the 64 words in ee_words, 8 per line
dump_words:
    xor di, di
.line:
    mov ax, di
    call print_hex8
    mov si, msg_colon
    call puts
    mov cx, 8
.word:
    mov al, ' '
    call putc
    mov bx, di
    shl bx, 1
    mov ax, [ee_words + bx]
    call print_hex16
    inc di
    loop .word
    call print_crlf
    cmp di, 64
    jb .line
    ret

; ---- EEPROM word read: [cur_addr], [cur_width] -> AX
; Mirrors ee_read_word in gate1-svc (src/lib.rs).
ee_read_word:
    push bx
    push cx
    push dx
    mov dx, [io_base]
    add dx, EECTRL_OFF
    xor al, al
    out dx, al                  ; EECTRL = 0
    mov al, EE_CS
    out dx, al                  ; CS up
    ; start bit + read opcode (1,1,0), MSB first
    mov bl, EE_CS | EE_DI
    call ee_clock               ; 1
    mov bl, EE_CS | EE_DI
    call ee_clock               ; 1
    mov bl, EE_CS
    call ee_clock               ; 0
    ; address bits, MSB first
    mov cl, [cur_width]
    dec cl                      ; i = len-1 .. 0
.addrbit:
    mov bl, EE_CS
    mov al, [cur_addr]
    mov ch, cl
    shr al, cl
    and al, 1
    jz .zero
    or bl, EE_DI
.zero:
    push cx
    call ee_clock
    pop cx
    dec cl
    jns .addrbit
    ; 16 data bits
    mov cx, 16
    xor bx, bx                  ; BX = data
.dbit:
    mov al, EE_CS | EE_SK
    out dx, al
    push cx
    mov cx, 16
.delay1:
    in al, dx
    loop .delay1
    pop cx
    in al, dx
    and al, EE_DO
    push ax
    mov al, EE_CS
    out dx, al
    pop ax
    shl bx, 1
    cmp al, 0
    je .no_bit
    or bx, 1
.no_bit:
    loop .dbit
    xor al, al
    out dx, al                  ; EECTRL = 0
    mov cx, 16
.delay2:
    in al, dx
    loop .delay2
    mov ax, bx
    pop dx
    pop cx
    pop bx
    ret

; ---- one Microwire clock: BL = base (CS | maybe DI), DX = EECTRL port
ee_clock:
    push ax
    push cx
    mov al, bl
    or al, EE_SK
    out dx, al
    mov cx, 16
.delay:
    in al, dx
    loop .delay
    mov al, bl
    out dx, al
    pop cx
    pop ax
    ret

; ---- PCI config read32: BX = dev, CL = reg -> [pci_val]
pci_read32:
    push eax
    push ecx
    push edx
    movzx eax, bx
    shl eax, 11
    or eax, 0x80000000
    movzx ecx, cl
    and ecx, 0xFC
    or eax, ecx
    mov dx, 0xCF8
    out dx, eax
    mov dx, 0xCFC
    in eax, dx
    mov [pci_val], eax
    pop edx
    pop ecx
    pop eax
    ret

; ---- output helpers
puts:                           ; DS:SI $-terminated
    push ax
    push dx
    mov dx, si
    mov ah, 0x09
    int 0x21
    pop dx
    pop ax
    ret

putc:                           ; AL = char
    push ax
    push dx
    mov dl, al
    mov ah, 0x02
    int 0x21
    pop dx
    pop ax
    ret

print_crlf:
    push ax
    mov al, 13
    call putc
    mov al, 10
    call putc
    pop ax
    ret

print_hex16:                    ; AX
    push ax
    shr ax, 8
    call print_hex8
    pop ax
    call print_hex8
    ret

print_hex8:                     ; AL
    push ax
    shr al, 4
    call print_nib
    pop ax
    call print_nib
    ret

print_nib:                      ; low nibble of AL
    push ax
    push dx
    and al, 0x0F
    cmp al, 9
    jbe .digit
    add al, 'A' - 10
    jmp .out
.digit:
    add al, '0'
.out:
    mov dl, al
    mov ah, 0x02
    int 0x21
    pop dx
    pop ax
    ret

print_dec8:                     ; AL decimal (widths are 6/7/8)
    push ax
    add al, '0'
    call putc
    pop ax
    ret

widths: db 6, 8, 7
dev: dw 0
dev_tmp: dw 0
io_base: dw 0
pci_cmd: dw 0
pci_val: dd 0
cur_width: db 0
cur_addr: db 0
ee_sum: dw 0
ee_words: times 64 dw 0

msg_nonic: db 'EEDUMP: no 82550 found', 13, 10, '$'
msg_dev: db 'EEDUMP: dev=$'
msg_io: db ' io=$'
msg_cmd: db ' cmd=$'
msg_width: db 'EEDUMP: width=$'
msg_colon: db ':$'
msg_sum: db 'EEDUMP: sum=$'
msg_ok: db 'EEDUMP: cksum=OK width=$'
msg_mac: db ' mac=$'
msg_fail: db 'EEDUMP: cksum=FAIL all widths', 13, 10, '$'
