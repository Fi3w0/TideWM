//! Kernel reads behind an Ebb sample. `/proc/self/smaps_rollup` walks the
//! page tables of every mapping, so with a GPU driver's mappings it costs
//! about a millisecond, far more than the rest of a sample. Read it once per
//! sample and only where its value is used.

/// TideWM's proportional set size in bytes, from `smaps_rollup` alone. The
/// `tidectl perf` reader also needs `status` for its thread count; Ebb does not.
pub(crate) fn read_self_pss_bytes() -> Option<u64> {
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    rollup_pss_bytes(&rollup)
}

/// The rollup's `Pss:` line in bytes. Same field, parse and units as
/// `read_self_proc`, so samples keep their meaning.
pub(crate) fn rollup_pss_bytes(rollup: &str) -> Option<u64> {
    rollup.lines().find_map(|line| {
        let kib = line
            .trim()
            .strip_prefix("Pss:")?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?;
        Some(kib.saturating_mul(1024))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLLUP: &str = "\
55d1c0a00000-7ffd5b5fe000 ---p 00000000 00:00 0                          [rollup]
Rss:              312840 kB
Pss:              201234 kB
Pss_Dirty:        150000 kB
Pss_Anon:         120000 kB
Pss_File:          81234 kB
Shared_Clean:     100000 kB
";

    #[test]
    fn rollup_pss_reads_only_the_pss_line() {
        assert_eq!(rollup_pss_bytes(ROLLUP), Some(201_234 * 1024));
        // Pss_Anon and friends must not be mistaken for the total.
        let without_total = ROLLUP.replace("Pss:              201234 kB\n", "");
        assert_eq!(rollup_pss_bytes(&without_total), None);
        assert_eq!(rollup_pss_bytes("Pss: lots kB\n"), None);
        assert_eq!(rollup_pss_bytes(""), None);
    }
}
