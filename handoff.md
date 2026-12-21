# Ferric Drivers — living handoff

## ATHJOIN detail follow-up

PR #77 completed first connect, DHCP and logical park on both reported boots. Both ATHJOIN attempts returned 7; no root cause inferred. This diagnostic candidate leaves the run order and retention intact and tags the existing failure return. No hardware, staging or dispatch in this change.


## Isolated ATH5K rejoin, superseding bench PR #76

The physical #76 record reports seven fresh boots, zero links and two logs truncated after ATHPROBE; the observed reset returned to Toshiba POST. It never reached a rejoin. No further #76 runs. #75 at cb240f8 remains the standalone connect/DHCP/traffic baseline; Option 1 stays untouched.

This candidate forks #75, keeps its initial DOS entry and resident state layouts, and adds a separate manual ATHJOIN command for the same parked BSSID/channel after ATHDISC. No boot, controller order, staging or hardware run. Next: source CI and exact package review before even considering another boot. Hardware read of raw encrypted RX after rejoin is still unproven.


## ATH5K auto-beacon with the working packet path

- {completed} [Option 2 RXFILTER result](https://github.com/kevsthabest/ferric-drivers/pull/74#issuecomment-7565113864): first-attempt lease on the reviewed v2 build at `44dd625`, hosted run 48396077491, artifact 16332825426. Owner reports AGENTD running. Reconnect remains untested.
- {review} Bring reviewed #72 discovery (`bff84de`) into the #74 packet bench without changing its manual override, packet hooks, or retained DMA gates. Both paths apply the same post-key verified connected filter. Distinct auto-packet bundle; exact hosted artifact and Luna review before staging. One end-to-end auto-connect, DHCP and gateway ping on Option 2. Option 1 and the current live session are untouched.

## ATH5K standalone connected receive filter

- {completed} [Option 2 telemetry v1](https://github.com/kevsthabest/ferric-drivers/pull/73#issuecomment-7564182372) on `c51152b`, run 48382044715, artifact 16323746890: connected, verified INT 60h, and received a DHCP OFFER but no lease. MAC TX OK and aggregate RX errors do not prove the DHCP server sent an ACK or identify its fate.
- {review} Match the [working integrated receive filter](https://github.com/kevsthabest/ferric-dos/blob/a9b1799bbcaba11872343c7ac194c6d58528849b/crates/gate1-svc/src/ath5k.rs#L2751-L2762) after the first standalone checkpoint-image WPA2 success in the telemetry bench. Only verified filter/multicast register writes: keep unicast and broadcast, drop beacons and multicast. Leave the ring, IRQs, radio settings, keys, DMA ownership, and installed Option 1 unchanged. Retain existing fail-closed cleanup. Use the distinct v2 RXFILTER package, and after exact artifact review run one Option 2 DHCP attempt and gateway ping if leased. No staging or hardware action in this change.

## ATH5K packet telemetry for the missing DHCP lease

- {completed} [Packet/auto logs](https://github.com/kevsthabest/ferric-drivers/pull/71#issuecomment-7562473844): manual channel-1 packet image installed INT 60h; separate auto image plus operator-added ATHINIT delivered an OFFER on attempt 2 but did not finish the lease. The first batch's DHCP OK echo is not evidence. Reconnect remains untested.
- {review} Separate packet telemetry build on #71: ATHNET provides read-only pre/post snapshots of TX outcomes, RX descriptor errors and completed callbacks. Preserve the manual channel-1 baseline and save actual DHCP output. No radio, packet policy, restart, or DMA gates changed. No hardware staging or dispatch.

## Standalone ATH5K packet-driver bench

- {completed} [v7 Option 2 hardware](https://github.com/kevsthabest/ferric-drivers/pull/70#issuecomment-7561415737): exact checkpoint head `40e2764`, CI run 48364543650 and artifact 16314697344. Same AP/location on confirmed channel 1 returned ATHCONN status 0 plus ATHSTATE connected. The missing INT 60h driver prevented mTCP setup; no DHCP/IP/traffic or same-boot reconnect proven.
- {review} Separate packet-bench candidate on that baseline: manual connect unchanged; ATHINIT installs only after connected; ATHPKT checks the resident's live INT 60h ownership and probes the signature, driver_info and MAC via the real-mode stub. Private Rust packet TX and RX polling stacks are separate; Jemm callback reflection uses its original stack. No automatic install, automatic discovery here, change to stock/Option 1, release gate, forced unload or reconnect bypass. Local DOS stub/ABI mocks and build only; hosted no-card QEMU verifies refusal, not callbacks or traffic. Exact artifact pins and independent review pending before any device action.

## ATH5K selected-channel radio initialization

- {completed} [PR #68 v5 hardware](https://github.com/kevsthabest/ferric-drivers/pull/68#issuecomment-7558604181): `4679873`, run 48348528365, artifact 16308586045. Option 2 returned to DOS with `status=7 detail=80211-auth auth-tx=04 auth-rx=00 auth-s0=B84C0A02`. TX status reports retry exhaustion, no filtering or underrun; RX was not polled. RF emission and the cause of the missing TX success are not independently established. No repetition or unload.
- {review} v6 checkpoint image first-connect only: fully initialize the radio on the requested channel before PCI master enable. Recheck master off, mask and stop after reset before ring preparation; do not retune after enable. Keep the same AP, prompts, TX/RX behavior, failure telemetry and retention gates. Neither stock/Option 1, reconnect, standalone scan nor ATHPREP changes. Separate exact review before staging or any live run.

## ATH5K authentication exchange evidence

- {completed} [PR #68 v3 hardware](https://github.com/kevsthabest/ferric-drivers/pull/68#issuecomment-7557037854): RX start returned and open-system 802.11 authentication failed before association/WPA2. DOS returned; [AP success log was Option 1 only](https://github.com/kevsthabest/ferric-drivers/pull/68#issuecomment-7557125561).
- {completed} [PR #68 v4 hardware](https://github.com/kevsthabest/ferric-drivers/pull/68#issuecomment-7557863809): source `5b5fea1`, CI run 48345176720, artifact 16305557776. Operator's Option 2 returned `status=7 stage=session-cleanup-retained detail=80211-auth auth-tx=04 auth-rx=00`. All three auth TX attempts reached DONE with TX_OK clear; RX was not polled. This does not distinguish filtering, underrun or retry exhaustion and does not prove RF emission. No production release.
- {review} Brocolli v5 adds the raw status0 word of the most recent valid failed TX completion; no extra hardware access, retries, scan or changed gates. Keep the test on the same AP/channel. Luna reviews exact hosted bytes; staging and a physical run are separate. SSID-only discovery stays a separate usability change (PR #65 prototype).

## ATH5K session failure detail

- {completed} [PR #68 v2 hardware](https://github.com/kevsthabest/ferric-drivers/pull/68#issuecomment-7556655561): the image DMA start returned success and DOS remained live after `status=7 stage=session-cleanup-retained`. RX programming is part of the later session, so that label does not establish RX start or reception. The retained build deliberately cannot prove drain or release the arena.
- {claimed} Brocolli: attach the failing session step to the existing status line (v3). Keep the reviewed hardware sequence unchanged; report only. No new staging or run.

## ATH5K status-7 reporting

- {completed} [PR #68 on hardware](https://github.com/kevsthabest/ferric-drivers/pull/68#issuecomment-7555570018): the documented Option 2 bench connect returned status 7 and the DOS prompt survived. The VGA checkpoint scrolled off; neither retention cause is proven.
- {claimed} Brocolli: report the failing branch in the same line as status 7. Preserve the DOS exit code, retention behavior, and production gate. Build and review only; no target changes.

## ATH5K connect checkpoints

- {completed} [PR #67 hardware result](https://github.com/kevsthabest/ferric-drivers/pull/67#issuecomment-7554627703): operator-run Option 2 returned ATHPREP status 0 at `8f6e8ef`, artifact `16255984101`. This confirms the tested pre-master preparation, not DMA or the exact fault in ATHCONN. Luna reported that BENCH1 held the diagnostic resident; do not reuse the directory as a connect bundle.
- {claimed} Brocolli: build an isolated, review-only checkpointed connect. Observe master enable, RX start, session return, cleanup and DOS handback without changing the production DMA gate. Hosted QEMU is a no-card refusal test, not a VGA visibility or radio test. No target actions; stage and run remain separate approvals.

## ATH5K prepare-only diagnostic

- {review} Prepare-only ATHPREP: same initial radio and CPU ring preparation, no live RX, association, credentials or enable. Separate hosted artifact, stock CardBus, no physical staging. No-card smoke is not a successful hardware preparation.

## Connect private stack (Luna, at the operator's direction)

- {review} The bench connect hard-restarted the DynaBook on the first fully-valid attempt (both the PR #64 bundle and the PR #65 scan-first build; BENCH.LOG runs truncate after ATHPROBE). Brocolli's offline comparison named the leading suspect: the working FERRIC.JLM switches to a private 8 KiB Ring-0 stack before connecting (ferric-dos d985ce8, added for its own connect path; its HANDOFF records a ~9.4 KiB stack copy triple-faulting through Jemm's small V86 reflection stack, intermittently), while the standalone dispatch ran the WPA2 chain on Jemm's stack. Luna verified both entry points at the cited revisions and mirrored the fix: the connect dispatch in ath_jlm.asm now saves ESP, switches to a dedicated 8 KiB stack in the module's BSS, calls ath_dos_connect, and restores ESP. Connect dispatch only; DMA policy, ring geometry, and IRQ masking unchanged. Local evidence: ATH5K.JLM builds clean, DOS-client suite 13/13. Operator retest on the staged bundle (his direction): **crashed identically** — BENCH.LOG run truncates after ATHPROBE. The private stack is NOT the cure; it stays as hygiene matching the working build, no more. The INT 1Ch timer-hook suspect Luna raised next was **withdrawn on Brocolli's correction, verified firsthand**: the hook is installed by packet_install, reached only through ATHINIT's 0x22 call, and the staged BENCH.BAT contains no ATHINIT — the drain was never armed in any bench run; the working build also drains upcalls from its own timer hook. Cause of the restart is unproven; card-active DMA remains a candidate only. Both connection builds are on hold: no staging, no runs.

## Local bench first-boot probe correction

- {completed} On reviewed PR #64 head 2df6c21 the operator saw ATHCONN refuse before credentials. The reported sequence omitted a persistent ATH5K probe: CBSTART starts CardBus, and ATHDIAG executes its own stop after the stage-4 dump. Added explicit slot-zero ATHPROBE and separate ATHCONN messages before any seed access. No JLM source, DMA policy, boot file or hardware change. Thirteen DOS emulator tests and three archive-tool checks passed.
- {review} CI must rebuild and verify the replacement archive. Review new hashes before any retry; use CBSTART -> ATHPROBE status 0 -> ATHSTATE -> ATHCONN without ATHDIAG in between. Earlier transient callback report, if reproduced on the corrected sequence, remains a separate diagnostic.


## Local FreeDOS ATH5K reconnect bench

- {completed} Prepared a distinct local-menu bench build, not a PXE image. Stock CardBus/ATH5K gates remain closed. The lab build's only active DMA path is the first pinned slot-zero admission with the permanent image owner; normal DOS DMA remains refused. No fresh enable after uncertain state and no release or JLOAD detach after a possible enable. The separate ZIP excludes boot files, private seed and the core.
- {review} Hosted CI must build both module pairs, show the review artifacts differ, and pass no-card QEMU smoke with each. Then review an exact local boot order with console control, no incumbent INT 60h wired driver, known AP/channel, separate non-default menu item, and operator cold power-off. No device contact, menu change or dispatch by this PR.


## ATH5K module-owned reconnect path

- {completed} #62 target build and verified QEMU log (run 48217688039, artifact 16243093706) returned ATHMEM arena check 0. Added the gated initial-connect path using that fixed arena; no DOS DMA lock/unlock and no freeing after clean or uncertain exit. Reconnect and disconnect re-check the mapping. Full stop/detach refuse early once claimed. 333 Rust, 19 Python and 11 DOS emulator tests passed locally. No physical contact, boot change or lifted gate.
- {open} Prepare an exact separate live candidate/order with raw RX verification and a retained owner, then ask Kevin for the dispatch. Leave normal boot and PXE settings unchanged. The menu item can be handed to Luna once there is a pinned hardware-test build, not the offline review ZIP.


## ATH5K image-owned arena check

- {completed} #61 target and DOS/QEMU smoke passed in 48216962356. This branch adds a fixed BSS arena and ATHMEM.COM, a no-device-I/O query that refuses out-of-bounds, user/unmapped, fragmented, or unstable translations. Tests are host/emulator only; no physical addresses returned to DOS.
- {open} Verify the emitted image on the pinned loader, then wire a genuine retained owner into a separately reviewed test driver. This is not a DMA activation build, retention proof or approval to run on the DynaBook.


## Standalone Wi-Fi review bundle and status tools

- {completed} #60’s driver build and DOS/QEMU smoke passed in 48215708003. This branch adds read-only ATHSTATE (no card I/O), per-attempt nonce derivation from a private load seed, and a hash-manifested review ZIP for the CardBus/ATH5K binaries. Excludes FERRIC.JLM, seeds and boot/autorun files. Local suites: 326 Rust tests, 19 Python host checks and nine DOS-client emulator tests.
- {blocked} No hardware dispatch. Qualification still needs the fixed coordinator order, exact hashes, retained allocation and original encrypted RX layout, then real traffic on the same boot across ATHDISC/reconnect. Both DMA gates and raw reconnect guard remain off.


## ATHCONN rejoin on a parked lease

- {completed} #59 target build and QEMU passed in run 48215296951. This branch wires a reconnect request with no DOS allocation, free, or TSR action. The resident checks the same AP, channel, and arena, carries the RX cursor and unchanged GTK's higher replay floor, and installs fresh software RX keys. 325 Rust, 17 Python and seven DOS-client emulator tests passed locally.
- {blocked} The candidate raw reconnect path and both existing DMA guards remain closed. Verify the original encrypted RX layout on the AR2413, the retained allocation and nonce source, then prove packet/ATHDISC/reconnect/packet in one boot. No hardware run or boot change here. A failed attempt after touching the adapter keeps the buffers and packet service offline.


## ATH5K receive boundary after reconnect

- {completed} #58's target and FreeDOS/QEMU checks passed in 48214010861. Added offline software CCMP receive with separate pairwise and group replay floors, recording the group RSC only from authenticated EAPOL. 322 Rust and 17 Python checks passed, including stale traffic from the same AP, retained GTK, and corrupted RSC. No production RX path, hardware access or DMA gate change.
- {open} Wire the resident reassociation and original encrypted MPDU path. Before use, verify the AR2413 delivers ciphertext and MIC, preserve the higher floor when a GTK is reused, and bind the saved sequence floor to the installed key. Then run same-boot connection, traffic, disconnect, reconnect and traffic.


## ATHDISC logical disconnect

- {completed} #57 target build and QEMU smoke passed in run 48212017823. This branch adds ATHDISC (FD0A 0x27), which makes the link unavailable before checking completion and clearing association key controls. It does not call ATHSTOP, remove packet registrations, touch the RX ring or release the DMA arena.
- {completed} Local verification: 319 Rust tests, 17 Python checks, 6 DOS-client emulator tests, both x86 assembly targets built. The QEMU smoke now checks ATHDISC is a no-op with no active Wi-Fi link. No hardware run, DMA policy change, or boot change.
- {open} Reattach with fresh WPA2 keys on the same resident/arena and exclude any stale receive packets before enabling delivery. The pinned allocation and both DMA gates remain unchanged.


## Standalone ATH5K reconnect

- {completed} Brocolli traced the integrated teardown and fixed standalone polled TX so idle QCU alone cannot recycle a timed-out descriptor. Local host suite: 315 Rust and 17 Python tests passed, including timeout across association objects, absent DONE and a foreign-pointer control. No hardware/runner invocation, no DMA or interlock change.
- {open} Keep the same arena across disconnect/reconnect. Implement resident association transition, fresh authentication and the RX boundary that rejects stale packets even on the same AP. Test connect, packet, disconnect, reconnect, packet on one boot. [Design](docs/ath5k-reconnect.md).
- {released} Draft #56's one-connection-per-boot model is superseded and is not a merge or hardware candidate.


## Gate D: saved BAR cache evidence

- {completed} Added a [host-only cache-evidence decoder](docs/gate-d-mmio-evidence.md) for the pin's SREV page, with tests that reject PTE-only history, write-combining overrides, invalid ranges and unsafe or unsupported mappings.
- {open} A separately reviewed read-only capture design or sufficiently complete existing capture must provide the CPU register inputs. Effective UC is not proof of bridge ordering. No physical run, profile change or DMA enable.

## Gate D: read-completion candidate

- {completed} Researched conventional PCI ordering and the M1644 product brief. A fresh endpoint BAR read after verified isolation is a candidate for ordering earlier upstream writes, not a qualified drain. See the [evidence and review plan](docs/cardbus-dma-read-witness.md).
- {completed} Source audit traced Jemm physical commit and verified historical SREV frame/PTE flags. Effective PAT/MTRR type, active host ordering policy and host-visible completion are not established by those samples.
- {open} Check the DOS mapping's effective memory type, exact ToPIC100 forwarding and M1644 coherency, or establish an independent observation of both boundaries. No hardware, DMA gate, coordinator, or boot-profile change.

## Gate B follow-up: partial broker ownership

- {completed} Fixed slot-zero authorization and the C4.12 memory-only child path are documented separately from DMA, based on the formal profile 8 result in issue #13.
- {completed} Added host coverage of every bridge, bus, socket and window claim refusal, including each partial rollback failure. All resource claims must succeed before any PCI or socket access. If a claim fails, startup stops before touching hardware. Failed rollback reports cleanup, retains unreleased claims and blocks restart until cleanup.
- {open} Establish a reviewable engine-idle, isolation and outstanding-write drain contract before designing a separate DMA qualification. No DMA authorization, boot-profile change, device action or coordinator mutation in this slice.

## Profile 8 coordinator bundle (issue #13)

- {completed} Source delta from `bb6aab5`: add `FD01CHK.COM` and its build/runtime checks. No driver implementation changes.
- FD01CHK uses the DOS-visible Jemm lookup for `FD01`, which FERRIC registers as its V86 API. It never calls that API. Expect exactly `FD01CHK: resident=0` and exit 0 when absent, or `FD01CHK: resident=1` and exit 1 when present. No module load, I/O port access, or configuration writes.
- {open} Source CI and artifact verification precede the separately reviewed coordinator repin. Profile 8 has a separate wired control path. No hardware or coordinator changes in this source commit.

## C4.11 hardware preflight stopped

AgentD run 46447590154 stopped at PCIPRE before resident loads or CardBus activation. Eight staged binary hashes and the boot profile passed. Host bridge 00:00.00 offset 58 was 00003000 against qualified reference 00001000, an unapproved XOR 00002000. Evidence artifact 15393275319 has SHA-256 b4b21c6227e4c1eb362d4072e2394f49fa40d72d3161f034d05194772e68955b. No physical interlock was created.

Read-only characterization run 46448553760 passed, evidence 15393371231 SHA-256 d424b247bac2786993329db3c5fa3e59ceb117f9637177b9ab19779ca49de195. Six physical PCI samples all read 00003000 at host 58, while other established dynamic fields varied. CardBus configuration remained unchanged. The ALi M1644 register semantics are unverified. Do not expand the mask or repeat activation based on those observations alone. C4.10d remains the latest CardBus activation result.

## C4.11 physical preactivation refusal — 2026-11-30

Driver CI 46446559266 green at 251d87535faca7f5a2013aeaee8d4c029bfe5369, artifact 15392156858 (252696 bytes, SHA256 c1d716a2fccb5b9d19deb076effd1185f72f3b7ac5bbd835a5fbae3b767bfd03); exact eight binary hashes are pinned in controller hardware/orders/c411.json. Controller run 46447590154, job 141949052428, head beeb8414bb6668dc55e719285b8b5458d642a1eb: offline tests and artifact verification passed. Physical profile, staging and CBPRE completed; PCIPRE refused with `Unexpected residual PCI changes: 00:00.00/58`. Evidence artifact 15393275319, 3310 bytes, SHA256 b4b21c6227e4c1eb362d4072e2394f49fa40d72d3161f034d05194772e68955b. The baseline comparison precedes persistent interlock creation and first resident load in the reviewed adapter; no activation occurred. Earlier phase-7 and clean-refusal lines are offline mock output, not physical results. At that checkpoint staging cleanup and actual register values were not yet independently verified; see the newer characterization above. Do not rerun activation or change masks without resolving the observed host bridge difference. C4.10d remains last completed physical activation. No DMA, slot1 or reboot.

## ExCA preflight CI

CI run 46442488744 passed for source 75234b6cd72568ea811440343d5611eda7469b71. Artifact 15390146905 is 252661 bytes. Its ZIP digest was independently checked after download, together with these member hashes. This artifact includes the ExCA preflight and EEPROM hardening. The physical ExCA baseline is unobserved and no controller order has been submitted.

~~~text
9fd21523231278548c224b57aa200cf334d3f6a39b896cb595128a8a4c5afeca  15390146905.zip
1501064b573a86b5b74fe479ab3fe49e0a95bc762a91ae910d98dd58f6fc6e1a  out/ATH5K.JLM
c741305f652fda1f12363cde18675801b02fee3ebfe23fd25c1a78446f656d9c  out/CARDBUS.JLM
cb91e1811fb4668896bb3998592cf44f0d9a7fc75185f239396bc7f508510997  out/CBPROBE.COM
4aecf9901735c4c9aaa3604f7251c7998142c09d19cc0dad06db0c38a350173c  out/CBSTART.COM
f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8  out/CBSTOP.COM
150a08790000dcd6774771295b8e1b46c526edf8bc38721e24b2864f4fd24eb0  out/FRES.JLM
17512e519724060be8ced093dc299a31f1720d5ca056b27d56e77c44b18d8adb  out/MAPLOCAL.COM
b3553a8dca1fc5e888e72e4305c7cd5e48ad0808bbeb6dee941bec917e0ff478  out/PCIEVID.COM
~~~

## ExCA baseline preflight

Local source e73af5c extends a4d15fa. The ToPIC97 specification describes 802 as writable power control and 816 bits 5:0 as writable control, with bits 7:6 voltage-sense inputs. Before sequencing writes zero, the provider now requires 802 and 816 writable bits to be zero, as well as 81E to be zero. A nonzero baseline refuses before socket power and retains or releases resources according to existing rollback results. Tests cover every refused control bit, all four voltage-sense combinations, and refusal cleanup. Local driver validation passed 301 Rust tests, three Python tests, target modules and all seven QEMU cases. This relies on a family register specification; actual ToPIC100 baseline and semantics need physical observation. CI for these local commits, an exact pinned artifact and reviewed controller order remain outstanding. No hardware order was submitted.

## Shared ExCA global control gate

The ToPIC97 register specification identifies ExCA 1E/81E as global control shared by both sockets. Standalone power sequencing wrote zero there without recording its original value. Source a4d15faff550b575f83f0b75397e739308ef3f7c now checks the mapped byte is zero before any socket power sequencing and never writes it. A nonzero or FF read fails closed and releases the mapping and claims when cleanup succeeds. This preserves the known zero case without restoring a shared register that another function might own. A regression verifies refusal before power and clean rollback. Local host and target builds passed, including 300 Rust tests, three Python tests and seven QEMU scenarios. Physical initial ExCA 81E has not been captured, so the gate may refuse on the DynaBook. ExCA 802 and 816 remain outside the PCI snapshot and require independent rollback review. This is a prerequisite improvement, not a C4.11 contrast. Do not submit hardware until current source CI, pinned artifact and controller order are reviewed.

## Forwarding comparison

The Intel 21153 PCI-to-PCI bridge documentation specifies memory enable for downstream memory forwarding and master enable for upstream memory forwarding (https://downloads.bl4ckb0x.de/download.intel.com/design/archives/pci_bridges/21153/27807001.pdf). This is an independent bridge implementation and does not establish ToPIC100 behavior. It weakens the inference that a secondary-bus transaction necessarily requires setting the primary command master bit. The ToPIC97 family document does not independently resolve that dependency. Do not treat bridge mastering as a proven fix.

## EEPROM data read failure

Local source commit 109e4e2 rejects an all-ones 32-bit EEPROM data register read after completion, while preserving a valid 16-bit FFFF word. The regression and full local build passed, including 299 Rust tests, three Python tests, target modules and seven QEMU scenarios. The first SREV read still fails earlier in C4.10d. This change has no physical qualification or associated published CI.

## Bridge forwarding hypothesis

The locally held ToPIC97 family register specification describes the first memory window as forwarding PCI memory transactions to CardBus and defines secondary status in terms of the controller acting as a CardBus master. These statements suggest that bridge master enable may affect host reads, but do not establish that this ToPIC100 revision requires it. The historical successful integrated code enables bridge and endpoint mastering; C4.10d uses memory-only command on both. This is a candidate explanation, not a diagnosis. The original constraints exclude DMA and sibling activation. The controller's current order also prohibits a new mastering contrast until a reviewed order and rollback audit exist. The endpoint must remain isolated and a bridge-master experiment needs documented drain and failure recovery before hardware use. No test was submitted.

## Integrated teardown audit

Ferric DOS integrated power_down_slots does power down the socket, but does not restore captured bridge or child configuration. Its child command write echoes the upper PCI status word, which can clear W1C status bits. gate1_wifi_disconnect also unlocks DMA after bounded engine polling without proving a PCI drain. cb_reset resets software state alone. The integrated initializer touches both sockets and enables bridge and child mastering. Consequently this existing path cannot meet the no-DMA, no-sibling activation and verified rollback conditions for the proposed positive-control capture. A safe replacement requires a separately reviewed slot-zero transaction and cannot be inferred from the existing shutdown path. No adapter or physical order was submitted.

## Integrated capture investigation

The current integrated Ferric DOS source already exposes live bridge and child values through WPROBE /D and read_slot_diag. The older WDIAG7 capture in docs/hardware/dynabook-ss2000m-wifi.txt predates or omits those fields, so it cannot supply the matching active PCI snapshot. The current cb_reset only resets software state. The integrated initializer configures both bridges and enables mastering, and its diagnostic reassertion can also enable mastering. It has no demonstrated full bridge snapshot restoration. A hardware adapter must establish isolation, quiescence and exact restoration before running this profile. Do not reuse the standalone teardown as proof.

Ferric Drivers CI run 46437968046 succeeded for cc494faf84ca15f3880a59f1aa24b7f1713f860c. Latest controller smoke remains 46437607749. No new physical CardBus test was performed.

## Physical controller check and bridge evidence

The private hardware smoke run 46437607749 passed on LAZYDOG, evidence 15388181193. DOS returned the expected echo, exit 0 and DONE. It exercised the controller connection only. Last card measurement remains C4.10d resume 46343551887 (evidence 15343705431). Its source was Ferric Drivers build #111 on this branch.

Source a99b6d68de65b492d8e25335f02bcc46d8b77945 passed CI run 46364344985. Artifact 15351583076 was independently downloaded and hashed. The ZIP and member digests are below. These are build identifiers only.

~~~text
9988ef4a6a0db2b92b37c0f19ba9f0eb70f9c135f59647c7414e47ca72ab2b44 15351583076.zip
66f7c03116187259e2b7b5539ab8602d8c2a0d46a5ae1742dd33e70049310315 out/ATH5K.JLM
d9d10a378bbc9edc3a03af05847ad77497c53f60ea182b465a28d4cf6dfe0821 out/CARDBUS.JLM
cb91e1811fb4668896bb3998592cf44f0d9a7fc75185f239396bc7f508510997 out/CBPROBE.COM
4aecf9901735c4c9aaa3604f7251c7998142c09d19cc0dad06db0c38a350173c out/CBSTART.COM
f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8 out/CBSTOP.COM
150a08790000dcd6774771295b8e1b46c526edf8bc38721e24b2864f4fd24eb0 out/FRES.JLM
17512e519724060be8ced093dc299a31f1720d5ca056b27d56e77c44b18d8adb out/MAPLOCAL.COM
b3553a8dca1fc5e888e72e4305c7cd5e48ad0808bbeb6dee941bec917e0ff478 out/PCIEVID.COM
~~~

The integrated 30094b0 source saves socket_state during voltage sensing, before applying 3.3 V. Its printed 30000820 cannot be compared as a post-reset sample to C4.10d's live 30000829. The successful capture lacks full active bridge configuration. The no-card dump has reset asserted. The ToPIC97 family register document describes PCI Command bit 2 as allowing master operation on both buses. Applicability to ToPIC100 downstream host reads remains unverified. Keep bridge and endpoint mastering disabled. The historical 816/81E ordering difference has no demonstrated forwarding role or original ExCA byte restoration in the existing adapter. No physical write order was submitted.

## ATH5K reset release and address evidence

Local source `f2d71d3` stops before writing AR5K_CFG if PCU/baseband reset readback times out. The stuck-release regression observed two writes before the fix and one after. Local driver validation passed 298 Rust tests, three Python tests, target builds and seven QEMU scenarios. Published CI and controller evidence predate this change. The C4.10d SREV failure precedes reset. No new physical order was submitted.

The pinned [PCI0._CRS decode](https://github.com/kevsthabest/ferric-dos/blob/518ad728f884ea35246f110b474ce084badac1ea/docs/hardware/dynabook-ss2000m/research/acpi-resources.md) and [Linux resource record](https://github.com/kevsthabest/ferric-dos/blob/518ad728f884ea35246f110b474ce084badac1ea/docs/hardware/dynabook-ss2000m/research/linux-resource-qualification.md) place the DOS child window inside the firmware high PCI window. This resolves the static containment question. Why child MMIO returns all ones under DOS remains open. Next compare the successful integrated profile and standalone bridge control/window readbacks using existing captures.

## ATH5K transmit descriptors (local, 2026-11-30)

Source commit `634256ee3c609df3b9efe5ffb36444e4248e1881` groups the four-word transmit descriptor encoder in the shared ATH5K crate. The local Linux build passed 297 Rust tests, three Python tests, target builds and seven QEMU scenarios. Final ATH5K.JLM SHA-256 was `01e93ae08869d93ff4f9d4ff93767dd67c070282783794adfb8500cfcda1ace0`, matching the member in CI artifact 15346768941. Branch CI run 46353985295 covers the preceding published commit 4576f02. The local change has no CI run or controller submission. C4.10d run 46343551887 remains the physical checkpoint. Both SREV observations were FFFFFFFF and restoration passed.

## C4.10d completed — C4.11 research gate

Physical resume run 46343551887 green, controller 5f90f828a37e2430a54652a34471409a4c1e1fe0, evidence 15343705431 (13080 bytes, SHA256 59363770a27310fc5f7814dc324645afd6ed804d02352c6815de293c06d24c31), pinned source #111 artifact15343150547. Original run46343137231 failed controller response parsing after DOS recovery succeeded; resume did not repeat activation or /R. Actual physical MAPLOCAL after Stage5 status0, VMM00570005, OHCI10, socket30000829/control30, seven valid PTEs F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617; both SREV FFFFFFFF; PCI status A2100007 04900002 04800080 02900002 unchanged; reverse cleanup/restoration verified. Offline mock output is not physical evidence. Latest source CI 46346647940 green at 88040bbd5a9acaf3b61c823e03d18f6bfb4510b2; subsequent changes since 361300e are documentation only. No new physical order: historical integrated bridge/child memory reassertion already tested; remaining mastering and both-slot differences are outside authorization. Require documented distinct slot0-only memory-safe contrast and rollback audit before C4.11; prioritize offline ToPIC100 forwarding semantics and lower aperture resource feasibility, not speculative writes or repeated delays. No reboot, DMA, or slot1 activation. MAC/EEPROM not qualified.


C4.10d source #111 run46342705285 green 0f49677d51d6a55a26748e84e7822fe9d8fc9c18 artifact15343150547; independently verified archive 252623 bytes SHA256 5eeb2b0a67645357d26e8d3764f1156ffd7bb148bf7906854927dcd744841a74 and all eight approved binary hashes. Controller c471247403d3263c5f5e1ef5a6a68df9c10f69e2 pins exact artifact, prior C4.10c verified completion and recovery markers, baseline/Jemm, one retry only on valid translations and both invalid SREV, separate MAPAFTER capture and unchanged restoration gates. Physical outcome pending; no DMA or reboot.

C4.10d build #110 run46342074749 host tests/target builds passed, QEMU wireless gate failed: CBSTART > COM1 returned status1 instead of preflight5; new exact PSP tail parser incorrectly rejects whitespace retained by DOS redirection. Accept empty/whitespace-only or exactly case-insensitive /R with optional leading/trailing spaces/tabs, bounded PSP length, reject all other nonblank tails. Add QEMU smoke coverage for normal, /R, /r with trailing whitespace, /RX malformed, retaining original preflight checks. No physical activation. Await replacement source qualification.

C4.10d build #109 run46341739604: all Rust host tests passed, DOS PE32 linker failed E2028 undefined cb_reassert_stage5. New entry was absent from ld --gc-sections root list in crates/ferric-cb-provider/build.sh. Add -u cb_reassert_stage5, preserve existing roots, executable mode and all runtime gates. No physical test performed. Await replacement green build and pinned archive.

## C4.10d candidate

C4.10c physical 46341322096 green job141593424130 evidence15341698788 (12113 bytes), source #108 artifact15341464119, 55 offline tests. CBSTART phase7/status0, timing0082A800/buses00020200/cmd04900000; MAPLOCAL2 status0, OHCI10, socket30000829/control30, all seven PTE valid unchanged, SREV both FFFFFFFF, PCI statuses unchanged, reverse cleanup/full restoration verified. C4.10d candidate adds explicit one-shot CBSTART /R -> FD09 AX0F recovery in owned ready slot0 without consumer. Reassert same bridge window and memory-only command, then owned verified child timing/BAR/command2, D0 and retry byte already zero required, 10ms settle, no PMCSR writes, no I/O/master enable, no new mapping, no reset, original snapshots preserved. Controller must run original MAPLOCAL then invoke /R only if status0 and both SREV invalid, sample MAPLOCAL again separately, compare exact active/post PCI and cleanup; any failure retains interlock. Require completed-15341464119.json. Source CI pending; not full integrated recovery with mastering, and no hardware until pinned green artifact.

## C4.10c candidate

C4.10c candidate: current integrated ferric-dos main 518ad728f884ea35246f110b474ce084badac1ea cardbus.rs explicitly reasserts MEM0 base/limit and bridge command after power-up and before child BAR configuration; also has reassert_stage5() when initial SREV invalid. Port first step only: same exact slot0 claimed window, verified socket power/reset released, AR2413 identity and child decode/master off, existing bridge command2, rewrite same MEM0 base/limit and command2 (W1C status zero), verify readback; original Snapshot restores on failure. No DMA, no I/O enable, no slot1 mutation. Remove C4.10b active sibling isolation from platform (retain reusable tested helper), retain C4.10a reset sequence. C4.10b physical run46338202372 evidence15341032700: both SREV FFFFFFFF, seven valid PTEs, sibling restored; final unrelated southbridge80 transient 01230009->00000009 stopped interlock. Read-only characterization46338986975 evidence15340814952 returned baseline nine samples and one 01330009 within established mask; no new mask. Controller recovery submitted separately, no physical C4.10c before recovery verified and green pinned build. Next C4.10d bounded memory-only Stage5 recovery if still invalid; current integrated full master/IO path not copied blindly.

## C4.10b recovery checkpoint

C4.10b checkpoint: source #106 run46337740336 green 206af9b8706c069e4a7aea221fca678eed530d09 artifact15341051950; physical run46338202372 failed final restoration, evidence15341032700. Both SREV FFFFFFFF, seven valid PTEs, both bridges restored exactly, reverse unload exit0; southbridge 00:07.00/80 01230009->00000009 outside existing mask00100000. Read-only characterization run46338986975 green, artifact15340814952 (17258 bytes), nine samples01230009 and final01330009, all within existing tolerance; interlock explicitly retained. No proof of semantics of transient zero upper bits; do not broaden mask or infer reboot. Next review recovery and historical integrated post-power bridge window reassertion and Stage5 recovery, isolate memory-only changes with strict ownership/rollback, no slot1 activation or mastering. No activation submitted.

## C4.10b candidate

C4.10b candidate: isolate unassigned sibling bridge 00:11.01 command decode/master bits (BIOS 04900007 -> 04900000) before slot0 stage; exact rev32, header, bus4, BAR/windows zero, IRQ and status; full machine fingerprint confirms no responding bus4 devices. Claim sibling BDF via FRES first, retain claim on failed readback, restore exact BIOS command only after slot0 child/socket/config teardown, release sibling then slot0 lease. No sibling BAR assignment, power, reset, IRQ, bus routing or new decode/master; no writes to endpoint. Historical initial reset sequence retained as C4.10a baseline. This tests shared decode contention, not full historical two-slot initialization. Controller must explicitly allow only sibling command low16 7->0 during active captures plus existing shared legacy 44h delta; require exact original sibling at final, C4.10a completion marker15339573233, pinned Jemm and MAPLOCAL v2. Added sibling claim, refusal, command-only, rollback/readback/release tests; source qualification pending. Do not run old controller order on new artifact.

## C4.10a completed

C4.10a physical run 46336402923 green, job141577626464, controller f044f4d2b315068243fe8eec56f5241f7a132a1b, source build #104 46335254107 8e53490dd7d61d3406738392c9ed939db9b763cd artifact15339573233, evidence15340390950 (12129 bytes). First controller run46335743833 failed offline syntax (duplicate positional argument), corrected before physical. Actual 48 offline tests; CBSTART phase7/status0 timing0082A800 buses00020200 command04900000. MAPLOCAL ABI2 status0, VMM00570005, all seven PTEs unchanged and valid F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617. OHCI10, socket30000829/control30, both SREV FFFFFFFF. Raw PCI status before/full/single unchanged A2100007 04900002 04800080 02900002. Full reverse cleanup/restoration verified. Historical initial reset-order contrast alone did not restore MMIO. Next C4.10b: review isolated historical ExCA byte ordering (802/81E/816 vs 802/816/81E), and evaluate higher-value bridge/shared-slot forwarding differences before choosing next candidate. Do not repeat delays or mapping investigations. No DMA, no slot1 activation without separate resource/rollback audit; no reboot required. C4.10a completion marker15339573233 is next prerequisite.

## C4.10a candidate

C4.10a candidate: reviewed exact historical integrated 30094b04d77c96ed882a4e1b0aa79b6a6e66b982 cardbus.rs against current config.rs, platform.rs, power.rs and provider.rs. The historical code releases CRST before initial ExCA/socket disable, then asserts CRST during 3.3V application. Isolate only initial reset ordering on the exact audited slot0 ToPIC100/ALi/addresses, require Vcc/Vpp control zero, mask events first, release CRST before ExCA disable, keep 250ms off delay and existing ExCA byte order, voltage sensing, power-good, rail/post-reset timing, child memory-only and teardown unchanged. Normal paths and all rollback use original reset-asserted power_off. Added tests for order, unchanged delays and live-rail refusal. Do not enable bridge IO/mastering, endpoint master, slot1, or change posted-write settings in this candidate. This is a single historical-derived contrast, not a full historical control. C4.9d physical success and clean marker15339465918 required for controller order, reuse MAPLOCAL v2 and exact Jemm hashes. Source qualification pending.

## C4.9d completed — correct physical mappings

C4.9d physical run 46334504472 passed, job141572130321, controller d675ec8cb5c0ed946a36c594ce305c09629b5926, source build #102 46333637655 f533cbcb673a40d6609dd7576f779e1723755c5d artifact15339465918, evidence15338584676 (12092 bytes). 45 offline tests. Real runtime VMM00570005, MAPLOCAL ABI2 status0, seven PTEs F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617 all valid. OHCI rev10, provider/independent socket state30000829 control30. Both Atheros SREV FFFFFFFF despite correct frames. PCI status before/full/single unchanged A2100007 04900002 04800080 02900002. CBSTART phase7 status0, reverse unload and full restoration verified. No reboot or DMA. Incorrect page-table frames/required flags ruled out for sampled mappings, not all possible CPU/cache/bus effects. C4.10 next: review historical integrated 30094b0 CardBus/Atheros initialization, isolate a no-master/no-DMA comparison with exact preflight/rollback and PTE-positive controls, no simultaneous integrated provider, no arbitrary config writes. Do not repeat C4.9d or sweep delays. No physical activation until new source qualification and pinned order.

## C4.9c result / C4.9d candidate

C4.9c physical run 46333200446 green, 42 offline tests, evidence 15339036623 (11968 bytes), source build #101 artifact 15338741233. Runtime version 00570005 matches Jemm 5.87. Status8 bounded refusal on provider socket PTE F7E00677: correct frame F7E00000, P/RW/PCD/mapped flags present; diagnostic wrongly required USER clear. Jemm PageReserve sets USER and PageCommitPhys preserves existing low flag bits, even without PC_USER in requested flags. All remaining PTEs/register values FFFFFFFF are UNOBSERVED sentinels, not readings. CBSTART phase7/status0 and full baseline restoration verified, no reboot. C4.9d changes only diagnostic validation mask 417->413, accepts observed USER/A/D/reservation bits, retains frame/present/RW/PCD/mapped checks. Adds regression using exact live PTE, wrong frame and missing mapped flag. Controller parser must mirror mask and require prior C4.9c cleanup; no physical run before green new artifact. No driver mapping behavior changes, no DMA.

## C4.9c candidate

C4.9b local release comparison 46331903316 passed on LAZYDOG; official Jemm v5.87 archive SHA256 2584e43d02b5ebfaecd1ecd734a8b79ebef37b7df54e211190aa29e6b469f073, both installed root binaries exact byte match, release source tag resolves to 89cd461f539120cbb4c37f677987e64823930cc7. C4.9c extends MAPLOCAL ABI to v2 128 bytes: runtime VMM version, seven raw PTEs for owned provider socket/root/new socket/full child first and SREV page/independent SREV. Only JLoad v5.87 runtime version 00570005, system-owned aligned mappings, paging enabled; source-private FF800000 mapping region from exact release, no arbitrary DOS address interface. Validates physical frame, P/RW/PCD/mapped bit/no user before reads; stops safely on mismatch, controls must agree. No page table writes, no DMA. Prior C4.9a artifact not repeated. Controller must rehash live root JEMMEX/JLOAD and CONFIG.SYS immediately before activation, verify completion marker, parse v2 and retain interlock on cleanup failure; source CI pending. This is version-specific, not portable; no proof yet of live PTE correctness.

## Current checkpoint — C4.9a completed

C4.9a physical run 46329620455 passed, controller d53d34519d3f5af265e5709763ed17a38cb615bf, source build #99 46329074427 cdf33c309765ebbba5d05105b199d28c0b37e3e6, artifact 15337067574, evidence 15337890843 (12024 bytes). 39 offline tests. Actual MAPLOCAL status0, OHCI F7EBF000 rev00000010, socket F7E00000 provider and independent state 30000829/control00000030, child F7D00000 full and single SREV FFFFFFFF. PCI status before/full/single identical A2100007 04900002 04800080 02900002. CBSTART phase7/status0, reverse unload and baseline restoration passed, interlock removed. Same-session root/socket mapping positive controls pass; child-specific translation/forwarding/endpoint remains unresolved; no new PCI error flags observed, not proof no abort. C4.9b next: safe version-specific Jemm page translation evidence and compare known-working integrated-derived no-DMA control, no timing sweep, no DMA or slot1, do not repeat artifact. No reboot needed.

## Current checkpoint — C4.9a

C4.9a build #98 (46328757742) failed host test compilation E0433: scripts/test-drivers.sh invokes rustc directly, so adding ferric-hw to Cargo.toml/lock was insufficient. Added the missing --extern ferric_hw argument to the Atheros provider host test command; no production diagnostic change. Target build and QEMU had not run; await green replacement CI. Do not deploy #98.

C4.8b physical run 46328152402 passed 36 offline tests and full restoration, artifact 15336826731; both SREV maps FFFFFFFF. C4.9a adds fixed read-only MAPLOCAL.COM (FD0A AX12, 96-byte ABI) for same-session OHCI, provider socket and independent socket maps, full and single child maps, immediate host/bridge primary/secondary/child raw PCI status before and after full SREV. Fixed resource and memory-only gates; mapping failure stops, failed free retained. No device writes or arbitrary address interface. PTE inspection deliberately deferred pending safe Jemm-specific mechanism. Source CI and controller integration pending; do not repeat C4.8b.

## Root-cause research checkpoint

See [C4.8 MMIO root-cause investigation](docs/c48-mmio-root-cause.md). Correct identity ToPIC100 1179:0617 (Linux TOPIC97 path), actual C4.7c/C4.8a artifacts compared; no new status flags and identical bridge/card active values, both mappings FFFFFFFF. Historical integrated success confirmed. Prioritize same-session socket/OHCI/child mapping and immediate PCI status/PTE evidence, reviewed no-DMA integrated-derived control, then targeted aperture or sequencing experiment. C4.8b #95 mock recorder fixed by 6cd784b, #96 pending. No physical deployment from failed CI.


C4.8b build #95 (46325980698) failed host regression only: mock delay recorder was not wired, observed [] instead of [250,25,10,100,500]. Corrected mock implementation only; production candidate unchanged. No physical deployment. Await new green CI.

## Current checkpoint — C4.8a complete; C4.8b candidate

C4.8a real hardware run 46322357776 (controller 940ff2691c07cefe25fc13cdf363e09ebf7e5a29), source build #94 46317920397 at 5f77a35fb7c0dc666415b823d2cd64408c89034b, archive 15333170563, evidence 15334970510. 34 offline tests, verified artifact, CBSTART phase 7 status 0 (0082A800/00020200/04900000 staging sample), ATHDIAG probe 8 stage 2 both mappings FFFFFFFF, no MMIO writes. CBSTOP and reverse unload succeeded; final restoration verified; interlock cleared. No reboot needed. Earlier C4.8a failures were coordinator preactivation errors, not hardware.

C4.8b isolates post-reset settling interval 100→500 ms before child PCI setup, leaving all existing rail-good, reset, 3.3V voltage, rollback, bridge timing, ExCA ordering and DMA gates unchanged. Historical integrated code uses nominal 100 ms but different PIT arithmetic; this is a conservative timing hypothesis, not a proven match or fix. Added host regression asserting exact delay sequence and unchanged cleanup. Await green source CI and new pinned physical order requiring C4.8a verified cleanup. If SREV still FFFFFFFF, investigate initial reset/ExCA sequence or host bridge forwarding, one variable per experiment.


## Current checkpoint — C4.7c physical transaction passed; SREV still unreadable

2026-11-29. Source build #92 run 46317052271, commit a0f2f4ffeca26cf9cf88eb26683c5cedc32a5fec, artifact 15332546163, ZIP SHA256 bf5e9dfca563c4a3a356258989d9d7ad052236218d93ec2e3c13c743de60f6e0. Controller commit bc089c873cf3c165b64e29055ab0c87fe3d0ad08; physical run 46317431791 passed, evidence artifact 15332746151 (12021 bytes). Actual physical CBSTART trace phase 7 status 0, timing 0082A800, buses 00020200, command 04900000 (pre-rollback/staging sample, not active command). Active bridge and card passed memory-only checks. ATHDIAG probe 8 stage 2; both full and independent 4K SREV reads FFFFFFFF, map status 2, no MMIO writes. CBSTOP and reverse unload succeeded; CB and full PCI restoration verified under existing dynamic-bit policy. Interlock removed; exact artifact marked complete. 32 offline tests passed. No reboot needed.

Next: compare integrated known-working socket/reset/ExCA sequencing and bridge forwarding against standalone. Prefer read-only active socket/bridge/child evidence first, then one narrowly scoped change per candidate. Do not enable bus mastering, change slot 1 or install packet driver. Root OHCI positive control already passed. No evidence that timing correction alone restores MMIO. Owner authorized controlled AgentD reboot but boot profile routing still requires qualification; no uncontrolled retry. C4.7a recovery 46316607169 passed (artifact 15331129423).


Updated 2026-11-29. **Read this section first; the historical Gate C handoff below is not the current execution order.**

## C4.8a candidate (source)

C4.8a candidate: single change to standalone ExCA byte-write ordering (same-address volatile byte read immediately following each write, matching historical integrated Ferric 30094b0 exca_w8). No new writes, no changes to ExCA offsets/order, reset, voltage, bridge configuration, waits, DMA or cleanup gates. This tests posted-write completion, not register writability. Source CI and one pinned C4.8a physical diagnostic required. Compare SREV and full restoration to C4.7c; if unchanged, isolate next variable. Do not repeat previous artifact.

## Previous checkpoint: C4.7a — physical bridge timing readback failure

- Driver branch: `stage-i/modularization-foundation`, latest qualified build source `6fdd5dba1dcdf8ee2003e9c392f2131fcd14903b` (build #91, run 46314772155, green host/target/purity/QEMU). The diagnostics source was introduced at `1461b4b110dc915d02c52367d0010750b1432974`; build #90 failed to retain its linker export, fixed by #91.
- Green archive ID 15331612040, 250395 bytes, SHA-256 `2341359a9bfc0be94227a26f6d736abade32c17a50147301425a04ee214c804a`. Exact per-binary hashes are in the private controller order and RESULT.JSON.
- Private controller: `kevsthabest/dynabook-agentd`, C4.7a workflow source `91927a7b954b5e5394e1d1b13c54b9772dcf153d`. Physical run 46315399143 attempt 1 failed at CBSTART after passing baseline and verifying all eight binary hashes. Evidence artifact 15332001561; raw cbstart.LOG and RESULT.JSON directly inspected.
- **Current safety state: post-reboot baseline verified; prior transaction cleanup not verified. Owner confirmed reboot; recovery run 46316607169 passed, artifact 15331129423, previous interlock archived. Next activation requires green C4.7c source CI and fixed reviewed order.** Atheros was not loaded/probed in C4.7a; no DMA.

Raw physical result:

```text
CBSTART: status=5
CBSTART: trace_hex=01000000030000000500000000A882000002020000009004
```

Six LE dwords: ABI 1, phase 3 (bridge staging/readback), status 5, bridge 0Ch=0082A800, 18h=00020200, 04h=04900000 (command low word 0000). Candidate writes requested 0082A808 and B0020200. This proves the exact candidate readback requirements failed; it does **not** yet prove universal writable masks or that correcting validation will restore Atheros MMIO. Primary latency A8 stuck, cache-line 08 and secondary latency B0 did not. Trace is before rollback, not a final configuration capture.

## C4.7c candidate — source implementation

The bridge staging verifier now accepts either the exact requested timing pair or the exact observed 0082A800 / 00020200 pair only on the fixed rev32 slot-zero boot profile (original 0Ch=00824000, 18h=00030300, command 0007, exact resource addresses/IRQ). Writes and rollback are unchanged; other pairs, wrong revision, wrong profile or failed routing/primary latency remain rejected. Added masked-hardware mock tests. Source CI and physical validation pending; controller must accept the same exact pair at active validation, without changing strict cleanup. Recovery confirmed green at 46316607169.

## CI trigger correction

PR #1 remains open but currently reports mergeable=false; the branch candidate did not receive its normal pull_request CI. Enable explicit pushes on this development branch for source-only hosted CI. Do not merge or resolve unrelated changes blindly. Owner has authorized controlled AgentD reboot once the actual profile routing is qualified; existing ONCE/STICKY/CLEAR verbs do not directly select menu number.

## Immediate continuation

1. Check the latest controller and driver CI, and current interlock/recovery state first; another agent or scheduled run may have advanced this checkpoint. Do not repeat completed artifacts.
2. After owner-confirmed reboot, adapt fixed C4.7 recovery for the precise C4.7a failed run/artifact, pinned read-only probes and recovered baseline. Retain strict active cleanup; do not assume reboot succeeded.
3. Inspect ToPIC95 revision 32 register semantics and integrated reference (`ferric-dos` historical `30094b0`, cardbus.rs). Distinguish attempted writes from measured physical readbacks. Use observed values to design a narrowly revision-scoped correction, test hardware-masked register behavior, preserve rollback and memory-only gate. No speculative DMA or slot-one activation.
4. Green source build, pinned ZIP and per-binary hashes, fixed reviewed controller order, offline tests, physical test with exact active/readback and restoration checks. Capture diagnostic if unsuccessful, stop on uncertainty. If SREV becomes valid, qualify MAC/EEPROM before separate DMA work.
5. Document results and refresh this handoff, PLANS.md, relevant qualification docs and private controller handoff. Never commit credentials, raw private firmware or unreviewed captures to public source. Do not modify the parent OS's working default.

## Prior evidence and design constraints

| Gate | Outcome |
|---|---|
| C4 | Slot zero CardBus start/stop passed, child 168C:001A memory-only. SREV unreadable. |
| C4.3 (46304760317) | Both full and independent 4 KiB SREV reads FFFFFFFF. Cleanup initially blocked on chipset PCI delta. |
| C4.4 (46306557182), recovery (46306891406) | Characterized bounded ALi dynamic bits; recovery baseline verified. |
| C4.5 (46310752834) | Root OHCI register revision 00000010 via same Atheros mapping mechanism; no CBSTART. Clean restoration. |
| C4.7 build #89 | Timing candidate CI passed; physical run 46312362000 attempt 2 stopped at CBSTART status 5. |
| C4.7 recovery (46313758236) | Baseline verified, old interlock archived. Recovery-only ALi audio error-latch clear C2900007 → 02900007 on eight reported functions; use recovered baseline for new active tests, no broad exemption. |
| C4.7a (46315399143) | Phase 3 confirmed, above. New interlock retained. |

Machine: Toshiba Dynabook SS2000M, BIOS 1.20, ToPIC95 1179:0617 rev32, known AR2413 168C:001A in slot 0, wired profile 5 with Jemm/JLOAD, no integrated Ferric residents. Socket BAR F7E00000, child window F7D00000–F7DFFFFF, secondary bus 02, IRQ 11. Bridge/child command low word 0002 when active. Slot-one legacy register 44h temporarily changes 000003E1→00000001 during activation; original required at cleanup. Only the empirical C4.4 dynamic masks may differ in active restoration. DMA/bus mastering, packet driver install, scanning and slot-one activation remain blocked during this stage.

## Agent workflow and continuity

Read AGENTS.md in both repositories and this current section before acting. Use GitHub Actions for source CI and the private coordinator's fixed hardware orders on trusted LAZYDOG, shared concurrency group and persistent interlock outside checkout. Inspect actual logs and artifacts, not merely green/red status; distinguish mocked/offline logs from physical output. Prefer autonomous continuation, poll CI within the session when practical; the existing hourly qualification automation can resume long-running jobs. Ask the owner only for genuine intervention such as reboot, access or safety decisions. No background-completion claims without automation. Never repeat an uncertain hardware transaction or force unload.

At each material checkpoint, update this current section with date, branch/commit, exact run/artifact, actual outcomes, safety state, next action and owner blocker. Archive older details below or in qualification docs rather than losing provenance. For a new chat: open this file on the development branch, check private coordinator latest run and AGENTS.md, resume the current checkpoint.

---

## Historical Gate C handoff (retained for provenance)

# Gate C handoff — 2026-11-29

**Gate C slot-zero activation and rollback passed on the Toshiba DynaBook SS 2000M.** The operator observed status 0 from both `CBSTART` and `CBSTOP`. ATH5K initialization, scanning and DMA remain unqualified. The DMA enable gate remains closed.

## Physical results

- `CBACTIVE.TXT` shows the active ToPIC95 bridge (`1179:0617`) with socket BAR `F7E00000`, memory window `F7D00000–F7DFFFFF`, secondary bus `02`, IRQ 11 and PCI command `0002` (memory decoding only, bus mastering disabled).
- On the tested revision, a successful start requires the driver to read child ID `168C:001A` and verify memory-only command bits on both devices. The saved CBPROBE output covers the bridge functions; the child evidence comes from the driver's success path and the operator-reported status.
- `CBPOST.TXT` matches `CBPRE.TXT` byte for byte across both bridge functions. Function 1 showed a transient change at PCI offset `0x44` during activation (bytes `E1 03` to `01 00`). Its cause remains open. The original bytes were present again after stop.

Each capture downloaded from the test directory was 2,911 bytes. SHA-256 digests:

| Capture | SHA-256 |
|---|---|
| CBPRE.TXT | `e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50` |
| CBACTIVE.TXT | `e33bcf217955d9c33e28d81382765849c76d43d3f9412cd962d95cb965f8ce20` |
| CBPOST.TXT | `e93507f831e0a2709ef9c94eeba7895e5e7b0bda9bde555efe9ca96690a8de50` |

## Build and deployment

- Built branch `stage-i/modularization-foundation` at `03d73a61361558eb745afe110eba3a8de84eca76`, the remote head at build time, in a fresh standalone checkout.
- Built the repository Dockerfile and ran `scripts/test-drivers.sh`. All 271 host tests passed and the aggregate JLM/COM build succeeded. The integrated Ferric DOS checkout was untouched.
- Ran `scripts/test-ethernet-qemu.sh`. The first run hit a serial-log read error on the Windows bind mount. All seven scenarios passed when rerun against the same binaries with fresh logs on the container's Linux filesystem.
- Reviewed the activation path. It requires the fixed slot-zero resource proposal, the captured PCI inventory and the Linux-derived resource exclusions. The provider checks memory-only command bits on both bridge and child and rejects DMA enable requests.
- Created a separate `C:\GATEC` directory after FTP connectivity returned. Uploaded the nine binaries and three text files sequentially in binary mode. Verified every remote size and downloaded every file for byte-for-byte comparison. The boot files and installed drivers were left intact.

## Physical test procedure used for this run

Cold boot the same BIOS 1.20 machine with Jemm loaded and JLOAD available. Leave integrated FERRIC.JLM and competing hardware drivers unloaded. Insert the known AR2413 in slot 0 and leave it there. Run each command individually.

```bat
C:
CD \GATEC
CBPROBE > CBPRE.TXT
JLOAD FRES.JLM
JLOAD CARDBUS.JLM
CBSTART
```

Only after CBSTART status 0, run `CBPROBE > CBACTIVE.TXT` and inspect it with `TYPE CBACTIVE.TXT`. Expect bridge 1179:0617, socket BAR F7E00000, child window F7D00000–F7DFFFFF, secondary bus 02, child 168C:001A and IRQ 11. The low three PCI command bits on both devices must equal 2 (memory decoding only).

If the active configuration matches, run `CBSTOP`. Only after status 0:

```bat
JLOAD -u CARDBUS.JLM
JLOAD -u FRES.JLM
CBPROBE > CBPOST.TXT
```

Stop on any unexpected nonzero status, configuration change or lockup. For 5 or 6, record output and stop before Atheros testing. For 7, cleanup is retained. Record the output and safely cold reboot without forcing unload. Keep ATH5K unloaded, scanning off and DMA disabled. Return the available captures and screen statuses for comparison of the pre-test, active and restored states.

## Verified FTP readback

| File | Bytes | SHA-256 |
|---|---:|---|
| ATH5K.JLM | 23552 | `f73a6f6391ebd64b88e19487c1c4f9825fdc40f34fde9526b839445db8e72de9` |
| ATHDIAG.COM | 475 | `d62203642b33b5eeafa1860ebd2a9609cd13d11abf559f8d11c78fa416308d94` |
| ATHSTOP.COM | 106 | `0582307afb7ff72fa96e5c575a52add6fbf1d626b3209098ace4ccb36f129c95` |
| BUILD.TXT | 543 | `aacc268c2c5a1e936419b4fe5ad0f93890a13681db23ad77c65b9cf668bc957a` |
| CARDBUS.JLM | 18432 | `2f9e12396ed5147f600082a15e6beec08467c0379aaea74f4e7ed438263d747f` |
| CBPROBE.COM | 1177 | `cb91e1811fb4668896bb3998592cf44f0d9a7fc75185f239396bc7f508510997` |
| CBSTART.COM | 108 | `4aa252ec8da06cd3811b62a49ea126ca666b7ea05517c4448fafd05118f15c85` |
| CBSTOP.COM | 107 | `f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8` |
| FRES.JLM | 5632 | `8a6f80199fb7ccc9f0bf31fbd836913635f64717d18f9cd0bde46ca0a9e8ca45` |
| PCIEVID.COM | 414 | `b3553a8dca1fc5e888e72e4305c7cd5e48ad0808bbeb6dee941bec917e0ff478` |
| README.TXT | 1127 | `7894aa2efb54885cef870ba72a832cefc3fbe141bf78049940bef1b5068ce2dd` |
| SHA256.TXT | 988 | `74191c0678621262f1d40a67ff050f3debb5bd1580bba1c052de8275348c707f` |


## C4.10d physical evidence and C4.11 branch gate

C4.10d resume run [46343551887](https://github.com/kevsthabest/dynabook-agentd/actions/runs/46343551887) completed green on 2026-11-29 Atlantic time (GitHub timestamp 2026-11-30T02:54Z), evidence artifact [15343705431](https://github.com/kevsthabest/dynabook-agentd/actions/runs/46343551887/artifacts/15343705431), 13,080 bytes, SHA256 `59363770a27310fc5f7814dc324645afd6ed804d02352c6815de293c06d24c31`. It resumed existing recovery state without repeating CBSTART or Stage 5 recovery. MAPLOCAL v2 returned status 0 and seven valid PTEs (`F7E00677 F7EBF617 F7E00617 F7E00617 F7D00617 F7D04417 F7D04617`); both full and single SREV remained `FFFFFFFF`; PCI status dwords were unchanged; normal stop, reverse unload and hardware restoration passed. This evidence is from Ferric DOS source build #111 (`0f49677d51d6a55a26748e84e7822fe9d8fc9c18`, artifact `15343150547`), **not** from this modularization branch.

The smallest apparent C4.11 candidate, repeating the owned slot-zero memory-only Stage 5 reassertion, has already been exercised in the C4.10d path; it produced no valid SREV reading. Repeating it is not a distinct contrast. The current branch does contain a dispatcher route to the audited slot-zero start (AX=0B) and one-shot Stage 5 recovery (AX=0F). The audited start fingerprints the captured inventory and fixed resource profile before entering the transaction. The resident API denies bus-master enable, the platform's sibling isolation hook is the default no-op, and no sibling power/configuration activation occurs. Snapshot, lease and reverse-cleanup paths retain ownership when cleanup cannot be verified. These source-level properties do not substitute for a branch build and qualification.

## Current branch, CI and C4.11 gate — 2026-11-30

Remote `stage-i/modularization-foundation` head: `fe0f4f1fef4fbc6b3235e8122aa9509b5ca070f3`. Source commit `b4d6f94e8e49816500465f1ed505b958bf627a25` normalizes PX JLM PE COFF timestamps to `SOURCE_DATE_EPOCH`; handoff commit `fe0f4f1` records the reconciliation and validation. PR [#1](https://github.com/kevsthabest/ferric-drivers/pull/1) remains open, draft, unmergeable, 126 commits ahead and 20 behind `main` (`46572be17da3c3238f1ac6eee32938b937a04ab9`). PR #5 is a separate docs-only branch.

GitHub Actions [run 46353050666](https://github.com/kevsthabest/ferric-drivers/actions/runs/46353050666) succeeded for source commit `fe0f4f1fef4fbc6b3235e8122aa9509b5ca070f3`: pinned toolchain image build, host tests/target module builds, all seven QEMU scenarios, and artifact upload all passed. Artifact [15346768941](https://github.com/kevsthabest/ferric-drivers/actions/runs/46353050666/artifacts/15346768941) is 252,618 bytes; SHA-256 `9fa828975ea4e4656f0ed4e4eb157802462523b9aef62ec562e953d840f9bca9`. The downloaded ZIP hash matched the GitHub artifact digest.

| Artifact member | Bytes | SHA-256 |
|---|---:|---|
| `ATH5K.JLM` | 28672 | `01e93ae08869d93ff4f9d4ff93767dd67c070282783794adfb8500cfcda1ace0` |
| `CARDBUS.JLM` | 22016 | `d9d10a378bbc9edc3a03af05847ad77497c53f60ea182b465a28d4cf6dfe0821` |
| `CBSTART.COM` | 313 | `4aecf9901735c4c9aaa3604f7251c7998142c09d19cc0dad06db0c38a350173c` |
| `CBSTOP.COM` | 107 | `f251c8b5d48c9fe6c447ad84c77bf4f0d01602d1f7bbe8a7f1f98485d3a087f8` |
| `FRES.JLM` | 5632 | `150a08790000dcd6774771295b8e1b46c526edf8bc38721e24b2864f4fd24eb0` |
| `MAPLOCAL.COM` | 299 | `17512e519724060be8ced093dc299a31f1720d5ca056b27d56e77c44b18d8adb` |
| `MMIOCTRL.COM` | 199 | `0dffdeea07d59e4b61d6a1de0ba0dbcecc185d84dbf67ae24198034c4ec0e302` |

Local `scripts/test-drivers.sh` and `scripts/test-ethernet-qemu.sh` passed on the refreshed tree; the former ran Rust host tests, target builds and purity/read-only checks, the latter passed all seven QEMU scenarios. A final focused timestamp run passed all three tests. Two post-fix same-container builds were byte-for-byte identical. The pinned local image was `ferric-drivers-build`, ID `sha256:9d71c71d50cc0df563c14ce41b6a9c8a3e9c54f06e4925f057501e75008649ce`.

C4.10d remains the latest physical result: run 46343551887 / artifact 15343705431, both SREV reads `FFFFFFFF`, seven valid PTEs, PCI status unchanged, verified normal stop, reverse unload and restoration. That run used Ferric Drivers build #111 (`0f49677d51d6a55a26748e84e7822fe9d8fc9c18`, source artifact `15343150547`) on this working branch. Repeating the memory-only Stage 5 reassertion is not a new C4.11 contrast. No C4.11 physical order was submitted.

Next C4.11 work is read-only research into ToPIC100 forwarding semantics and lower-aperture resource feasibility. The integrated historical initializer also enables bus mastering and iterates both slots, so it cannot be replayed under the current constraints. Any later hardware order still requires a genuinely distinct contrast, strict ownership/rollback, no DMA, no sibling activation and no automatic reboot.

## C4.11 independent investigation — 2026-12-01 (Luna)

Independent re-derivation of the standalone-vs-integrated difference catalogue from primary sources (ferric-dos gate1-svc cardbus.rs/ath5k.rs vs this branch's ferric-cardbus/ferric-cb-provider), plus one live read-only CBPROBE capture under the resident integrated core on the DynaBook (no activation, no writes, no interlock interaction). Full note: this section is the record; no separate document.

Verified EQUAL: bridge PCI config end state (BAR, MEM0, prefetch, latency, IRQ, 0x44/0x90/0xA0); bridge control steady state 0x0000 in the live working capture (the 0x0040 in the 2026-11-21 section-3 dump is CB_BRIDGE_CRST mid-sequence); power-sequence structure (both poll PWRCYCLE-set as completion); child config except command (timing A808, BAR, IRQ, retry byte 0, PM D0 — the integrated PMCSR write is a no-op when already D0); SREV protocol (the integrated ath5k path reads SREV before any wake manipulation).

Verified DIFFERENT: bridge command 0007 vs 0002; child command 0006 vs 0002; integrated initializes both bridge functions (live capture confirms fn=1 programmed), standalone slot 0 only; ExCA writes — integrated zeroes 0x802, 0x81E (GBLCTL), 0x816 in that order, standalone disable_exca_power writes only 0x802/0x816 and never writes GBLCTL (the audited start refuses a nonzero GBLCTL instead); socket state in the active window 30000829 standalone (PWRCYCLE + CSTSCHG still set) vs 30000820 integrated final (both clear), unexplained.

Procedural blocker unchanged: C4.11 preactivation still refuses on host bridge 00:00.00/58 (live 00003000 vs baseline 00001000, bit 0x2000, six samples). What that bit is, and whether it is volatile, remains unresolved; C4.3-era residuals at M1644 0x68/0xD4 and M1533 0x80 (the latter observed flipping between samples) suggest dynamic chipset status bits but do not prove it.

Proposed next steps, in order: (1) read-only matched capture extended to child full config, ExCA 0x802/0x816/0x81E and socket state/control in the working integrated state, plus time-sampled 00:00.00/58 in the test profile — satisfies the PLANS "matched active integrated capture" gate with the registers the 2026-11-21 capture lacks, and resolves whether GBLCTL or /58 differ between working and refusing states; (2) if a distinct contrast is still needed, GBLCTL parity (zero 0x81E in the integrated's order inside disable_exca_power, snapshot-restored) — slot-0 only, memory-only, within existing constraints; (3) the master-bit/both-slot deltas are a constraint decision for the owner, not an investigator call. No physical order submitted by this investigation.

## C4.11 documentation review — 2026-12-01 (Luna)

Plan-vs-documentation review against ferric-dos docs/hardware (datasheets catalogue + captures) and the ToPIC97 Register Spec (the family's register document for 1179:0617; no ToPIC100-specific public document exists and Linux treats 97/100 identically — the plan should stop listing a ToPIC100 datasheet as missing).

DECISIVE: ToPIC97 spec, bridge PCI Command register, D2 (Bus Master): "Enable to act as a master on the PCI Bus and CardBus. 1: Possible to act as a master on the PCI Bus and CardBus. 0: Impossible to act as a master on the PCI Bus and CardBus." Forwarding a host memory read to the card requires the bridge to master the CardBus side; with the standalone's bridge command = 2 (MEM only) it cannot, which explains the full evidence pattern (config cycles OK, socket MMIO OK, child MMIO all-ones, PTEs valid). The root-cause doc's Intel 21154 citation ("bus-master chiefly upstream") is the wrong reference for this silicon. The campaign's no-mastering constraint conflated the two command registers: the DMA risk lives in the CHILD's BME plus descriptor programming, not in the bridge's BME with child BME clear and no descriptors programmed.

Revised C4.11 candidate (owner ruling required — it excepts the written no-mastering rule on the bridge only): bridge command 2 -> 6 (MEM+BME, IO still off), child command stays 2, slot 0 only, no descriptors/DMA, snapshot-restored. Spec prediction: SREV reads 0x78.

Corrections to the 2026-12-01 investigation entry above, from the same spec: (1) Socket Present State D3 (PWRCYCLE) means "power supply balanced/unbalanced" on ToPIC — the 30000829-vs-30000820 delta is not evidence of an incomplete power cycle; both codebases' yenta-derived comments misdescribe these registers and should be corrected to the spec. (2) ExCA Global Control (0x81E) has no forwarding/power function (only the card-status-change initialized bit) — the GBLCTL-parity contrast is withdrawn.

Baseline 00:00.00/58: no M1644 register datasheet is public. The ALi sibling datasheet (M1541/M1542 Aladdin V, full text on archive.org/bitsavers) maps the 0x58 dword to the shadow-RAM write/cacheable-enable group; bit 0x2000 = F4000-F7FFF shadow write enable, a plain R/W BIOS config bit (baseline 0x1000 = F0000-F3FFF enabled only, the pattern a BIOS leaves after shadowing). Sibling inference, labelled as such; it fits the observed values but is not M1644-native proof. Resolution path unchanged: time-sample 0x58 across a boot to find when it changes, then mask or not on that evidence.

Datasheets: HAVE (ferric-dos docs/hardware/datasheets): ToPIC97 register spec, M1533 preliminary, M1535D brief, TC6371AF spec, NEC uPD720100A, Trident 4DWAVE TRM, Intel 8255x SDM. FOUND: AR5212 Multiprotocol MAC/BB Data Sheet (Sep 2003, full register chapter) is publicly downloadable via an FCC filing mirror (fccpdf.com/M4Y/M4Y-05-3220/583160.pdf) — the AR2413's family host-interface document, currently absent from the collection; it states SREV (0x4020) and the Sleep Control register (0x4004) "remain accessible when the AR5212 is in sleep mode", vendor-closing the sleep theory for the FFFFFFFF reads. MISSING AND NOT PUBLIC: M1644 register datasheet (M1541 sibling is the substitute), CyberBlade XP databook, M5451/M5229 standalone datasheets, uPD720100A User's Manual. Trap noted: the indexed "TMP95C061 datasheet" is a TLCS-900 microcontroller, not ToPIC100 — do not file it as bridge documentation.

Project completion state per the plan's own gates: wireless-qualification Gate B (resource authorization) is still incomplete (independent root windows, verified aperture extents, chipset reserved regions) and formally precedes activation; the new DynaBook BIOS dump (D:\bios\dynabook.bin, 2026-12-01) can be mined for ACPI/firmware reserved regions toward Gate B. The ferric-dos dynabook-ss2000m capture archive import remains outstanding per its IMPORT.md. Remaining after the MMIO question: Gate C activation qualification, Gate D DMA isolation (drain contract unimplemented in the resident platform), Gate E networking; ath5k FD0A is mapping-probe only until the bridge produces an eligible child.

## C4.12 bridge-mastering candidate — 2026-12-01 (Luna)

Owner approved the revised C4.11 contrast ("proceed", 2026-12-01) after the documentation review above. It ships as C4.12: in ferric-cardbus config.rs, reassert_memory_window now asserts bridge command 6 instead of 2 (entry accepts 2 or 6 so the Stage 5 re-entry stays idempotent; I/O is never enabled), and ferric-cb-provider's memory_only gate expects bridge command 6 with the child still at 2. Rationale is the ToPIC97 specification's bridge Command D2 definition, quoted in the code comment and in docs/wireless-qualification.md, whose Gate C mastering rule is corrected in the same change. The child's Bus Master bit and all DMA paths are untouched. Prediction: the ATH5K mapping probe reads SREV 0x78 instead of FFFFFFFF. Coordinator order, adapter expectations (bridge command 6 in validate_active; M1644 00:00.00/58 mask 0x2000 added to the restoration DYNAMIC_BITS on the C4.11-observed transition plus the M1541 sibling identification) and the physical run follow under the dynabook-agentd workflow; results land here when the run completes.

## C4.12 physical run — 2026-12-01 evening (Luna)

Coordinator commit f8598ea (dynabook-agentd main); workflow run 46776035785. The run stopped at the adapter's profile phase before staging anything: the DynaBook was in profile 1 (sticky AGENTD), not profile 5 — no interlock, no hardware operations; evidence artifact c412-evidence-46776035785-1. The pinned artifact remains re-runnable.

Getting the machine to profile 5 failed twice, and the physical run is PARKED at the owner's word (2026-12-01 20:45):

- MENUDEFAULT was temporarily set to 5 (CONFIG.SYS backed up on-machine first; note the backup written via AGENTD landed under the 8.3 alias CONFIG.BK1 — BK10/BK11 collide under that alias in no-LFN contexts, so the true LFN-named BK10 is only reachable from an LFN-aware context). Profile 5's wired bring-up failed: E100PKT.COM did not install at 0x60 and DHCP/mTCP reported "Could not setup packet driver … 0x60". Files and config verified healthy from profile 1: E100PKT.COM (4,872 B) and DHCP.EXE present in C:\STACK; MTCP.CFG has PACKETINT 0x60 and a lease written by a successful DHCP run at 00:46 the same day.
- A second attempt restored 5?STACKS=64,512 (removed in that day's boot review) as a one-variable test: the wired bring-up failed identically. STACKS is acquitted as the sole cause; E100PKT's own install output on a watched boot is the next evidence needed.
- Machine state at park: CONFIG.SYS = 950 B candidate dca1ae5d… (MENUDEFAULT=5, 5?STACKS restored). Restore the verified as-found bytes (933 B, 8e1220f7…, held in the on-machine backup) before the next session's work — or the owner boots option 1 manually, after which the restore can be done over AGENTD.
- Owner's direction for the follow-up: spin up a NEW boot-menu option for Wi-Fi-based test-agent work rather than fighting the wired profile. Design constraint: a C4 standalone-contrast profile cannot ride the integrated core's Wi-Fi (the resident core would already own the bridge); a Wi-Fi AGENTD profile serves general test work, and C4.12 still needs a working non-CardBus network path.

## C4.12 option-6 build and the NETINIT hang (2026-12-01 late evening)

- Boot option 6 built at the owner's order ("Ferric-wired": JEMMEX + core + NETINIT Ethernet backend + AGENTD, no Wi-Fi), additive with on-machine rollback copies C:\CONFIG.P6B / C:\AUTOEXEC.P6B. Resting CONFIG.SYS is now 1,090 B sha256 279a09c2… (MENUDEFAULT=1; the MENUDEFAULT=6 variant is edb6d326…); AUTOEXEC.BAT sha256 2abcb3da… after the FERRIC6 repoint below.
- Coordinator adapter accepts profile 6 alongside 5 (validate_boot_profile; CONFIG.SYS provenance now accepts the resting and MENUDEFAULT=6 hashes; the campaign-era pin was retired by the day's boot review). All offline suites green; committed in dynabook-agentd as aa0f91e, deliberately UNPUSHED — pushing fires the workflow, and the machine cannot currently complete a run.
- Three profile-6 boots, all identical in C:\P6BOOT.LOG: JLOAD returned, NETINIT entered, never returned (no OK, no FAILED). First boot used the IRQ-instrumented root core (f3e69f75…); later boots used FERRIC6.JLM, a byte-copy of the 11-25 root build (622b6e73…, ex C:\FERRIC.BK1) — same hang. The IRQ instrumentation is ACQUITTED; NETINIT's 82550 bring-up is the hang. Option 4's freeze the same evening was almost certainly the same NETINIT step.
- Owner reports the PXE EEPROM error at POST cleared after a cold restart with a battery pull, while options 5 (E100PKT) and 6 (NETINIT) still fail. Post-pull probes under profile 1: the integrated driver still reports stage 6, link up, correct MAC from EEPROM; but PCIEVID's cold re-read of 00:0A.00 still shows status 0x8290 (Detected Parity Error bit set vs baseline 0x0290) and BAR0/BAR2 reading D7EFE000/97EC0000 vs baseline F7EFE000/F7EC0000 — config reads of this one device return dropped high bits while every other device reads clean. Working theory: the 82550's config/EEPROM interface is marginal or state-dependent, which fits PXE refusing intermittently, E100PKT refusing, and NETINIT's bring-up waiting forever. Decisive next evidence: an EEPROM dump + 0xBABA sum (no on-machine tool prints the checksum verdict yet) and a config re-read with the device idle in a non-Ferric profile.
- C4.12's run is parked on the Ethernet diagnosis, not on the adapter or the profile. Machine left in profile 1, AGENTD up, CONFIG.SYS resting.

## EEDUMP results (2026-12-01 night, owner-approved plan)

- EEDUMP.COM built (crates/gate1-svc/asm/eedump.asm, stage-i c528d9b; 896 B, sha256 0b72f9e6…): mirrors ee_read_mac's widths [6,8,7] and Microwire sequence; QEMU smoke validates (width 6, sum=BABA, MAC correct).
- Run as an AGENTD EXEC child under profile 1: every word doubled at width 6, quadrupled at widths 8/7, sums wrong — a sampling artifact of bit-banging through the resident core's V86 sandbox. Inconclusive as a contents verdict.
- Run standalone under option 3 (device idle, no Ferric): all words FFFF at every width — the EEPROM interface does not respond without the driver's own initialization sequence. Standalone port-banging cannot get the verdict on this hardware in either available context.
- PCIEVID under option 3 (idle) reads 00:0A.00 IDENTICALLY to the live profile-1 read: status 0x8290 (Detected Parity Error set vs baseline 0x0290), BAR0 D7EFE000, BAR2 97EC0000 (baseline F7EFE000/F7EC0000). Not driver contention — config cycles to this device persistently return the parity bit and altered BAR high bits. (BAR assignment itself is BIOS state; the DPE bit is the hard signal.)
- Circumstantial case that EEPROM contents are fine: the resident driver reads the correct MAC from EEPROM every boot, and the PXE error cleared after the owner's battery pull. Still unproven either way: the driver's fallback path returns a plausible MAC with cksum=false, and no tool surfaces the flag.
- Next decisive step (proposed, not yet built): surface the resident core's stored ee_width + ee_cksum verdict through the Ferric diagnostic call (AH=80h) and print it in NTEST; run it via a manual JLOAD of a main-tree core under option 3 so the VSBTEST slot and its core rule are untouched.
- Design note for the diag surfacing (recon 2026-12-01): NetState already stores ee_width (u8) and ee_cksum (bool) — lib.rs:3525, set in gate1_net_probe at 4078. The Ferric diagnostic (AH=80h; handler sites lib.rs:3237 and 4853) already returns stage/io/cx/dx and NTEST already stashes all four. The change is therefore small: pack width+cksum into a spare field of the diagnostic reply (check what CX/DX carry at both sites first) and print two tokens in ntest.asm. No state or probe changes needed.

## EEPROM verdict by evidence (2026-12-01 night, later)

- The AH=80h diagnostic in main's lib.rs already packs ee_width (CX bits 10-12) and ee_cksum (bit 13); NTEST now decodes and prints them (stage-i commit after c528d9b; QEMU smoke: width=6 cksum=1, PASS).
- On the DynaBook under profile 1 the new NTEST prints width=0 cksum=0, stable across runs, while stage/io/irq/link/macsrc decode correctly. width=0 is impossible from ee_read_mac when macsrc=1 (the Some arm always stores a real width), so the VSBTEST-slot audio-line core simply does not populate those diagnostic bits. The main-tree path to the verdict is also closed in practice: it needs NETINIT, which hangs on this machine.
- The contents question is nevertheless settled by the owner's battery-pull observation: pulling the battery changed no stored bits, yet PXE went from refusing the NIC to accepting it. A corrupt checksum cannot heal without a rewrite; a marginal read path can. EEPROM contents are therefore treated as VALID; the fault lives in the config/read path state (consistent with the persistent Detected Parity Error bit and altered BAR reads on 00:0A.00). No EEPROM rewrite is warranted.
- Open problem, restated: NETINIT's bring-up hangs on this hardware with both main-lineage cores tried; E100PKT refuses; the integrated MMIO path works. Candidate next angles when resumed: BIOS defaults reset (firmware config variance already observed in the M1644 0x58 shadow bits), and a watched NETINIT run with the audio-line core (the one core lineage never tried with NETINIT, since profile 1 REMs it).

## BIOS update attempt (2026-12-01 night)

- The owner obtained Toshiba Flash BIOS 1.70 for Portege 2000 (32000v17.exe; package verified structurally genuine; BIOFC73T.COM + CHGBIOSA 4.29). His ROM reports "2000M v1.20" (SS 2000M, BIOS dated 07/25/2002, EC38).
- Ran it via a GRUB4DOS 0.4.5c emulated-floppy boot of the Toshiba install diskette image (1353D17.IMA) from the clean option-0 prompt — the boot path worked end to end. CHGBIOSA's platform check REFUSED: "The new BIOS file is not for this machine! BIOS ROM: 2000M v1.20 / BIOS File: 2000 V1.70". Nothing was written; machine unharmed.
- Conclusion: Toshiba enforces 2000M (Japanese model) vs 2000 (Portege) as distinct model IDs despite the shared platform; the Portege package is not applicable. Force/patch is not advised (JIS keyboard tables live in this layer; the 1.70 changelog — Targus USB keyboard, HDD password message — has no LAN relevance anyway). A genuine 2000M package would come from Toshiba Japan's archive (Wayback dig; not found in a quick search). The CMOS-defaults experiment remains available free via TSETUP load-defaults.
- Staged on the machine, harmless leftovers: C:\32000V17\ (CHGBIOSA + image), C:\GRUB.EXE, C:\1353D17.IMA, C:\MENU.LST.
- Machine identity from the underside label (owner's photo, 2026-12-01): DynaBook SS 2000M DS75P/2, model no. PP20M75P2F3Q (P750 12TX 256M 20 L: Pentium III-M 750, 12.1in XGA, 256 MB, 20 GB), serial 99914279, DC 15 V 3.0 A, Made in Japan. First hunts for a 2000M BIOS package (web search + Wayback CDX on "pp20m") found nothing; Toshiba Japan indexed downloads by document ID, not model string.
- 2000M BIOS hunt (background dig, 2026-12-02): NEGATIVE. The dynabook.com assistpc download tree was enumerated in full (1,867 modify/ URLs; 7,674 served files in the makeula corpus) — the SS 2000M's XP drivers are present, but no BIOS file for the model in any version; CDX filter for "2000M" across the whole download prefix returns zero. archive.org and EN/JP web searches likewise empty. Likely Toshiba Japan never published a post-1.20 BIOS for the SS 2000M publicly. One unrecoverable lead: modify/fdss/ss2000fd.exe existed (referenced by an archived EULA) but the binary has no Wayback capture and is 404 live; its index snapshot is web.archive.org/web/20021003005004/http://dynabook.com/assistpc/download/modify/fdss/index_j.htm.

## Gate D offline evidence follow-up

- {completed} PR #18 review follow-up: synthetic regressions cover a selected WC PAT slot and the deliberate refusal of physical WC with PAT UC. Decoder and driver behavior are unchanged.
- {completed} Drafted the [shutdown evidence contract](docs/cardbus-dma-shutdown.md) and added host-only cases for unproven drain before start and after child mastering clears. Luna's combined review of #14 and #15 recorded 307 passing host tests.
- {completed} Shared ATH5K engine now checks the Q0 pending count, refuses unexpected sibling queue activity and keeps the TX pointer on unproven idle. A pending frame also blocks the transport from rewriting the DMA buffer. Host simulation only; standalone and legacy callers of the shared helper are affected, but separate legacy teardown code is not qualified by this change.
- {open} Source review, target build and QEMU CI for this slice. Then find a revision-specific witness for endpoint-to-host write completion; no qualified witness yet.
- The resident DMA gate, profile 8, coordinator and DynaBook were not changed.
