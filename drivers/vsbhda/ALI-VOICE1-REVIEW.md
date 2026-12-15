# Experimental ALi voice-1 note

This draft adds a native-only startup diagnostic, not the General MIDI backend.
The default loader, legacy audio and production profiles do not run it.

Use matching ALIASET.JLM and VSBHDA.EXE from the same verified review package
in a separate, attended DOS boot. Use the existing native startup sequence,
48 kHz and normal volume, adding /FALINOTE to /FALINATIVE. Do not stage until
the draft's audio workflow passes and the matched archive is verified.

During startup, the matched user-level loader locks a second XMS block with a
small generated triangle sample. The provider explicitly grants voice 1 using
the existing same-boot token and pinned route, with voice 0 running and voice
1 quiet. The probe samples both playback cursors before ordinary IRQ delivery,
then stops only voice 1. A local stop does not prove PCI drain: the second
sample block is retained for the entire boot even on success.

- ALINOTE: both cursors advanced; voice 1 stopped: hardware progress and local
  stop witnessed; listen for the short tone. If normal startup subsequently
  completes, verify ordinary Sound Blaster effects in the same boot.
- ALINOTE: refused or movement not proven: not a pass. Record the complete
  startup log. No retry in that boot.
- ALINOTE: retained; cold power-off required: stop here and cold power off.

This does not demonstrate simultaneous gameplay and wavetable synthesis:
the voice-0 DMA engine advances during the test but its startup ring is quiet.
A live-note backend with in-game overlap, MIDI mapping, and polyphony comes later.
