//! Step counting and failures for the pattern matcher.

use std::time::Instant;

/// How often, in steps, the matcher looks at the wall clock.
const CLOCK_INTERVAL: u64 = 4096;
/// Why a match stopped without a result.
#[derive(Debug)]
pub(super) enum Failure {
    /// A pattern error, worded as lstrlib words it (no location yet).
    Error(String),
    /// The call used up its step budget.
    Budget,
    /// The surrounding execution budget ran out; carries its label.
    Deadline(&'static str),
}

pub(super) type Outcome<T> = Result<T, Failure>;

pub(super) fn error<T>(message: impl Into<String>) -> Outcome<T> {
    Err(Failure::Error(message.into()))
}

/// The work allowance for one library call, plus the wall clock of the
/// execution budget it runs under, when there is one.
pub(super) struct Budget {
    steps: u64,
    limit: u64,
    deadline: Option<(Instant, &'static str)>,
}

impl Budget {
    pub(super) fn new(limit: u64, deadline: Option<(Instant, &'static str)>) -> Self {
        Self {
            steps: 0,
            limit,
            deadline,
        }
    }

    /// Spend `count` steps.
    pub(super) fn charge(&mut self, count: u64) -> Outcome<()> {
        let before = self.steps;
        self.steps = self.steps.saturating_add(count);
        if self.steps > self.limit {
            return Err(Failure::Budget);
        }
        if before / CLOCK_INTERVAL != self.steps / CLOCK_INTERVAL {
            if let Some((deadline, label)) = self.deadline {
                if Instant::now() >= deadline {
                    return Err(Failure::Deadline(label));
                }
            }
        }
        Ok(())
    }
}
