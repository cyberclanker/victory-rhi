use std::ffi::c_void;
use std::sync::LazyLock;

static MODE: LazyLock<String> = LazyLock::new(|| std::env::var("VICTORY_SPM").unwrap_or_default());

unsafe extern "C" {
    fn victory_spm_bands(
        count: i32,
        job: extern "C" fn(*mut c_void, i32),
        ctx: *mut c_void,
        fast: i32,
    );
}

#[repr(align(64))]
struct Slot<F>(Option<F>);

extern "C" fn execute<F: FnOnce() + Send>(ctx: *mut c_void, index: i32) {
    // Each index is issued once, with disjoint output slices. No unwind across C.
    let slot = unsafe { &mut *ctx.cast::<Slot<F>>().add(index as usize) };
    slot.0.take().unwrap()();
}

fn dispatch<F: FnOnce() + Send>(jobs: impl ExactSizeIterator<Item = F>) {
    let count = jobs.len();
    assert!((1..=4).contains(&count));
    let mut slots = jobs.map(|job| Slot(Some(job)));
    let mut batch: [_; 4] = std::array::from_fn(|_| slots.next().unwrap_or(Slot(None)));
    // Both backends join before returning. Stack storage stays live through the barrier.
    unsafe {
        victory_spm_bands(
            count as i32,
            execute::<F>,
            batch.as_mut_ptr().cast(),
            i32::from(*MODE == "fastflow"),
        )
    };
}

use std::sync::Mutex;

// Limit the entire process to one parallel detile at a time.
static ACTIVE: Mutex<()> = Mutex::new(());

pub(super) fn workers(bytes: usize, units: usize) -> usize {
    if bytes < 16 << 20 || units < 8 || !matches!(MODE.as_str(), "fastflow" | "openmp") {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

pub(super) fn bands(
    dst: &mut [u8],
    pitch: usize,
    rows: usize,
    count: usize,
    copy: impl Fn(&mut [u8], usize, usize) + Sync,
) {
    let Ok(_guard) = ACTIVE.try_lock() else {
        return copy(dst, 0, rows);
    };
    let start = std::env::var_os("VICTORY_SPM_TRACE").map(|_| std::time::Instant::now());
    schedule(dst, pitch, rows, count, &copy);
    if let Some(t) = start {
        eprintln!("SPM {}: {count} bands, {:?}", *MODE, t.elapsed());
    }
}

fn schedule(
    dst: &mut [u8],
    pitch: usize,
    rows: usize,
    count: usize,
    copy: &(impl Fn(&mut [u8], usize, usize) + Sync),
) {
    let step = rows.div_ceil(count);
    let jobs = dst
        .chunks_mut(step * pitch)
        .enumerate()
        .map(|(i, band)| move || copy(band, i * step, rows.min((i + 1) * step)));
    dispatch(jobs);
}
