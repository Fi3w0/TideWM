//! Lua-side session hooks on `Tide`: running `on "event"` handlers,
//! refreshing the live `tide` table and evaluating `tidectl eval`
//! expressions. Split out of `config_reload.rs`, which keeps the file
//! watcher and reload path.

use super::{tide_workspace_value, Tide};

impl Tide {
    /// Runs `on "event"` handlers registered in the session Lua (the
    /// config's `_handlers` table), then drains the actions they queued
    /// through `spawn(...)`/`action(...)`. The tide table is refreshed
    /// first so handlers see the live workspace/outputs. Guarded by a
    /// nesting cap: a handler whose queued action emits another event
    /// cannot recurse unboundedly.
    pub(crate) fn run_lua_handlers(&mut self, event: &crate::ipc::IpcEvent) {
        // Most configs have no handler for most events; skip the `tide`
        // table sync entirely unless one exists.
        let registered = self
            .config_lua
            .globals()
            .get::<mlua::Table>("_handlers")
            .and_then(|handlers| handlers.get::<mlua::Value>(event.event_name()))
            .is_ok_and(|value| matches!(value, mlua::Value::Table(_)));
        if !registered {
            return;
        }
        if self.lua_runtime.handler_depth >= 16 {
            tracing::warn!("Wave event handler nesting cap reached, skipping");
            return;
        }
        self.lua_runtime.handler_depth += 1;
        self.sync_tide();
        let name = event.event_name();
        let run_result = (|| -> Result<(), mlua::Error> {
            let handlers: mlua::Table = self.config_lua.globals().get("_handlers")?;
            let mlua::Value::Table(for_event) = handlers.get::<mlua::Value>(name)? else {
                return Ok(());
            };
            for pair in for_event.sequence_values::<mlua::Function>() {
                let f = pair?;
                crate::wave::set_handler_active(&self.config_lua, true)?;
                let result = crate::wave::with_execution_budget(
                    &self.config_lua,
                    crate::wave::ExecutionBudget::Handler,
                    || f.call::<()>(()),
                );
                crate::wave::set_handler_active(&self.config_lua, false)?;
                if let Err(e) = result {
                    let error = crate::wave::remap_handler_error(&self.config_lua, &e.to_string());
                    tracing::warn!(event = name, %error, "Wave event handler failed");
                }
            }
            Ok(())
        })();
        if let Err(e) = run_result {
            tracing::warn!(event = name, error = %e, "Wave event handlers could not run");
        }
        self.drain_lua_actions();
        self.lua_runtime.handler_depth -= 1;
        self.sync_lua_timers();
    }

    /// Drains actions queued by Lua callbacks (`spawn(...)`/`action(...)`)
    /// from `_actions` and runs them through `parse_action`.
    pub(super) fn drain_lua_actions(&mut self) {
        let queued: Vec<String> = self
            .config_lua
            .globals()
            .get::<mlua::Table>("_actions")
            .ok()
            .and_then(|actions| {
                actions
                    .sequence_values::<String>()
                    .take(crate::wave::MAX_QUEUED_ACTIONS + 1)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            })
            .unwrap_or_default();
        let queue_overflowed = queued.len() > crate::wave::MAX_QUEUED_ACTIONS;
        let queued = queued
            .into_iter()
            .take(crate::wave::MAX_QUEUED_ACTIONS)
            .collect::<Vec<_>>();
        if let Ok(actions) = self.config_lua.globals().get::<mlua::Table>("_actions") {
            let _ = actions.clear();
        }
        if queue_overflowed {
            tracing::warn!(
                limit = crate::wave::MAX_QUEUED_ACTIONS,
                "Wave handler action queue exceeded its limit; dropping excess actions"
            );
        }
        for action in queued {
            match crate::config::parse_action(&action) {
                Some(parsed) => self.run_action(parsed),
                None => tracing::warn!(action, "Wave handler queued an unknown action"),
            }
        }
    }

    /// Refreshes the `tide` table's live facts (outputs and, for Classic,
    /// the first output's active workspace) from the current scene, then
    /// rebuilds the Lua `tide` table so `tidectl eval` sees the live session.
    /// Ocean and a zero-output session publish the documented `0` sentinel;
    /// neither has a meaningful numbered active workspace.
    pub(crate) fn sync_tide(&mut self) {
        self.tide.backend = self.backend_name;
        self.tide.outputs = self
            .space
            .outputs()
            .filter_map(|output| {
                let mode = output.current_mode()?;
                Some((
                    output.name().to_string(),
                    mode.size.w as u32,
                    mode.size.h as u32,
                ))
            })
            .collect();
        let first_workspace = self.space.outputs().next().map(|output| {
            let name = output.name().to_string();
            self.spatial.workspaces.layout.active_workspace(&name)
        });
        self.tide.workspace = tide_workspace_value(self.spatial.engine, first_workspace);
        if let Ok(tide_table) = crate::wave::build_tide_table(&self.config_lua, &self.tide) {
            let _ = self.config_lua.globals().set("tide", tide_table);
        }
    }

    /// Evaluates a Wave expression on the session Lua (the `tide` table
    /// is refreshed first), returning the value as JSON for `tidectl
    /// eval`. Config globals and section tables are visible, so
    /// `theme.primary` and `mod` both answer.
    pub(crate) fn eval_expression(
        &mut self,
        expression: &str,
    ) -> Result<serde_json::Value, String> {
        self.sync_tide();
        let lua_expr = crate::wave::compile_eval_expression(expression)?;
        let chunk = self.config_lua.load(&lua_expr).set_name("eval");
        let value = crate::wave::with_execution_budget(
            &self.config_lua,
            crate::wave::ExecutionBudget::Eval,
            || chunk.eval::<mlua::Value>(),
        );
        self.sync_lua_timers();
        let value = value.map_err(|e| e.to_string())?;
        crate::wave::lua_value_to_json(value)
    }
}
