//! The order in which a submission's refreshes go to the kept threads (`VICTORY_WIDE_STEAL`;
//! off by default: in the order they were recorded, as before).
//!
//! The kept threads take refreshes from one shared counter ([`crate::shadow::wide_each`]), so
//! a large refresh late in the list can leave one thread working while the others idle.
//!
//! - `lpt`, **heaviest first**: the refreshes are sorted by bytes, largest first, before they
//!   are handed out. This is the longest-processing-time rule: a pass is at most 4/3 of the best
//!   split. Each refresh writes its own copy, so the order changes who copies what, not what
//!   is copied.
//! - `auto`: heaviest first only with at least [`AUTO_CHUNKS_PER_THREAD`] refreshes per thread
//!   and a largest refresh at least [`AUTO_SKEW`] times the mean; as recorded otherwise.
//!
//! Measured on the same pool design in trustno1-coder/VIctory-NVIDIA#2252 (synthetic tasks,
//! 180 configurations, 200 passes): heaviest first was faster than the counter in 36 and
//! slower in 9 (geometric-mean time ratio 0.973); `auto` faster in 33 and slower in 7 (0.975),
//! its losses all on even costs where it keeps the recorded order. Work stealing was a wash
//! there, so it is not carried here.

/// Whether and when the refreshes are sorted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    /// As recorded (as before).
    Recorded,
    /// Always largest first.
    HeaviestFirst,
    /// Largest first where it paid in the benchmark.
    Auto,
}

/// [`Mode::Auto`] sorts only with at least this many refreshes per thread taking part...
const AUTO_CHUNKS_PER_THREAD: usize = 4;
/// ...and a largest refresh at least this many times the mean one. In the benchmark heaviest
/// first lost only on even costs with few refreshes, where the sort is all overhead; under this
/// rule no configuration was slower by more than 3 %. The benchmark's costs were either even or
/// skewed 8.5 times or more, so this second threshold is a middle value it could not pin down.
const AUTO_SKEW: u64 = 4;

/// The mode `VICTORY_WIDE_STEAL` asks for: `lpt` heaviest first, `auto` where it pays.
pub(crate) fn mode() -> Mode {
    static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| parse(std::env::var("VICTORY_WIDE_STEAL").unwrap_or_default().trim()))
}

fn parse(asked: &str) -> Mode {
    match asked {
        "lpt" => Mode::HeaviestFirst,
        "auto" => Mode::Auto,
        _ => Mode::Recorded,
    }
}

/// Whether `n` refreshes over `threads` threads, the `i`-th costing `cost(i)` bytes, are sorted
/// largest first in `mode`.
pub(crate) fn heaviest_first(mode: Mode, n: usize, threads: usize, cost: impl Fn(usize) -> u64) -> bool {
    match mode {
        Mode::Recorded => false,
        Mode::HeaviestFirst => true,
        Mode::Auto => n >= AUTO_CHUNKS_PER_THREAD * threads && skewed(n, cost),
    }
}

/// largest / mean >= AUTO_SKEW, written as largest * n >= AUTO_SKEW * total (no division);
/// one pass over the costs.
fn skewed(n: usize, cost: impl Fn(usize) -> u64) -> bool {
    let (total, largest) = (0..n).map(cost).fold((0u128, 0u64), |(t, l), c| (t + u128::from(c), l.max(c)));
    total > 0 && u128::from(largest) * n as u128 >= u128::from(AUTO_SKEW) * total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_sorts_only_many_skewed_refreshes() {
        let even = |_: usize| 4096u64;
        let skewed = |i: usize| if i == 0 { 1 << 20 } else { 4096 };
        assert!(!heaviest_first(Mode::Auto, 64, 4, even));
        assert!(heaviest_first(Mode::Auto, 64, 4, skewed));
        assert!(!heaviest_first(Mode::Auto, 15, 4, skewed));
        assert!(heaviest_first(Mode::HeaviestFirst, 2, 4, even));
        assert!(!heaviest_first(Mode::Recorded, 64, 4, skewed));
    }

    #[test]
    fn switch_values() {
        assert_eq!(parse("lpt"), Mode::HeaviestFirst);
        assert_eq!(parse("auto"), Mode::Auto);
        assert_eq!(parse("1"), Mode::Recorded);
        assert_eq!(parse(""), Mode::Recorded);
    }
}
