//! Nebula Mobile core: hardware-independent kernel logic. Host-testable.
#![cfg_attr(not(test), no_std)]

pub mod drivers;
pub mod elf;
pub mod error;
pub mod fbcon;
pub mod fdt;
pub mod font;
pub mod frame;
pub mod fs;
pub mod layout;
pub mod percpu;
pub mod pt;
pub mod pt32;
pub mod sched;
pub mod sync;
pub mod uaccess;
pub mod uart;
