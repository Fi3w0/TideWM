//! Kernel reads behind an Ebb sample. `/proc/self/smaps_rollup` walks the
//! page tables of every mapping, so with a GPU driver's mappings it costs
//! about a millisecond, far more than the rest of a sample. Read it once per
//! sample, only where its value is used, and off the main loop when the
//! worker below is running. Compositor state never leaves the main thread.
use super::Sample;
use smithay::reexports::calloop::{channel, LoopHandle};
use std::{sync::mpsc, time::Instant};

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

/// The kernel numbers of one sample. Plain data, so it can cross threads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct KernelReading {
    pub pss_bytes: Option<u64>,
    pub fd_count: Option<u64>,
    /// How long the reads took, on whichever thread ran them.
    pub cost_us: u64,
}

/// Reads PSS and the open-file count. Both come from `/proc/self`, which is
/// the whole process from any of its threads.
pub(crate) fn read() -> KernelReading {
    let started = Instant::now();
    let pss_bytes = read_self_pss_bytes();
    let fd_count = std::fs::read_dir("/proc/self/fd").ok().and_then(|mut fds| {
        fds.try_fold(0_u64, |count, entry| entry.map(|_| count + 1))
            .ok()
    });
    KernelReading {
        pss_bytes,
        fd_count,
        cost_us: started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64,
    }
}

/// One idle thread that runs `read` on request and posts the result to the
/// event loop, as niri's config watcher (`src/utils/watcher.rs`,
/// `Watcher::new`) posts parsed configs through a calloop channel. It blocks
/// on its request queue between samples and exits when either end is dropped.
pub(crate) struct Probe {
    requests: mpsc::Sender<()>,
}

impl Probe {
    pub fn start<D: 'static>(
        handle: &LoopHandle<'static, D>,
        mut on_event: impl FnMut(Option<KernelReading>, &mut D) + 'static,
    ) -> std::io::Result<Self> {
        let (reply, replies) = channel::channel();
        let token = handle
            .insert_source(replies, move |event, _, data| match event {
                channel::Event::Msg(reading) => on_event(Some(reading), data),
                channel::Event::Closed => on_event(None, data),
            })
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        let (requests, incoming) = mpsc::channel::<()>();
        let spawned = std::thread::Builder::new()
            .name("tidewm-ebb-probe".to_string())
            .spawn(move || {
                while incoming.recv().is_ok() {
                    if reply.send(read()).is_err() {
                        break;
                    }
                }
            });
        if let Err(error) = spawned {
            handle.remove(token);
            return Err(error);
        }
        Ok(Self { requests })
    }

    /// False once the thread is gone; the caller then reads inline.
    pub fn request(&self) -> bool {
        self.requests.send(()).is_ok()
    }
}

/// A sample whose main-loop parts are done, waiting for its kernel reading.
pub(crate) struct Pending {
    pub sample: Sample,
    pub screens_off: bool,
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

    #[test]
    fn worker_answers_each_request_on_the_loop_thread() {
        use smithay::reexports::calloop::EventLoop;
        use std::time::{Duration, Instant};
        let mut event_loop: EventLoop<Vec<(KernelReading, std::thread::ThreadId)>> =
            EventLoop::try_new().unwrap();
        let probe = Probe::start(&event_loop.handle(), |reading, got: &mut Vec<_>| {
            if let Some(reading) = reading {
                got.push((reading, std::thread::current().id()));
            }
        })
        .unwrap();
        assert!(probe.request());
        assert!(probe.request());
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while got.len() < 2 && Instant::now() < deadline {
            event_loop
                .dispatch(Some(Duration::from_millis(50)), &mut got)
                .unwrap();
        }
        assert_eq!(got.len(), 2);
        for (reading, thread) in got {
            assert_eq!(thread, std::thread::current().id());
            // The same reads the inline path makes, from another thread of
            // this process: /proc/self still names the whole process.
            assert!(reading.pss_bytes.is_some_and(|pss| pss > 0));
            assert!(reading.fd_count.is_some_and(|fds| fds > 0));
        }
    }

    #[test]
    fn closed_worker_channel_notifies_the_loop() {
        use smithay::reexports::calloop::EventLoop;
        use std::time::{Duration, Instant};
        let mut event_loop: EventLoop<bool> = EventLoop::try_new().unwrap();
        let probe = Probe::start(&event_loop.handle(), |reading, closed: &mut bool| {
            if reading.is_none() {
                *closed = true;
            }
        })
        .unwrap();
        drop(probe);
        let mut closed = false;
        let deadline = Instant::now() + Duration::from_secs(10);
        while !closed && Instant::now() < deadline {
            event_loop
                .dispatch(Some(Duration::from_millis(50)), &mut closed)
                .unwrap();
        }
        assert!(closed);
    }
}
