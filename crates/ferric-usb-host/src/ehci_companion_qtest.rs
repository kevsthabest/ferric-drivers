// SPDX-License-Identifier: GPL-2.0-only
//! Active route-only proof; all writes terminate at the disposable QTest VM.
//! No native adapter, DOS backend, USB transfer or BAR discovery is involved.

use ferric_ehci::{
    caps::HcsParams,
    regs::{self, op, portsc, usbcmd, usbsts},
    routing::{DeviceSpeed, PortOwner, configflag_safe, decide_owner},
};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    thread,
    time::Duration,
};

const EHCI: u8 = 7;
const OHCI: [u8; 2] = [0, 1];
const EHCI_BAR: u32 = 0xec00_0000;
const OHCI_BAR: [u32; 2] = [0xec00_1000, 0xec00_2000];
const HCCA: [u32; 2] = [0x0200_0000, 0x0200_1000];
const HC_CONTROL: u32 = 0x04;
const HC_INTERRUPT_ENABLE: u32 = 0x10;
const HC_HCCA: u32 = 0x18;
const HC_RH_DESCRIPTOR_A: u32 = 0x48;
const HC_RH_PORT_STATUS: u32 = 0x54;
const HC_OPERATIONAL: u32 = 0x80;
const HC_DISABLE_INTERRUPTS: u32 = 0x14;
// Compare the known profile buffers, not port labels in a monitor.
const HC_CONNECTED: u32 = 1;
const HC_PORT_ENABLE: u32 = 1 << 1;

struct Qemu {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Drop for Qemu {
    fn drop(&mut self) {
        // Power-off is the only teardown contract for the fixture.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Qemu {
    fn start() -> Self {
        let disk = std::env::var("FERRIC_QEMU_ROUTE_DISK")
            .expect("use scripts/test-ehci-companion-qtest.sh to create the disposable disk");
        let mut child = Command::new("qemu-system-i386").args([
            "-machine", "q35,usb=off", "-nodefaults", "-nic", "none", "-m", "64",
            "-display", "none", "-monitor", "none", "-serial", "none", "-S",
            "-device", "ich9-usb-ehci1,id=ehci,addr=05.7,multifunction=on",
            "-device", "pci-ohci,id=c0,addr=05.0,multifunction=on,masterbus=ehci.0,firstport=0,num-ports=3",
            "-device", "pci-ohci,id=c1,addr=05.1,multifunction=on,masterbus=ehci.0,firstport=3,num-ports=3",
            "-device", "usb-mouse,bus=ehci.0,port=2,usb_version=1",
            "-device", "usb-mouse,bus=ehci.0,port=5,usb_version=1",
            "-drive", &format!("file={disk},format=raw,if=none,readonly=on,id=stick"),
            "-device", "usb-storage,bus=ehci.0,port=1,drive=stick",
            "-qtest", "stdio", "-qtest-log", "/dev/null",
        ]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, input, output }
    }

    fn request(&mut self, command: &str) -> u32 {
        writeln!(self.input, "{command}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let mut fields = line.split_whitespace();
        assert_eq!(fields.next(), Some("OK"), "{command} -> {line:?}");
        fields.next().map_or(0, |v| u32::from_str_radix(v.trim_start_matches("0x"), 16).unwrap())
    }
    fn select(&mut self, func: u8, offset: u8) {
        let a = 0x8000_2800 | (u32::from(func) << 8) | u32::from(offset);
        self.request(&format!("outl 0xcf8 {a:#x}"));
    }
    fn pci(&mut self, func: u8, offset: u8) -> u32 {
        self.select(func,offset);
        self.request("inl 0xcfc")
    }
    fn command(&mut self, func: u8, cmd: u16) {
        self.select(func, 4);
        self.request(&format!("outw 0xcfc {cmd:#x}"));
        assert_eq!(self.pci(func, 4) as u16, cmd);
    }
    fn map(&mut self, func: u8, bar: u32, id: u32, class_rev: u32) {
        assert_eq!(self.pci(func, 0), id);
        assert_eq!(self.pci(func, 8), class_rev);
        assert_eq!(self.pci(func, 0x10), 0);
        assert_eq!(self.pci(func, 4) as u16, 0);
        self.select(func, 0x10);
        self.request(&format!("outl 0xcfc {bar:#x}"));
        assert_eq!(self.pci(func, 0x10), bar);
        self.command(func, 2);
    }
    fn read(&mut self, address: u32) -> u32 {
        self.request(&format!("readl {address:#x}"))
    }
    fn write(&mut self, address: u32, value: u32) {
        self.request(&format!("writel {address:#x} {value:#x}"));
    }
}

// Fixed invoked only with the known QEMU parentbus/firstport layout; the
// emulator's port-route array is zero. That is not a native topology witness.
struct Fixture {
    vm: Qemu,
    op: u32,
    params: HcsParams,
}
impl Fixture {
    fn start() -> Self {
        let mut vm = Qemu::start();
        vm.map(EHCI, EHCI_BAR, 0x293a_8086, 0x0c03_2003);
        for c in 0..OHCI.len() {
            vm.map(OHCI[c], OHCI_BAR[c], 0x003f_106b, 0x0c03_1000);
            assert_eq!(vm.read(OHCI_BAR[c]), 0x10);
            assert_eq!(vm.read(OHCI_BAR[c] + HC_RH_DESCRIPTOR_A) & 0xff, 3);
        }
        assert_eq!(vm.read(EHCI_BAR + regs::cap::CAPLENGTH), 0x0100_0020);
        let hcs = vm.read(EHCI_BAR + regs::cap::HCSPARAMS);
        assert_eq!(hcs, 0x0000_2306);
        let op = EHCI_BAR + 0x20;
        let mut f = Self { vm, op, params: HcsParams::from_raw(hcs) };
        assert_eq!(f.vm.read(op + op::CONFIGFLAG), 0);
        assert_eq!(f.vm.read(op + op::USBSTS) & usbsts::HCHALTED, usbsts::HCHALTED);
        assert_eq!(f.vm.read(op + op::USBINTR), 0);
        f
    }

    fn port(&mut self, port: u8) -> u32 {
        self.vm.read(self.op + op::PORTSC + u32::from(port) * 4)
    }
    fn companion_port(&mut self, c: usize, p: u8) -> u32 {
        self.vm.read(OHCI_BAR[c] + HC_RH_PORT_STATUS + u32::from(p) * 4)
    }
    fn start_companion(&mut self, c: usize) {
        let bar = OHCI_BAR[c];
        self.vm.request(&format!("memset {:#x} 0x100 0x0", HCCA[c]));
        self.vm.write(bar + HC_DISABLE_INTERRUPTS, u32::MAX);
        self.vm.write(bar + HC_HCCA, HCCA[c]);
        self.vm.command(OHCI[c], 6);
        // Operative OHCI with a separate HCCA; all transfer lists remain
        // disabled. This proves root-hub readiness, not a HID driver.
        self.vm.write(bar + HC_CONTROL, HC_OPERATIONAL);
        assert!(self.ready(c));
    }
    fn ready(&mut self, c: usize) -> bool {
        let bar = OHCI_BAR[c];
        self.vm.pci(OHCI[c], 0) == 0x003f_106b
            && self.vm.pci(OHCI[c], 0x10) == bar
            && self.vm.pci(OHCI[c], 4) as u16 == 6
            && self.vm.read(bar + HC_CONTROL) == HC_OPERATIONAL
            && self.vm.read(bar + HC_HCCA) == HCCA[c]
            && self.vm.read(bar + HC_INTERRUPT_ENABLE) == 0
    }
    fn claim_routing(&mut self) -> bool {
        let ready = [self.ready(0), self.ready(1)];
        if !configflag_safe(&self.params, &ready) { return false; }
        // Root-port test only: run EHCI without changing PCI mastering
        // or publishing an asynchronous/periodic queue.
        self.vm.write(self.op + op::USBCMD, usbcmd::RUN);
        assert_eq!(self.vm.read(self.op + op::USBSTS) & usbsts::HCHALTED, 0);
        self.vm.write(self.op + op::CONFIGFLAG, regs::CONFIGFLAG_EHCI_ROUTES);
        self.vm.read(self.op + op::CONFIGFLAG) == regs::CONFIGFLAG_EHCI_ROUTES
    }
    fn classify_route(&mut self, port: u8) -> Option<PortOwner> {
        let addr = self.op + op::PORTSC + u32::from(port) * 4;
        let before = self.port(port);
        if before == u32::MAX || before & (portsc::CONNECT | portsc::OWNER) != portsc::CONNECT {
            return None;
        }
        let keep = before & portsc::POWER;
        self.vm.write(addr, keep | portsc::RESET);
        thread::sleep(Duration::from_millis(50));
        self.vm.write(addr, keep);
        let mut after = self.port(port);
        for _ in 0..20 {
            if after & portsc::ENABLED != 0 || after & portsc::CONNECT == 0 { break; }
            thread::sleep(Duration::from_millis(5));
            after = self.port(port);
        }
        if after == u32::MAX || after & portsc::CONNECT == 0 { return None; }
        let speed = if after & portsc::ENABLED != 0 { DeviceSpeed::High } else { DeviceSpeed::FullOrLow };
        let ready = [self.ready(0), self.ready(1)];
        let owner = decide_owner(&self.params, port, speed, &ready);
        if matches!(owner, PortOwner::Companion(_)) {
            self.vm.write(addr, keep | portsc::OWNER);
            assert_eq!(self.port(port) & (portsc::CONNECT | portsc::OWNER), portsc::OWNER);
        }
        Some(owner)
    }
}

#[test]
#[ignore = "requires QEMU; run scripts/test-ehci-companion-qtest.sh"]
fn real_ports_split_between_ehci_and_two_live_ohci_companions() {
    let mut f = Fixture::start();
    assert_eq!(f.companion_port(0, 1) & HC_CONNECTED, 1);
    assert_eq!(f.companion_port(1, 1) & HC_CONNECTED, 1);
    assert!(!f.claim_routing());
    f.start_companion(0);
    assert!(!f.claim_routing());
    assert_eq!(f.vm.read(f.op + op::CONFIGFLAG), 0);
    assert_eq!(f.vm.read(f.op + op::USBSTS) & usbsts::HCHALTED, usbsts::HCHALTED);

    f.start_companion(1);
    assert!(f.claim_routing());
    assert_eq!(f.companion_port(0, 1) & HC_CONNECTED, 0);
    assert_eq!(f.companion_port(1, 1) & HC_CONNECTED, 0);
    assert_eq!(f.classify_route(0), Some(PortOwner::Ehci));
    assert_eq!(f.port(0) & (portsc::CONNECT | portsc::ENABLED | portsc::OWNER),
        portsc::CONNECT | portsc::ENABLED);

    for (ehci_port, c) in [(1, 0), (4, 1)] {
        assert_eq!(f.classify_route(ehci_port), Some(PortOwner::Companion(c as u8)));
        assert_eq!(f.companion_port(c, 1) & HC_CONNECTED, 1);
        // Verify the arrival is visible to—and controlled from—the
        // selected companion root hub, not just a PORTSC OWNER latch.
        f.vm.write(OHCI_BAR[c] + HC_RH_PORT_STATUS + 4, 0x10);
        assert_eq!(f.companion_port(c, 1) & (HC_CONNECTED | HC_PORT_ENABLE), 3);
    }
    assert_eq!(f.vm.pci(EHCI, 4) as u16, 2); // no EHCI DMA
    assert_eq!(f.vm.read(f.op + op::ASYNCLISTADDR), 0);
    assert_eq!(f.vm.read(f.op + op::PERIODICLISTBASE), 0);
    eprintln!("Shared ICH9 route: 480 Mb/s port 1 EHCI, FS port 2 OHCI .0, FS port 5 OHCI .1; blocked until both operational");
}

#[test]
#[ignore = "requires QEMU; run scripts/test-ehci-companion-qtest.sh"]
fn rejects_handoff_to_a_companion_with_stale_readiness() {
    let mut f = Fixture::start();
    f.start_companion(0);
    f.start_companion(1);
    assert!(f.claim_routing());
    // Inject loss of readiness after CONFIGFLAG was enabled; the
    // decision at the individual port must not use stale readiness.
    f.vm.write(OHCI_BAR[1] + HC_CONTROL, 0xc0);
    assert_eq!(f.classify_route(4), Some(PortOwner::Stranded));
    assert_eq!(f.port(4) & (portsc::CONNECT | portsc::ENABLED | portsc::OWNER), portsc::CONNECT);
    assert_eq!(f.companion_port(1, 1) & HC_CONNECTED, 0);
    eprintln!("Shared ICH9 refused FS handoff when companion .1 suspended after CONFIGFLAG");
}
