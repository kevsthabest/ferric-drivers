; SPDX-License-Identifier: GPL-2.0-only
bits 16
org 0
mov dx,343h
mov al,4ch
out dx,al
inc dx
mov ax,0700h
out dx,ax
in ax,dx
cmp ax,0100h
jne fail
mov ax,0700h
out dx,ax
in ax,dx
cmp ax,0700h
jne fail
mov ax,4755h
retf
fail:
xor ax,ax
retf
