// SPDX-License-Identifier: GPL-2.0-only
//! Bounded report handoff for the standalone DOS mouse.
pub struct Reports {
    queue: [u32; 16],
    head: usize,
    len: usize,
}

impl Default for Reports {
    fn default() -> Self { Self::new() }
}

impl Reports {
    pub const fn new() -> Self { Self { queue: [0; 16], head: 0, len: 0 } }

    pub fn feed(&mut self, sample: u32) {
        if self.len == self.queue.len() {
            // Older clients can ignore this queue indefinitely. For a new
            // client preserve order within the retained window and the latest
            // button state, rather than leaving a release stuck forever.
            self.take();
        }
        let slot = (self.head + self.len) & (self.queue.len() - 1);
        self.queue[slot] = sample;
        self.len += 1;
    }

    pub fn take(&mut self) -> u32 {
        if self.len == 0 { return 0; }
        let sample = self.queue[self.head];
        self.head = (self.head + 1) & (self.queue.len() - 1);
        self.len -= 1;
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn press_then_release_before_client_poll_preserves_both() {
        let mut q = Reports::new();
        q.feed(0x0101_0000);
        q.feed(0x0100_0000);
        assert_eq!(q.take(), 0x0101_0000);
        assert_eq!(q.take(), 0x0100_0000);
        assert_eq!(q.take(), 0);
    }
    #[test]
    fn saturation_keeps_latest_release_and_fifo_order() {
        let mut q = Reports::new();
        for i in 0..17 { q.feed(0x0101_0000 | i); }
        q.feed(0x0100_0000);
        for i in 2..17 { assert_eq!(q.take(), 0x0101_0000 | i); }
        assert_eq!(q.take(), 0x0100_0000);
        assert_eq!(q.take(), 0);
    }
}
