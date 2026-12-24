//! Multi-core scheduler, locks and per-CPU types.
use nebula_core::percpu::{CpuMap, PerCpu};
use nebula_core::sched::{MAX_CPUS, MAX_THREADS, Scheduler, State};
use nebula_core::sync::{Mutex, RawSpinLock, Relax, SpinLock};

#[test]
fn two_cpus_never_run_the_same_thread() {
    let mut s = Scheduler::new();
    let ids: Vec<_> = (0..3).map(|i| s.spawn(i + 100, 5).unwrap()).collect();
    for round in 0..50 {
        let cpu = round % MAX_CPUS;
        s.switch(cpu, 0);
        let running: Vec<_> = (0..MAX_CPUS).map(|c| s.current(c)).collect();
        for (i, a) in running.iter().enumerate() {
            assert!(!running[i + 1..].contains(a), "round {round}: {running:?}");
        }
    }
    assert!(ids.iter().all(|&i| s.threads[i].ran_ticks == 0));
}

#[test]
fn affinity_is_honoured_and_idle_is_per_cpu() {
    let mut s = Scheduler::new();
    let only2 = s.spawn_on(1, 5, 1 << 2).unwrap();
    for cpu in [0, 1, 3] {
        s.switch(cpu, 0);
        assert_eq!(s.current(cpu), cpu, "nothing eligible: own idle thread");
    }
    s.switch(2, 0);
    assert_eq!(s.current(2), only2);
    assert!(s.spawn_on(1, 5, 0).is_none());
}

#[test]
fn a_running_thread_is_not_stolen_and_migrates_after_switch() {
    let mut s = Scheduler::new();
    let t = s.spawn(7, 5).unwrap();
    s.switch(0, 0);
    s.switch(1, 0);
    assert_eq!((s.current(0), s.current(1)), (t, 1));
    s.sleep_current(0, 1);
    s.switch(0, 0x55);
    s.tick(0);
    assert_eq!(s.switch(1, 0), 0x55);
    assert_eq!(s.current(1), t);
}

#[test]
fn only_cpu_zero_advances_the_clock() {
    let mut s = Scheduler::new();
    for cpu in 0..MAX_CPUS {
        s.tick(cpu);
    }
    assert_eq!(s.now, 1);
    assert_eq!(s.threads[3].ran_ticks, 1);
    assert_eq!(s.threads[3].state, State::Running);
    let n = std::iter::from_fn(|| s.spawn(1, 1)).count();
    assert_eq!(n, MAX_THREADS - MAX_CPUS);
}

#[test]
fn spinlock_excludes_real_threads() {
    let lock = SpinLock::new((0u64, 0u64));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..2000 {
                    let mut g = lock.lock();
                    assert_eq!(g.0, g.1);
                    g.0 += 1;
                    std::hint::black_box(&mut *g);
                    g.1 += 1;
                }
            });
        }
    });
    assert_eq!(*lock.lock(), (8000, 8000));
}

#[test]
fn try_lock_reports_contention() {
    let raw = RawSpinLock::new();
    assert!(raw.try_lock());
    assert!(!raw.try_lock());
    raw.unlock();
    assert!(raw.try_lock());
}

struct Yield;
impl Relax for Yield {
    fn relax() {
        std::thread::yield_now();
    }
}

#[test]
fn mutex_excludes_real_threads() {
    let m: Mutex<u64, Yield> = Mutex::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| (0..2000).for_each(|_| *m.lock() += 1));
        }
    });
    let held = m.lock();
    assert_eq!(*held, 8000);
    assert!(m.try_lock().is_none());
}

#[test]
fn cpu_map_puts_the_boot_core_first_and_bounds_the_rest() {
    let m = CpuMap::new(0x100, &[0, 0x100, 0x101, 1, 2, 3]);
    assert_eq!(m.count(), MAX_CPUS);
    assert_eq!(m.hardware_id(0), Ok(0x100));
    assert_eq!(m.hardware_id(1), Ok(0));
    assert!(m.hardware_id(4).is_err());
    let mut p = PerCpu::new([0u8; MAX_CPUS]);
    *p.get_mut(2).unwrap() = 9;
    assert_eq!(p.get(2), Ok(&9));
    assert!(p.get(MAX_CPUS).is_err());
}
