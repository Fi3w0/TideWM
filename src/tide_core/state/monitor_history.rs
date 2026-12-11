//! Which monitor had focus before this one, and stepping through monitors in
//! screen order: `focus-monitor-next`, `focus-monitor-previous` and
//! `focus-monitor-last`.

use crate::config::MonitorStep;

use super::Tide;

/// The monitor focus is on and the one it was on before, by connector name.
#[derive(Debug, Default)]
pub(crate) struct MonitorHistory {
    current: Option<String>,
    previous: Option<String>,
}

impl MonitorHistory {
    fn visit(&mut self, name: String) {
        if self.current.as_deref() == Some(name.as_str()) {
            return;
        }
        self.previous = self.current.replace(name);
    }
}

impl Tide {
    /// Records where focus is now. Cheap and idempotent: called whenever
    /// keyboard focus changes and around every monitor-focus action, so the
    /// history follows the pointer and keyboard both.
    pub(crate) fn note_monitor_visit(&mut self) {
        if let Some(output) = self.primary_output() {
            self.monitor_history.visit(output.name());
        }
    }

    /// Physical monitors left to right, then top to bottom, ties by name.
    fn monitors_in_screen_order(&self) -> Vec<smithay::output::Output> {
        let mut monitors: Vec<_> = self
            .physical_outputs()
            .filter_map(|output| {
                let loc = self.space.output_geometry(output)?.loc;
                Some(((loc.x, loc.y, output.name()), output.clone()))
            })
            .collect();
        monitors.sort_by(|a, b| a.0.cmp(&b.0));
        monitors.into_iter().map(|(_, output)| output).collect()
    }

    pub(crate) fn focus_monitor_step(&mut self, step: MonitorStep) {
        self.note_monitor_visit();
        let current = self.primary_output();
        let target = match step {
            MonitorStep::Last => self
                .monitor_history
                .previous
                .as_deref()
                .and_then(|name| self.output_by_name(name))
                .filter(|output| Some(output) != current.as_ref()),
            MonitorStep::Next | MonitorStep::Previous => {
                let monitors = self.monitors_in_screen_order();
                let index = current
                    .as_ref()
                    .and_then(|current| monitors.iter().position(|output| output == current));
                let count = monitors.len();
                let wanted = match (step, index) {
                    (_, _) if count < 2 => None,
                    (MonitorStep::Next, Some(i)) => Some((i + 1) % count),
                    (MonitorStep::Next, None) => Some(0),
                    (_, Some(i)) => Some((i + count - 1) % count),
                    (_, None) => Some(count - 1),
                };
                wanted.map(|i| monitors[i].clone())
            }
        };
        if let Some(output) = target {
            self.focus_monitor(&output);
        }
    }
}
