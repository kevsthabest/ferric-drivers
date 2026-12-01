# Initial evidence

## Input inventory

VERIFIED: SOURCE-MANIFEST.json records source paths, SHA-256 hashes, deduplicated local copies and missing requested names. It is excluded from Git because paths and captures may contain sensitive identifiers. Several requested stage-one files and the firmware-gate archive were not found by exact name in the workspace or Downloads. Existing package contents are preserved in place.

VERIFIED: `32000V15/chgbiosa.exe` and `32000V16/chgbiosa.exe` have identical SHA-256 (see manifest); v17 differs. The v15 image is 30,644 bytes, SHA-256 `eeb478673cb30aa6b2c3d5308cf78e2257776f5805b999b34b923b71e930ead2`, and v17 is 32,057 bytes, SHA-256 `cd5d1b5867c29c1eb9dfa5421449ebffd4e96888041301358569db2e8604fda0`. Both declare a 512-byte MZ header and two relocations. Their initial CS:IP values are 0000:007f and 0000:007d relative to the DOS load module, corresponding to file offsets 0x27f and 0x27d. Reproduce with `python tools/firmware-analyzer/facts.py firmware/updaters/32000V15/chgbiosa.exe firmware/updaters/32000V17/chgbiosa.exe`. Version labels and unpacking claims remain unverified.

VERIFIED: HIGHROM.BIN is 524,288 bytes; v15, v16 and v17 decoded files are each 368,640 bytes. This does not establish how the latter were decoded or mapped. Comparison JSON is locally generated in exports/comparisons and excluded from Git. Region displacement and padding remain unverified.

VERIFIED: the supplied BIOSPROBE source uses INT 15h AH=87h to read physical address 0xfff80000 in 16 KiB blocks. This is a BIOS-mediated memory read, not proof of direct flash access; ROM decoding, shadowing and physical identity remain unresolved. HIGH.TXT reports HIGHROM and ACPIHI closed but reports other files skipped because they existed or creation failed. Thus the logs do not prove those other files were collected in that run. The source also accesses PCI configuration ports and optionally CMOS, so it is not a purely passive memory reader.

Ghidra 12.2 and Temurin Java 25.0.5.1 launched successfully; the first executable imported using the Old-style DOS Executable (MZ) loader and x86:LE:16:Real Mode. Automatic analysis of packed data does not establish functional routines. No updater has been executed.
