//! Isolated VM fixture. This synthetic producer has no hardware backend.
#![no_std]

use ath5k_dma_fixture::foreground::{ACK_SIZE, Acked, Mailbox};
use ath5k_dma_fixture::transfer::{Checkpoint, Fault, Stage};
use core::{cell::UnsafeCell, ptr, slice};

const BOOT: [u8; 16] = [1; 16];
const RUN: [u8; 16] = [2; 16];
const MAP: [u8; 32] = [4; 32];
const STAGES: [Stage; 10] = [
    Stage::Authorized,
    Stage::MasteringVerified,
    Stage::BeforeArmRx,
    Stage::RxArmed,
    Stage::BeforeTx,
    Stage::TxSubmitted,
    Stage::TxCompleted,
    Stage::RxCompleted,
    Stage::BeforeStop,
    Stage::StopObservedPendingRecovery,
];

struct Run {
    mailbox: Mailbox,
    start_tick: u32,
    index: usize,
}

struct Resident(UnsafeCell<Option<Run>>);
// Dispatch is serialized with interrupts masked in the single-CPU VM.
unsafe impl Sync for Resident {}
static RUN_STATE: Resident = Resident(UnsafeCell::new(None));

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// # Safety
/// Serialized private Jemm dispatch only. For ops 1 and 2, the stub has
/// verified that the entire 80-byte conventional memory buffer lies in
/// the supplied segment and low-memory window for this trusted VM client.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn qfg_dispatch(op: u32, buf: *mut u8, tick: u32) -> u32 {
    let storage = unsafe { &mut *RUN_STATE.0.get() };
    if storage.is_none() {
        let Ok(mailbox) = Mailbox::new(BOOT, RUN, MAP) else {
            return 2;
        };
        *storage = Some(Run {
            mailbox,
            start_tick: tick,
            index: 0,
        });
    }
    let Some(run) = storage.as_mut() else {
        return 2;
    };
    let Some(now) = tick.checked_sub(run.start_tick) else {
        run.mailbox.abort();
        return 3;
    };
    let result = match op {
        1 => {
            let Some(&stage) = STAGES.get(run.index) else {
                return 2;
            };
            let record = Checkpoint {
                stage,
                elapsed_ticks: now,
                boot: BOOT,
                run: RUN,
                map: MAP,
            };
            run.mailbox.offer(record, now).map(|wire| {
                unsafe { ptr::copy_nonoverlapping(wire.as_ptr(), buf, wire.len()) };
                0
            })
        }
        2 => {
            let ack = unsafe { slice::from_raw_parts(buf, ACK_SIZE) };
            run.mailbox.acknowledge(ack, now).map(|result| {
                run.index += 1;
                if result == Acked::CompletedPendingRecovery {
                    1
                } else {
                    0
                }
            })
        }
        _ => {
            run.mailbox.abort();
            return 2;
        }
    };
    match result {
        Ok(status) => status,
        Err(Fault::Deadline) => 3,
        Err(_) => 2,
    }
}
