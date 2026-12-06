//! QEMU-only fixture using the real sequencer and an entirely simulated engine.
#![no_std]

use ath5k_dma_fixture::foreground::{ACK_SIZE, Acked};
use ath5k_dma_fixture::transfer::{
    Completion, Engine, Fault, Progress, Received, Resumable, Start, Stop,
};
use ath5k_dma_fixture::{Direction, MapDigest, PAYLOAD_LEN, Session, payload};
use core::{cell::UnsafeCell, mem::MaybeUninit, ptr, slice};

const START: Start = Start {
    boot: [1; 16],
    run: [2; 16],
    token: [3; 16],
    map: [4; 32],
};

// Private dispatch serializes access with interrupts masked in a single-CPU VM.
// The session and fake engine are lent to the sequencer once and never accessed
// through their original storage again. Clock and test counters are independent.
struct Slot<T>(UnsafeCell<T>);
unsafe impl<T: Send> Sync for Slot<T> {}
static SESSION: Slot<MaybeUninit<Session>> = Slot(UnsafeCell::new(MaybeUninit::uninit()));
static ENGINE: Slot<Simulated> = Slot(UnsafeCell::new(Simulated));
static NOW: Slot<u32> = Slot(UnsafeCell::new(0));
static OPERATIONS: Slot<u16> = Slot(UnsafeCell::new(0));

struct Simulated;

impl Simulated {
    fn operation(&mut self, expected_count: u16) -> Result<(), Fault> {
        let count = unsafe { &mut *OPERATIONS.0.get() };
        let observed = *count;
        *count = observed.saturating_add(1);
        if observed != expected_count {
            return Err(Fault::Platform);
        }
        Ok(())
    }
}

impl Engine for Simulated {
    fn elapsed_ticks(&mut self) -> Result<u32, Fault> {
        Ok(unsafe { *NOW.0.get() })
    }
    fn recheck_prepared(&mut self, expected_map: MapDigest) -> Result<(), Fault> {
        if expected_map != START.map {
            return Err(Fault::Platform);
        }
        self.operation(0)
    }
    fn enable_and_verify_mastering(&mut self) -> Result<bool, Fault> {
        self.operation(1)?;
        Ok(true)
    }
    fn arm_one_rx(&mut self) -> Result<(), Fault> {
        self.operation(2)
    }
    fn submit_one_tx(&mut self, bytes: [u8; PAYLOAD_LEN]) -> Result<(), Fault> {
        if bytes != payload(START.run, Direction::DosToPeer) {
            return Err(Fault::Platform);
        }
        self.operation(3)
    }
    fn poll_tx(&mut self) -> Result<Option<Completion>, Fault> {
        let prior = unsafe { *OPERATIONS.0.get() };
        if prior == 4 {
            self.operation(4)?;
            return Ok(None);
        }
        self.operation(5)?;
        Ok(Some(Completion {
            advanced: true,
            frames: 1,
        }))
    }
    fn poll_rx(&mut self) -> Result<Option<Received>, Fault> {
        let prior = unsafe { *OPERATIONS.0.get() };
        if prior == 6 {
            self.operation(6)?;
            return Ok(None);
        }
        self.operation(7)?;
        Ok(Some(Received {
            completion: Completion {
                advanced: true,
                frames: 1,
            },
            bytes: payload(START.run, Direction::PeerToDos),
        }))
    }
    fn stop_retaining(&mut self) -> Result<Stop, Fault> {
        self.operation(8)?;
        Ok(Stop {
            engine_idle: true,
            mastering_off: true,
            guards_intact: true,
            map: START.map,
        })
    }
}

struct Run {
    start_tick: u32,
    sequencer: Resumable<'static, Simulated>,
}

enum State {
    Fresh,
    Running(Run),
    Blocked,
}

static STATE: Slot<State> = Slot(UnsafeCell::new(State::Fresh));

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

/// # Safety
/// Serialized private Jemm dispatch only. For ops 1 and 2, the stub has
/// verified that the entire 80-byte buffer lies in the supplied segment and
/// conventional memory window for this trusted VM client.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn qfg_dispatch(op: u32, buf: *mut u8, tick: u32) -> u32 {
    // VM-only diagnostic; reading the count never starts or advances a run.
    if op == 4 {
        return u32::from(unsafe { *OPERATIONS.0.get() });
    }
    let state = unsafe { &mut *STATE.0.get() };
    if matches!(state, State::Fresh) {
        *state = State::Blocked;
        if op != 1 {
            return 2;
        }
        let Ok(session) = Session::prepared(START.boot, START.run, START.token, START.map) else {
            return 2;
        };
        let session = unsafe { (&mut *SESSION.0.get()).write(session) };
        let engine = unsafe { &mut *ENGINE.0.get() };
        let Ok(sequencer) = Resumable::start(session, engine, START) else {
            return 2;
        };
        *state = State::Running(Run {
            start_tick: tick,
            sequencer,
        });
    }
    let State::Running(run) = state else {
        return 2;
    };
    let Some(now) = tick.checked_sub(run.start_tick) else {
        run.sequencer.abort();
        return 3;
    };
    unsafe { *NOW.0.get() = now };
    let result = match op {
        1 => run.sequencer.step().map(|progress| match progress {
            Progress::Checkpoint(wire) => {
                unsafe { ptr::copy_nonoverlapping(wire.as_ptr(), buf, wire.len()) };
                0
            }
            Progress::PollAgain => 4,
        }),
        2 => {
            let ack = unsafe { slice::from_raw_parts(buf, ACK_SIZE) };
            run.sequencer
                .acknowledge(ack, now)
                .map(|result| match result {
                    Acked::Continue => 0,
                    Acked::CompletedPendingRecovery => 1,
                })
        }
        _ => {
            run.sequencer.abort();
            return 2;
        }
    };
    match result {
        Ok(status) => status,
        Err(Fault::Deadline) => 3,
        Err(_) => 2,
    }
}
