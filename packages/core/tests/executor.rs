use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use astral_core::support::executor::{after, spawn};

#[test]
fn every_spawned_job_runs() {
    let count = Arc::new(AtomicUsize::new(0));
    let (done, finished) = channel();
    for _ in 0..200 {
        let (count, done) = (count.clone(), done.clone());
        spawn(move || {
            count.fetch_add(1, Ordering::SeqCst);
            done.send(()).unwrap();
        });
    }
    for _ in 0..200 {
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    assert_eq!(count.load(Ordering::SeqCst), 200);
}

#[test]
fn blocked_jobs_do_not_starve_the_job_they_wait_on() {
    let (done, finished) = channel();
    let mut releases = Vec::new();
    for _ in 0..8 {
        let (release, released) = channel::<()>();
        releases.push(release);
        let done = done.clone();
        spawn(move || {
            let woke = released.recv_timeout(Duration::from_secs(5)).is_ok();
            done.send(woke).unwrap();
        });
    }
    spawn(move || {
        for release in releases {
            release.send(()).unwrap();
        }
    });
    for _ in 0..8 {
        assert!(finished.recv_timeout(Duration::from_secs(6)).unwrap());
    }
}

#[test]
fn delayed_jobs_run_in_due_order_after_their_delay() {
    let started = Instant::now();
    let order = Arc::new(Mutex::new(Vec::new()));
    let (done, finished) = channel();
    for (label, milliseconds) in [("late", 120), ("early", 40), ("middle", 80)] {
        let (order, done) = (order.clone(), done.clone());
        after(Duration::from_millis(milliseconds), move || {
            order.lock().unwrap().push((label, started.elapsed()));
            done.send(()).unwrap();
        });
    }
    for _ in 0..3 {
        finished.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    let order = order.lock().unwrap();
    assert_eq!(
        order.iter().map(|(label, _)| *label).collect::<Vec<_>>(),
        ["early", "middle", "late"]
    );
    assert!(order[0].1 >= Duration::from_millis(40));
}
