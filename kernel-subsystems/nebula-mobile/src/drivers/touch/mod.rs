//! Capacitive touch. A controller reports the contacts present now; [`Tracker`] turns
//! successive reports into down, move and up events in an [`InputQueue`].
//!
//! Call `service` when the controller's interrupt line fires. Routing that line (a SoC
//! GPIO) is board-specific and not provided.

pub mod focaltech;
pub mod goodix;

use super::ring::Ring;
use crate::error::Result;

pub const MAX_CONTACTS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contact {
    pub id: u8,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Down,
    Move,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputEvent {
    pub phase: TouchPhase,
    pub contact: Contact,
}

pub type InputQueue = Ring<InputEvent, 64>;

pub trait TouchController {
    /// Check that the expected chip answers.
    fn probe(&mut self) -> Result<()>;
    /// Read the current report and queue what changed. Returns the number of events.
    fn service(&mut self, queue: &mut InputQueue) -> Result<usize>;
}

#[derive(Default)]
pub struct Tracker {
    down: [Option<Contact>; MAX_CONTACTS],
}

impl Tracker {
    pub const fn new() -> Self {
        Tracker {
            down: [None; MAX_CONTACTS],
        }
    }

    pub fn update(&mut self, now: &[Contact], queue: &mut InputQueue) -> usize {
        let mut events = 0;
        let mut emit = |phase, contact| {
            queue.push(InputEvent { phase, contact });
            events += 1;
        };
        for slot in self.down.iter_mut() {
            if let Some(old) = *slot
                && !now.iter().any(|c| c.id == old.id)
            {
                emit(TouchPhase::Up, old);
                *slot = None;
            }
        }
        for &c in now {
            if let Some(slot) = self
                .down
                .iter_mut()
                .find(|s| s.is_some_and(|o| o.id == c.id))
            {
                if *slot != Some(c) {
                    emit(TouchPhase::Move, c);
                    *slot = Some(c);
                }
            } else if let Some(slot) = self.down.iter_mut().find(|s| s.is_none()) {
                *slot = Some(c);
                emit(TouchPhase::Down, c);
            }
        }
        events
    }
}
