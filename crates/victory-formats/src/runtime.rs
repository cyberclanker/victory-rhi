//! Shared admission for optional parallel batches and existing service pools.
//! Never wait for capacity: the caller may itself be running a scheduled task.
use std::sync::{
    LazyLock,
    atomic::{AtomicUsize, Ordering},
};

static LIMIT: LazyLock<usize> = LazyLock::new(|| {
    std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).clamp(1, 8))
});
static BUSY: AtomicUsize = AtomicUsize::new(0);

pub fn enabled() -> bool {
    #[cfg(all(
        feature = "spm",
        target_os = "windows",
        target_env = "msvc",
        target_arch = "x86_64"
    ))]
    return matches!(crate::spm::MODE.as_str(), "fastflow" | "openmp");
    #[cfg(not(all(
        feature = "spm",
        target_os = "windows",
        target_env = "msvc",
        target_arch = "x86_64"
    )))]
    false
}

#[must_use]
pub struct Lease(usize, bool);

impl Drop for Lease {
    fn drop(&mut self) {
        if self.1 {
            BUSY.fetch_sub(self.0, Ordering::Relaxed);
        }
    }
}

fn reserve(n: usize) -> Option<Lease> {
    let claim = |used: usize| (n <= LIMIT.saturating_sub(used)).then(|| used + n);
    BUSY.fetch_update(Ordering::Relaxed, Ordering::Relaxed, claim)
        .ok()
        .map(|_| Lease(n, true))
}

/// A service needs at least one thread for progress even on small hosts.
/// Keep its reservation until exit, as long as the dedicated pool lives.
pub fn service(requested: usize) -> usize {
    if !enabled() {
        return requested;
    }
    if requested == 0 {
        return 0;
    }
    let slots = requested.min(LIMIT.div_ceil(4));
    let count = std::mem::ManuallyDrop::new(acquire(slots)).count();
    count.max(1)
}

pub(crate) fn acquire(max: usize) -> Lease {
    (1..=max.min(*LIMIT))
        .rev()
        .find_map(reserve)
        .unwrap_or(Lease(0, false))
}

impl Lease {
    pub fn count(&self) -> usize {
        self.0
    }
}

/// The caller can still drain all pending jobs if no helpers are free.
pub fn helpers(n: usize) -> Lease {
    if enabled() {
        acquire(n)
    } else {
        Lease(n, false)
    }
}

pub fn background(n: usize) -> usize {
    if enabled() { n.min(2).min(*LIMIT) } else { n }
}

/// Each invocation drains an existing atomic work queue until it is empty.
pub fn drain(n: usize, work: impl Fn() + Sync) {
    if n == 0 {
        return;
    }
    #[cfg(all(
        feature = "spm",
        target_os = "windows",
        target_env = "msvc",
        target_arch = "x86_64"
    ))]
    if enabled() {
        return crate::spm::drain(n, &work);
    }
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(&work);
        }
    });
}

thread_local! {
    static BUFFER: std::cell::Cell<Vec<u8>> = const { std::cell::Cell::new(Vec::new()) };
}

/// Own the allocation across nested calls, without borrowing the TLS slot.
pub struct Scratch(pub Vec<u8>);

pub fn scratch(size: usize) -> Scratch {
    let mut bytes = if enabled() {
        BUFFER.try_with(std::cell::Cell::take).unwrap_or_default()
    } else {
        Vec::new()
    };
    bytes.resize(size, 0);
    Scratch(bytes)
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if enabled() && self.0.capacity() <= 1 << 20 {
            self.0.clear();
            let _ = BUFFER.try_with(|cell| cell.set(std::mem::take(&mut self.0)));
        }
    }
}
