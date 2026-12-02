//! Map Lua registration calls back to their original Wave lines.
use std::{cell::RefCell, collections::HashMap, fmt, path::Path, rc::Rc, sync::Arc};

use mlua::Lua;

use super::super::waves::{Entry, SourcePosition};

#[derive(Default)]
pub(super) struct Emitter {
    text: String,
    lines: Vec<usize>,
    source_line: usize,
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

struct CompiledSource {
    path: Arc<std::path::PathBuf>,
    lines: Vec<usize>,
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

    pub(super) fn register_source(
        &self,
        chunk_name: String,
        path: &Path,
        emitter: Emitter,
    ) -> String {
        self.sources.borrow_mut().insert(
            chunk_name,
            CompiledSource {
                path: Arc::new(path.to_path_buf()),
                lines: emitter.lines,
            },
        );
        emitter.text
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
