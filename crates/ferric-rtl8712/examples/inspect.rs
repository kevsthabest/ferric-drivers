//! Host-side inspection of saved USB descriptors or a local firmware file.
use ferric_rtl8712::{firmware, rx, survey, usb};
use std::{
    env,
    fs::File,
    io::{self, Read},
    process::ExitCode,
};

fn read(path: &str, max: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((max + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds format limit",
        ));
    }
    Ok(bytes)
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [mode, speed, device, config] if mode == "usb" => {
            let speed = match speed.as_str() {
                "full" => usb::Speed::Full,
                "high" => usb::Speed::High,
        _ => return Err("USB speed must be full or high".into()),
            };
            let d = read(device, 18).map_err(|e| e.to_string())?;
            let c = read(config, u16::MAX.into()).map_err(|e| e.to_string())?;
            let device = usb::Device::parse(&d).map_err(|e| format!("device: {e:?}"))?;
            let cfg = usb::Configuration::parse(&c, speed).map_err(|e| format!("configuration: {e:?}"))?;
            println!("07d1:3300 release {:04x}, {:?}, configuration {}, interface {}, subclass {:02x}, protocol {:02x}",
                device.release_bcd, cfg.speed, cfg.value, cfg.interface, cfg.subclass, cfg.protocol);
            for e in cfg.endpoints() {
                println!("endpoint {:02x} bulk max-packet {}", e.address, e.max_packet);
            }
            println!("Parsed layout only; not authorization to bind.");
        }
        [mode, path] if mode == "firmware" => {
            let b = read(path, firmware::MAX_IMAGE).map_err(|e| e.to_string())?;
            let image = firmware::parse(&b).map_err(|e| format!("firmware: {e:?}"))?;
            println!("{} bytes; version {:04x}; private {}, IMEM {}, SRAM {}, trailing DMEM {}",
                b.len(), image.version, image.private.len(), image.imem.len(), image.sram.len(), image.dmem.len());
            println!("Container structure only; verify the pinned SHA-256 separately.");
        }
        [mode, first, paths @ ..] if matches!(mode.as_str(), "survey" | "survey-usb") && !paths.is_empty() => {
            let seq = first.parse::<u8>().map_err(|_| "expected decimal C2H sequence")?;
            let mut capture = survey::Collector::new(seq).map_err(|e| format!("survey: {e:?}"))?;
            let raw_usb = mode == "survey-usb";
            for path in paths {
                let limit = if raw_usb { rx::MAX_USB_RX_BYTES } else { 65_536 };
                let b = read(path, limit).map_err(|e| e.to_string())?;
                if raw_usb {
                    capture.push_usb(&b).map_err(|e| format!("USB survey: {e:?}"))?;
                } else {
                    capture.push_area(&b).map_err(|e| format!("survey: {e:?}"))?;
                }
            }
            let stats = capture.finish().map_err(|e| format!("survey: {e:?}"))?;
            println!("observed={} firmware_reported={} infrastructure={} channel_mask={:#06x} count_match={}",
                stats.observed_networks, stats.reported_networks, stats.infrastructure,
                stats.channels, u32::try_from(stats.observed_networks).ok() == Some(stats.reported_networks));
            println!("Decoded firmware events only; no device or RF validation.");
        }
        _ => return Err("usage: inspect usb <full|high> <device.bin> <config.bin> | inspect firmware <blob.bin> | inspect survey <first-sequence> <c2h.bin> [more-c2h.bin ...] | inspect survey-usb <first-sequence> <transfer.bin> [more-transfer.bin ...]".into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("inspect: {error}");
            ExitCode::FAILURE
        }
    }
}
