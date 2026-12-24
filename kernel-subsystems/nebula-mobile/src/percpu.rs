//! Per-core data, and the mapping from logical CPU numbers to hardware affinity values.

use crate::error::{KernelError, Result};
use crate::sched::MAX_CPUS;

/// One `T` for every logical CPU.
pub struct PerCpu<T>([T; MAX_CPUS]);

impl<T> PerCpu<T> {
    pub const fn new(values: [T; MAX_CPUS]) -> Self {
        PerCpu(values)
    }
    pub fn get(&self, cpu: usize) -> Result<&T> {
        self.0.get(cpu).ok_or(KernelError::InvalidArgument)
    }
    pub fn get_mut(&mut self, cpu: usize) -> Result<&mut T> {
        self.0.get_mut(cpu).ok_or(KernelError::InvalidArgument)
    }
}

/// Logical CPU 0 is always the boot core; the others are numbered in device-tree order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuMap {
    ids: [u64; MAX_CPUS],
    count: usize,
}

impl CpuMap {
    /// `boot` is the boot core's MPIDR affinity, `all` the values from the device tree.
    /// Cores beyond `MAX_CPUS` are left off.
    pub fn new(boot: u64, all: &[u64]) -> Self {
        let mut ids = [0; MAX_CPUS];
        ids[0] = boot;
        let mut count = 1;
        for &id in all {
            if count < MAX_CPUS && !ids[..count].contains(&id) {
                ids[count] = id;
                count += 1;
            }
        }
        CpuMap { ids, count }
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn hardware_id(&self, cpu: usize) -> Result<u64> {
        self.ids[..self.count]
            .get(cpu)
            .copied()
            .ok_or(KernelError::InvalidArgument)
    }
}
