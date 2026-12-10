; SPDX-License-Identifier: GPL-2.0-only
; Disposable FreeDOS fixture: check denial at the redirector, not the backing disk.
cpu 386
bits 16
org 0x100
%ifndef DRIVE_LETTER
%define DRIVE_LETTER 67
%endif
 push cs
 pop ds
 mov dx, existing
 mov ax, 0x3d01       ; attempt write-mode open, no data transfer
 int 0x21
 jnc bad
 cmp ax, 5
 jne bad
 mov dx, absent
 xor cx,cx
 mov ah,0x3c         ; attempt create on explicitly disposable emulator media
 int 0x21
 jnc bad
 cmp ax,5
 jne bad
%ifndef EXFAT_FIXTURE
 mov dx, reserved
 mov ax,0x3d00       ; reserved NTFS metadata is not a DOS file
 int 0x21
 jnc bad
 cmp ax,2
 jne bad
%endif
 mov dx, ok
 mov ah,9
 int 0x21
 mov ax,0x4c00
 int 0x21
bad:
 mov ax,0x4c01
 int 0x21
existing: db DRIVE_LETTER, ':\PROBE.TXT',0
absent:   db DRIVE_LETTER, ':\NEWTST.TXT',0
reserved: db DRIVE_LETTER, ':\$MFT',0
%ifdef EXFAT_FIXTURE
ok:       db 'EXFAT-REDIRECTOR-ACCESS-DENIED',13,10,'$'
%else
ok:       db 'NTFS-REDIRECTOR-ACCESS-DENIED',13,10,'$'
%endif
