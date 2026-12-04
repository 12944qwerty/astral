use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const MAX_WORKERS: usize = 16;
const IDLE_WORKERS: usize = 2;
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

type Job = Box<dyn FnOnce() + Send + 'static>;

struct Pool {
    queue: VecDeque<Job>,
    workers: usize,
    idle: usize,
}

struct Delayed {
    due: Instant,
    order: u64,
    job: Job,
}

impl PartialEq for Delayed {
    fn eq(&self, other: &Self) -> bool {
        (self.due, self.order) == (other.due, other.order)
    }
}

impl Eq for Delayed {}

impl PartialOrd for Delayed {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Delayed {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.due, self.order).cmp(&(other.due, other.order))
    }
}

struct Timers {
    heap: BinaryHeap<Reverse<Delayed>>,
    next_order: u64,
    running: bool,
}

static POOL: Mutex<Pool> = Mutex::new(Pool {
    queue: VecDeque::new(),
    workers: 0,
    idle: 0,
});
static WORK: Condvar = Condvar::new();
static TIMERS: Mutex<Timers> = Mutex::new(Timers {
    heap: BinaryHeap::new(),
    next_order: 0,
    running: false,
});
static DUE: Condvar = Condvar::new();

fn locked<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn work() {
    let mut pool = locked(&POOL);
    loop {
        if let Some(job) = pool.queue.pop_front() {
            drop(pool);
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err() {
                crate::support::log::log(crate::support::log::ERROR, "default", "A background job panicked.");
            }
            pool = locked(&POOL);
            continue;
        }
        pool.idle += 1;
        let (guard, timeout) = WORK
            .wait_timeout_while(pool, IDLE_TIMEOUT, |pool| pool.queue.is_empty())
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pool = guard;
        pool.idle -= 1;
        if timeout.timed_out() && pool.queue.is_empty() && pool.workers > IDLE_WORKERS {
            pool.workers -= 1;
            return;
        }
    }
}

pub fn spawn<T>(job: impl FnOnce() -> T + Send + 'static) {
    let mut pool = locked(&POOL);
    pool.queue.push_back(Box::new(move || {
        job();
    }));
    let needs_worker = pool.idle < pool.queue.len() && pool.workers < MAX_WORKERS;
    if needs_worker {
        let started = std::thread::Builder::new().name("astral-worker".into()).spawn(work).is_ok();
        if started {
            pool.workers += 1;
        }
    }
    drop(pool);
    WORK.notify_one();
}

fn tick() {
    let mut timers = locked(&TIMERS);
    loop {
        let now = Instant::now();
        while timers.heap.peek().is_some_and(|Reverse(next)| next.due <= now) {
            if let Some(Reverse(due)) = timers.heap.pop() {
                spawn(due.job);
            }
        }
        timers = match timers.heap.peek().map(|Reverse(next)| next.due) {
            Some(due) => {
                DUE.wait_timeout(timers, due.saturating_duration_since(now))
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .0
            }
            None => DUE.wait(timers).unwrap_or_else(|poisoned| poisoned.into_inner()),
        };
    }
}

pub fn after<T>(delay: Duration, job: impl FnOnce() -> T + Send + 'static) {
    let mut timers = locked(&TIMERS);
    if !timers.running {
        if std::thread::Builder::new().name("astral-timers".into()).spawn(tick).is_err() {
            drop(timers);
            spawn(move || {
                std::thread::sleep(delay);
                job()
            });
            return;
        }
        timers.running = true;
    }
    let order = timers.next_order;
    timers.next_order += 1;
    timers.heap.push(Reverse(Delayed {
        due: Instant::now() + delay,
        order,
        job: Box::new(move || {
            job();
        }),
    }));
    drop(timers);
    DUE.notify_one();
}
