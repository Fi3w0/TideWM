use std::{fmt, path::PathBuf, sync::Arc};

use super::Entry;

#[derive(Clone, Debug)]
pub(crate) struct SourcePosition {
    pub(crate) path: Arc<PathBuf>,
    pub(crate) line: usize,
}

impl fmt::Display for SourcePosition {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}", self.path.display(), self.line)
    }
}

impl Entry {
    pub(crate) fn at(self, source: Option<SourcePosition>) -> Self {
        match source {
            Some(source) => Self::Located(Box::new(self), source),
            None => self,
        }
    }

    pub(crate) fn kind(&self) -> &Self {
        match self {
            Self::Located(entry, _) => entry.kind(),
            entry => entry,
        }
    }

    pub(super) fn kind_mut(&mut self) -> &mut Self {
        match self {
            Self::Located(entry, _) => entry.kind_mut(),
            entry => entry,
        }
    }

    pub(crate) fn source(&self) -> Option<&SourcePosition> {
        match self {
            Self::Located(_, source) => Some(source),
            _ => None,
        }
    }
}

// Source positions do not affect reload diffs or the meaning of an entry.
impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        match (self.kind(), other.kind()) {
            (Self::Assign(k, v), Self::Assign(other_k, other_v))
            | (Self::VarDef(k, v), Self::VarDef(other_k, other_v))
            | (Self::Bind(k, v), Self::Bind(other_k, other_v))
            | (Self::Handler(k, v), Self::Handler(other_k, other_v)) => {
                (k, v) == (other_k, other_v)
            }
            (Self::Include(path), Self::Include(other_path)) => path == other_path,
            (Self::Block(k, h, body), Self::Block(other_k, other_h, other_body)) => {
                (k, h, body) == (other_k, other_h, other_body)
            }
            _ => false,
        }
    }
}
