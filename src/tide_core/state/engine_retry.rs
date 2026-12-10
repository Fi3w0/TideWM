//! A config reload that asks for another spatial engine while the session
//! refuses a switch (a launcher holds the keyboard, a button is down) keeps
//! asking until it lands, instead of being dropped until the next reload.

use std::time::{Duration, Instant};

use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use super::{engine_name, spatial::EngineSwitchBlock, Tide};
use crate::config::SpatialEngine;

/// How often a waiting request looks again.
const RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// A request older than this is dropped; the next reload or `tidectl engine`
/// still applies it.
const GIVE_UP: Duration = Duration::from_secs(60);

/// The engine a reload asked for and could not switch to yet.
#[derive(Debug, Clone, Copy)]
pub(super) struct EngineRetry {
    target: SpatialEngine,
    since: Instant,
}

impl Tide {
    /// The toast text for a finished migration.
    pub(super) fn engine_migrated_message(&self) -> String {
        format!(
            "Migrated live windows to the {} engine",
            engine_name(self.spatial.engine)
        )
    }

    /// Remembers a reload's refused switch to `target` and retries it until
    /// the block clears. Returns the toast text that tells the user why it
    /// is waiting; a notice, not a config warning.
    pub(super) fn defer_engine_migration(
        &mut self,
        target: SpatialEngine,
        block: &EngineSwitchBlock,
    ) -> String {
        tracing::warn!(
            ?target,
            reason = %block.reason(),
            "config asks for another spatial engine; keeping the current one and retrying"
        );
        let replaced = self.engine_retry.replace(EngineRetry {
            target,
            since: Instant::now(),
        });
        if replaced.is_none() {
            let timer = self.loop_handle.insert_source(
                Timer::from_duration(RETRY_INTERVAL),
                |_, _, state: &mut Tide| state.engine_retry_tick(),
            );
            if let Err(err) = timer {
                tracing::warn!(%err, "Failed to arm the engine retry timer");
                self.engine_retry = None;
            }
        }
        format!(
            "Switch to the {} engine waits: {}",
            engine_name(target),
            block.reason()
        )
    }

    fn engine_retry_tick(&mut self) -> TimeoutAction {
        let Some(retry) = self.engine_retry else {
            return TimeoutAction::Drop;
        };
        if retry.target == self.spatial.engine || retry.since.elapsed() > GIVE_UP {
            self.engine_retry = None;
            return TimeoutAction::Drop;
        }
        match self.try_migrate_spatial_engine(retry.target) {
            Ok(()) => {
                let message = self.engine_migrated_message();
                self.show_info_toast(&message);
                TimeoutAction::Drop
            }
            Err(_) => TimeoutAction::ToDuration(RETRY_INTERVAL),
        }
    }
}
