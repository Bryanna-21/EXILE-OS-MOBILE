//! Device drivers. Each is written against a small bus trait ([`bus`]), so it can be moved
//! to a particular SoC by implementing that trait, and tested on a host against a model.

pub mod bus;
pub mod net;
pub mod power;
pub mod ring;
pub mod storage;
pub mod touch;
