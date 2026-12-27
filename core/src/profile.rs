//! How long things take, while the user has turned that on. The names say what the app did, never
//! anything about the mail.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write;
use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many of the latest times of each thing are kept, to tell the usual one.
const KEPT: usize = 500;
/// What takes longer than this gets a line in the log, to see what else happened then.
const SLOW: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Times {
    count: u32,
    total: Duration,
    longest: Duration,
    latest: VecDeque<Duration>,
}

static ON: AtomicBool = AtomicBool::new(false);
static TIMES: LazyLock<Mutex<HashMap<String, Times>>> = LazyLock::new(Mutex::default);

fn times() -> MutexGuard<'static, HashMap<String, Times>> {
    TIMES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the engine measures itself.
pub fn turn(on: bool) {
    ON.store(on, Ordering::Relaxed);
    if !on {
        clear();
    }
}

pub fn clear() {
    times().clear();
}

pub fn record(what: &str, took: Duration) {
    if took >= SLOW {
        crate::log::write(&format!("slow: {what} ({} ms)", took.as_millis()));
    }
    let mut times = times();
    let t = times.entry(what.into()).or_default();
    t.count += 1;
    t.total += took;
    t.longest = t.longest.max(took);
    if t.latest.len() == KEPT {
        t.latest.pop_front();
    }
    t.latest.push_back(took);
}

/// A table of what was measured. What took the most time altogether comes first.
pub fn report() -> String {
    let times = times();
    let mut all: Vec<_> = times.iter().collect();
    all.sort_by(|(a, x), (b, y)| y.total.cmp(&x.total).then(a.cmp(b)));
    let mut table = String::from("times usual  slow   max (ms)\n");
    for (what, t) in all {
        let mut latest: Vec<_> = t.latest.iter().collect();
        latest.sort();
        let at = |part: usize| latest[(latest.len() - 1) * part / 100].as_millis();
        let _ = writeln!(table, "{:5} {:5} {:5} {:5} {what}", t.count, at(50), at(95), t.longest.as_millis());
    }
    table
}

/// Measures until it is dropped.
pub(crate) struct Timing(Option<(String, Instant)>);

pub(crate) fn time(what: impl FnOnce() -> String) -> Timing {
    Timing(ON.load(Ordering::Relaxed).then(|| (what(), Instant::now())))
}

impl Drop for Timing {
    fn drop(&mut self) {
        if let Some((what, start)) = self.0.take() {
            record(&what, start.elapsed());
        }
    }
}

/// Something only one thread can use at a time, and how long it was needed.
pub(crate) struct Held<'a, T> {
    guard: MutexGuard<'a, T>,
    _timing: Timing, // after the guard, so that writing it down holds nobody up
}

#[track_caller]
pub(crate) fn hold<'a, T>(mutex: &'a Mutex<T>, name: &str) -> Held<'a, T> {
    let by = Location::caller();
    let waiting = time(|| format!("{name}: waited, line {}", by.line()));
    let guard = mutex.lock().unwrap_or_else(PoisonError::into_inner);
    drop(waiting);
    Held { guard, _timing: time(|| format!("{name}: used, line {}", by.line())) }
}

impl<T> Deref for Held<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for Held<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_only_when_asked() {
        let mutex = Mutex::new(1);
        *hold(&mutex, "shelf") += 1;
        assert!(!report().contains("shelf"));
        turn(true);
        assert_eq!(*hold(&mutex, "shelf"), 2);
        (1..=100).for_each(|n| record("a", Duration::from_millis(n)));
        let table = report();
        assert!(table.contains("  100    50    95   100 a\n") && table.contains("shelf: used, line"), "{table}");
        turn(false);
        assert!(!report().contains("shelf"));
    }
}
