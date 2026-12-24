//! Multi-core synchronisation. These rely on exclusive-access instructions, which on Arm
//! need cacheable memory: do not take them before the MMU is on.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// First-come, first-served spinlock without data.
pub struct RawSpinLock {
    next: AtomicU32,
    serving: AtomicU32,
}

impl RawSpinLock {
    pub const fn new() -> Self {
        RawSpinLock {
            next: AtomicU32::new(0),
            serving: AtomicU32::new(0),
        }
    }

    pub fn lock(&self) {
        let ticket = self.next.fetch_add(1, Ordering::Relaxed);
        while self.serving.load(Ordering::Acquire) != ticket {
            core::hint::spin_loop();
        }
    }

    /// Release the lock. Only the current holder may call this.
    pub fn unlock(&self) {
        let next = self.serving.load(Ordering::Relaxed).wrapping_add(1);
        self.serving.store(next, Ordering::Release);
    }

    pub fn try_lock(&self) -> bool {
        let now = self.serving.load(Ordering::Relaxed);
        self.next
            .compare_exchange(
                now,
                now.wrapping_add(1),
                Ordering::Acquire,
                Ordering::Relaxed,
            )
            .is_ok()
    }
}

impl Default for RawSpinLock {
    fn default() -> Self {
        Self::new()
    }
}

/// A spinlock owning its data. It does not mask interrupts: if an interrupt handler also
/// takes the lock, mask interrupts around the critical section.
pub struct SpinLock<T> {
    raw: RawSpinLock,
    data: UnsafeCell<T>,
}

// SAFETY: the lock gives one thread at a time exclusive access to the data.
unsafe impl<T: Send> Sync for SpinLock<T> {}
// SAFETY: moving the lock moves the data.
unsafe impl<T: Send> Send for SpinLock<T> {}

pub struct SpinGuard<'a, T>(&'a SpinLock<T>);

impl<T> SpinLock<T> {
    pub const fn new(data: T) -> Self {
        SpinLock {
            raw: RawSpinLock::new(),
            data: UnsafeCell::new(data),
        }
    }
    pub fn lock(&self) -> SpinGuard<'_, T> {
        self.raw.lock();
        SpinGuard(self)
    }
    pub fn try_lock(&self) -> Option<SpinGuard<'_, T>> {
        self.raw.try_lock().then(|| SpinGuard(self))
    }
}

impl<T> Deref for SpinGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: the guard proves the lock is held.
        unsafe { &*self.0.data.get() }
    }
}
impl<T> DerefMut for SpinGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves the lock is held, and is borrowed mutably.
        unsafe { &mut *self.0.data.get() }
    }
}
impl<T> Drop for SpinGuard<'_, T> {
    fn drop(&mut self) {
        self.0.raw.unlock();
    }
}

/// How a [`Mutex`] waiter gives up the CPU. In the kernel this sleeps for a tick, so a
/// lower-priority holder can run.
pub trait Relax {
    fn relax();
}

/// A lock that yields to the scheduler while contended. For thread context only, never
/// for interrupt or trap handlers.
pub struct Mutex<T, R: Relax> {
    held: AtomicBool,
    data: UnsafeCell<T>,
    _relax: core::marker::PhantomData<fn() -> R>,
}

// SAFETY: as for SpinLock.
unsafe impl<T: Send, R: Relax> Sync for Mutex<T, R> {}
// SAFETY: as for SpinLock.
unsafe impl<T: Send, R: Relax> Send for Mutex<T, R> {}

pub struct MutexGuard<'a, T, R: Relax>(&'a Mutex<T, R>);

impl<T, R: Relax> Mutex<T, R> {
    pub const fn new(data: T) -> Self {
        Mutex {
            held: AtomicBool::new(false),
            data: UnsafeCell::new(data),
            _relax: core::marker::PhantomData,
        }
    }
    pub fn try_lock(&self) -> Option<MutexGuard<'_, T, R>> {
        self.held
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
            .then(|| MutexGuard(self))
    }
    pub fn lock(&self) -> MutexGuard<'_, T, R> {
        loop {
            if let Some(g) = self.try_lock() {
                return g;
            }
            R::relax();
        }
    }
}

impl<T, R: Relax> Deref for MutexGuard<'_, T, R> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: the guard proves the mutex is held.
        unsafe { &*self.0.data.get() }
    }
}
impl<T, R: Relax> DerefMut for MutexGuard<'_, T, R> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: the guard proves the mutex is held, and is borrowed mutably.
        unsafe { &mut *self.0.data.get() }
    }
}
impl<T, R: Relax> Drop for MutexGuard<'_, T, R> {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
    }
}
