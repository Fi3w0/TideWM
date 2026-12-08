//! Map Lua registration calls back to their original Wave lines.
use std::{cell::RefCell, collections::HashMap, fmt, path::Path, rc::Rc, sync::Arc};

use mlua::Lua;

use super::super::waves::{Entry, SourcePosition};
use super::error_lines::{self, handler_chunk_name, next_chunk_name};

#[derive(Default)]
pub(super) struct Emitter {
    text: String,
    lines: Vec<usize>,
    source_line: usize,
    /// Line tables of the `on` handlers wrapped by [`Emitter::handler`].
    handlers: Vec<Vec<usize>>,
}

impl Emitter {
    pub(super) fn mark(&mut self, line: usize) {
        self.source_line = line;
    }

    pub(super) fn push_str(&mut self, text: &str) {
        self.lines.extend(
            text.bytes()
                .filter(|&b| b == b'\n')
                .map(|_| self.source_line),
        );
        self.text.push_str(text);
    }

    pub(super) fn push(&mut self, ch: char) {
        self.push_str(ch.encode_utf8(&mut [0; 4]));
    }

    /// Wraps an `on` block's `body` as the source of a handler function
    /// whose first line is Wave line `header_line`. The handler's line
    /// table is kept so its errors map back; the returned ordinal names it.
    pub(super) fn handler(&mut self, header_line: usize, body: Emitter) -> (String, usize) {
        let mut lines = vec![header_line];
        lines.extend(body.lines);
        self.handlers.push(lines);
        (
            format!("function()\n{}end", body.text),
            self.handlers.len() - 1,
        )
    }
}

impl fmt::Display for Emitter {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.text)
    }
}

/// One capture sink holds the entries produced while a `_block` builder
/// runs; the stack below holds one sink per open block.
type EntrySink = Rc<RefCell<Vec<Entry>>>;

/// One sink per open block. The source map stays live during resolution so
/// a Lua function defined in one file can emit entries while another runs.
#[derive(Clone, Default)]
pub(super) struct EntryStack {
    pub(super) sinks: Rc<RefCell<Vec<EntrySink>>>,
    sources: Rc<RefCell<HashMap<String, CompiledSource>>>,
}

#[derive(Clone)]
pub(super) struct CompiledSource {
    path: Arc<std::path::PathBuf>,
    lines: Vec<usize>,
}

impl CompiledSource {
    /// The Wave line behind compiled `line` (1-based). Lines past the end
    /// (an error at end of input) map to the last one, and the generated
    /// prelude maps to line 1.
    fn source_line(&self, line: usize) -> usize {
        let mapped = self
            .lines
            .get(line.saturating_sub(1))
            .or(self.lines.last())
            .copied()
            .unwrap_or(1);
        mapped.max(1)
    }

    fn display_position(&self, line: usize) -> (String, usize) {
        (self.path.display().to_string(), self.source_line(line))
    }
}

/// Handler chunks that outlive the resolve pass, so a handler failing
/// later (on an event) can still name its Wave line.
#[derive(Default)]
pub(super) struct HandlerSources(RefCell<HashMap<String, CompiledSource>>);

impl HandlerSources {
    /// Forgets every handler: the session Lua rebuilds `_handlers` per load.
    pub(super) fn reset(lua: &Lua) {
        lua.set_app_data(HandlerSources::default());
    }

    pub(super) fn remap(lua: &Lua, text: &str) -> String {
        let Some(known) = lua.app_data_ref::<HandlerSources>() else {
            return text.to_string();
        };
        let known = known.0.borrow();
        error_lines::rewrite(text, |id, line| {
            known
                .get(&format!("={id}"))
                .map(|s| s.display_position(line))
        })
    }
}

impl EntryStack {
    pub(super) fn new() -> Self {
        let stack = Self::default();
        stack.sinks.borrow_mut().push(EntrySink::default());
        stack
    }

    /// The entry-sink stack's topmost sink: the current one, one per open
    /// `_block` capture. A method on the shared stack so every environment
    /// closure can call it without sharing a captured closure.
    pub(super) fn top(&self) -> EntrySink {
        self.sinks.borrow().last().unwrap().clone()
    }

    /// Registers a compiled file under a fresh chunk name (`=tidewm-wave-N`)
    /// and returns that name with the Lua text to load under it.
    pub(super) fn register_source(&self, path: &Path, emitter: Emitter) -> (String, String) {
        let name = next_chunk_name();
        let path = Arc::new(path.to_path_buf());
        let mut sources = self.sources.borrow_mut();
        for (ordinal, lines) in emitter.handlers.into_iter().enumerate() {
            let source = CompiledSource {
                path: path.clone(),
                lines,
            };
            sources.insert(handler_chunk_name(&name, ordinal), source);
        }
        let main = CompiledSource {
            path,
            lines: emitter.lines,
        };
        sources.insert(name.clone(), main);
        (name, emitter.text)
    }

    /// The chunk name the `ordinal`-th handler of the chunk running at the
    /// calling Lua frame was compiled under, and its line table. The table
    /// is also kept in the Lua state for errors raised after resolving.
    pub(super) fn handler_chunk(&self, lua: &Lua, ordinal: usize) -> Option<String> {
        let parent = lua
            .inspect_stack(1, |caller| {
                caller.source().source.map(|name| name.into_owned())
            })
            .flatten()?;
        let name = handler_chunk_name(&parent, ordinal);
        let source = self.sources.borrow().get(&name)?.clone();
        if lua.app_data_ref::<HandlerSources>().is_none() {
            HandlerSources::reset(lua);
        }
        if let Some(known) = lua.app_data_ref::<HandlerSources>() {
            known.0.borrow_mut().insert(name.clone(), source);
        }
        Some(name)
    }

    /// Rewrites chunk positions in a Lua error message to Wave positions.
    pub(super) fn remap_error(&self, text: &str) -> String {
        let sources = self.sources.borrow();
        error_lines::rewrite(text, |id, line| {
            sources
                .get(&format!("={id}"))
                .map(|s| s.display_position(line))
        })
    }

    pub(super) fn clear_sources(&self) {
        self.sources.borrow_mut().clear();
    }

    pub(super) fn position(&self, lua: &Lua) -> Option<SourcePosition> {
        let sources = self.sources.borrow();
        lua.inspect_stack(1, |caller| {
            let source = caller.source();
            let compiled = sources.get(source.source.as_deref()?)?;
            let line = *compiled.lines.get(caller.current_line()?.checked_sub(1)?)?;
            (line > 0).then(|| SourcePosition {
                path: compiled.path.clone(),
                line,
            })
        })
        .flatten()
    }

    pub(super) fn emit(&self, lua: &Lua, entry: Entry) {
        self.top().borrow_mut().push(entry.at(self.position(lua)));
    }
}
