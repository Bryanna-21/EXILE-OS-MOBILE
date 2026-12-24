//! Preemptive priority round-robin scheduler core for several CPUs sharing one run queue.
//! A pure state machine: the arch layer hands it the saved stack pointer of the thread
//! being stopped and gets back that of the thread to resume. Callers must serialise all
//! access (the kernel holds one lock around it).
//!
//! Thread ids `0..MAX_CPUS` are the per-CPU idle threads; id `n` belongs to CPU `n`.

pub const MAX_CPUS: usize = 4;
pub const MAX_THREADS: usize = 16;
/// Affinity mask allowing every CPU.
pub const ANY_CPU: u8 = (1 << MAX_CPUS) - 1;

pub fn is_idle(id: usize) -> bool {
    id < MAX_CPUS
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    Ready,
    Running,
    Sleeping(u64),
    Dead,
}

#[derive(Clone, Copy, Debug)]
pub struct Thread {
    pub state: State,
    pub prio: u8,
    pub sp: usize,
    pub ran_ticks: u64,
    /// Bit `n` set: may run on CPU `n`.
    pub affinity: u8,
}

pub struct Scheduler {
    pub threads: [Thread; MAX_THREADS],
    current: [usize; MAX_CPUS],
    pub now: u64,
}

const EMPTY: Thread = Thread {
    state: State::Free,
    prio: 0,
    sp: 0,
    ran_ticks: 0,
    affinity: ANY_CPU,
};

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl Scheduler {
    pub const fn new() -> Self {
        let mut threads = [EMPTY; MAX_THREADS];
        let mut current = [0; MAX_CPUS];
        let mut cpu = 0;
        while cpu < MAX_CPUS {
            threads[cpu].state = State::Running;
            threads[cpu].affinity = 1 << cpu;
            current[cpu] = cpu;
            cpu += 1;
        }
        Scheduler {
            threads,
            current,
            now: 0,
        }
    }

    pub fn current(&self, cpu: usize) -> usize {
        self.current[cpu]
    }

    /// Register a ready thread that may run anywhere. Returns its id.
    pub fn spawn(&mut self, sp: usize, prio: u8) -> Option<usize> {
        self.spawn_on(sp, prio, ANY_CPU)
    }

    /// Register a ready thread whose initial trap frame is at `sp`, restricted to the
    /// CPUs in `affinity`.
    pub fn spawn_on(&mut self, sp: usize, prio: u8, affinity: u8) -> Option<usize> {
        if affinity & ANY_CPU == 0 {
            return None;
        }
        let id = (MAX_CPUS..MAX_THREADS)
            .find(|&i| matches!(self.threads[i].state, State::Free | State::Dead))?;
        self.threads[id] = Thread {
            state: State::Ready,
            prio: prio.max(1),
            sp,
            ran_ticks: 0,
            affinity: affinity & ANY_CPU,
        };
        Some(id)
    }

    pub fn sleep_current(&mut self, cpu: usize, ticks: u64) {
        let id = self.current[cpu];
        if !is_idle(id) {
            self.threads[id].state = State::Sleeping(self.now.saturating_add(ticks.max(1)));
        }
    }

    pub fn exit_current(&mut self, cpu: usize) {
        let id = self.current[cpu];
        if !is_idle(id) {
            self.threads[id].state = State::Dead;
        }
    }

    /// Account one timer tick on `cpu`. Only CPU 0's ticks move the clock.
    pub fn tick(&mut self, cpu: usize) {
        if cpu == 0 {
            self.now += 1;
        }
        self.threads[self.current[cpu]].ran_ticks += 1;
    }

    /// Save `sp` for the thread leaving `cpu`, choose the next one, return its saved sp.
    /// A thread running on another CPU is never chosen.
    pub fn switch(&mut self, cpu: usize, sp: usize) -> usize {
        let cur = self.current[cpu];
        self.threads[cur].sp = sp;
        if self.threads[cur].state == State::Running {
            self.threads[cur].state = State::Ready;
        }
        for t in self.threads.iter_mut() {
            if let State::Sleeping(d) = t.state
                && d <= self.now
            {
                t.state = State::Ready;
            }
        }
        let eligible = |t: &Thread| t.state == State::Ready && t.affinity & (1 << cpu) != 0;
        let best = self.threads[MAX_CPUS..]
            .iter()
            .filter(|t| eligible(t))
            .map(|t| t.prio)
            .max();
        let next = best
            .and_then(|p| {
                (1..=MAX_THREADS)
                    .map(|off| (cur + off) % MAX_THREADS)
                    .find(|&i| {
                        !is_idle(i) && eligible(&self.threads[i]) && self.threads[i].prio == p
                    })
            })
            .unwrap_or(cpu);
        self.threads[next].state = State::Running;
        self.current[cpu] = next;
        self.threads[next].sp
    }
}
