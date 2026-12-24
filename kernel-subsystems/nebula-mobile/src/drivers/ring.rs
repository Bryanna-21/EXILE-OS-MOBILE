//! Fixed-capacity event queue. When full, the oldest entry is discarded, so the newest
//! state (in particular a finger lifting) is never the one lost.
//!
//! Share it between an interrupt handler and a thread behind a lock with IRQs masked.

pub struct Ring<T: Copy, const N: usize> {
    items: [Option<T>; N],
    head: usize,
    len: usize,
    dropped: u32,
}

impl<T: Copy, const N: usize> Ring<T, N> {
    pub const fn new() -> Self {
        assert!(N > 0);
        Ring {
            items: [None; N],
            head: 0,
            len: 0,
            dropped: 0,
        }
    }
    pub fn push(&mut self, item: T) {
        if self.len == N {
            self.head = (self.head + 1) % N;
            self.len -= 1;
            self.dropped = self.dropped.saturating_add(1);
        }
        self.items[(self.head + self.len) % N] = Some(item);
        self.len += 1;
    }
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let item = self.items[self.head].take();
        self.head = (self.head + 1) % N;
        self.len -= 1;
        item
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Entries discarded because the reader fell behind.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }
}

impl<T: Copy, const N: usize> Default for Ring<T, N> {
    fn default() -> Self {
        Self::new()
    }
}
