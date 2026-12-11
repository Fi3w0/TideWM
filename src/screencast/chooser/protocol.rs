//! The screencast chooser protocol, version 1.
//!
//! When the portal asks TideWM for a source and `screencast { chooser_cmd }`
//! is set, TideWM starts that program, writes one [`Request`] as JSON on its
//! stdin and closes it, then reads one [`Response`] line from its stdout.
//! This module is the single source of truth for both shapes. The JSON
//! Schemas in `share/tidewm/chooser/` describe the same fields, and a test
//! keeps the two from drifting apart.
//!
//! It depends on `serde` only so `tidectl` can include it by path and check
//! a chooser script against exactly the rules the compositor applies.
//!
//! The same request and response objects travel over IPC when
//! `screencast { chooser_ipc = true }` is set: the request inside a
//! `screencast-choose` event, the response inside a `screencast-answer`
//! action. Both paths share this module's validation.
//!
//! Everything a chooser sends back is untrusted. [`parse_response`] and
//! [`validate`] are the only way an answer becomes a selection, and a
//! selection is only valid when it names something the request offered.

use std::fmt;

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// The request kind. Reserved so a later protocol can add other questions.
pub const REQUEST_TYPE: &str = "pick-sources";

/// A request larger than this loses windows from the end of its list.
pub const MAX_REQUEST_BYTES: usize = 256 * 1024;
/// The response line, newline included, may not be longer than this.
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024;
pub const MAX_OUTPUTS: usize = 64;
pub const MAX_WINDOWS: usize = 256;
/// Longest title, app id or description sent, in characters.
pub const MAX_TEXT_CHARS: usize = 256;
/// Most selections a response may carry.
pub const MAX_SELECTIONS: usize = 16;
/// Longest region edge, in logical pixels.
pub const MAX_REGION_EDGE: u32 = 32_768;

/// Embedded for `tidectl chooser-schema` and the drift tests.
#[allow(dead_code)]
pub const REQUEST_SCHEMA: &str = include_str!("../../../share/tidewm/chooser/request.schema.json");
#[allow(dead_code)]
pub const RESPONSE_SCHEMA: &str =
    include_str!("../../../share/tidewm/chooser/response.schema.json");
/// A complete request, used by `tidectl chooser-test` and the tests.
#[allow(dead_code)]
pub const SAMPLE_REQUEST: &str =
    include_str!("../../../share/tidewm/chooser/examples/sample-request.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Monitor,
    Window,
    Virtual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorMode {
    Hidden,
    Embedded,
    Metadata,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// The requesting application's id when the portal knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
}

/// Whether the choice can be remembered across sessions, and the toggle
/// default a chooser should show. When `supported` is false
/// (`screencast { restore = false }`), a chooser should hide its toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remember {
    pub supported: bool,
    pub default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    pub name: String,
    pub description: String,
    pub make: String,
    pub model: String,
    pub width: u32,
    pub height: u32,
    /// Refresh rate in millihertz (59951 is 59.951 Hz), when the output has
    /// a usable mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_mhz: Option<u32>,
    pub scale: f64,
    pub x: i32,
    pub y: i32,
    pub focused: bool,
    pub pointer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    /// The window id `tidectl windows` reports as `window_id`.
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    pub title: String,
    /// Size of the stream the window would produce, in pixels.
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<u32>,
    pub focused: bool,
}

/// Size of the virtual display, present only when one is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualDisplay {
    pub width: u32,
    pub height: u32,
}

/// One chosen source. Also the shape of `preselect` in the request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Selection {
    Monitor {
        output: String,
    },
    Window {
        id: u64,
    },
    Virtual,
    /// A rectangle of an offered monitor, in logical pixels from its
    /// top-left corner. The part on the monitor is streamed.
    Region {
        output: String,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub version: u32,
    #[serde(rename = "type")]
    pub kind: String,
    pub app: App,
    pub source_types: Vec<SourceKind>,
    /// Whether more than one selection is accepted: the application asked
    /// for several streams.
    pub multiple: bool,
    /// Whether a `region` of an offered monitor may be selected.
    #[serde(default)]
    pub regions: bool,
    pub cursor_modes: Vec<CursorMode>,
    pub remember: Remember,
    /// The source a picker should highlight first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preselect: Option<Selection>,
    /// How long TideWM waits for the answer before it kills the chooser.
    pub timeout_ms: u32,
    pub outputs: Vec<OutputInfo>,
    pub windows: Vec<WindowInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtual_display: Option<VirtualDisplay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub version: u32,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub selections: Vec<Selection>,
    /// The state of the chooser's remember toggle. When present, overrides
    /// `screencast.remember_default` for portal restore tokens.
    #[serde(default)]
    pub remember: Option<bool>,
}

/// What a valid response asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Cancelled,
    Selected {
        selections: Vec<Selection>,
        remember: Option<bool>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResponseError {
    NotJson(String),
    Version(u32),
    NoSelection,
    TooMany(usize),
    NotOffered(String),
}

impl fmt::Display for ResponseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotJson(why) => write!(f, "answer is not a valid response: {why}"),
            Self::Version(got) => write!(
                f,
                "answer speaks protocol version {got}, expected {PROTOCOL_VERSION}"
            ),
            Self::NoSelection => f.write_str("answer selects nothing and is not a cancel"),
            Self::TooMany(count) => write!(f, "answer has {count} selections, more than allowed"),
            Self::NotOffered(what) => write!(f, "answer picked {what}, which was not offered"),
        }
    }
}

impl Request {
    /// Whether `selection` names a source this request offered.
    pub fn offers(&self, selection: &Selection) -> bool {
        match selection {
            Selection::Monitor { output } => {
                self.source_types.contains(&SourceKind::Monitor)
                    && self
                        .outputs
                        .iter()
                        .any(|candidate| &candidate.name == output)
            }
            Selection::Window { id } => {
                self.source_types.contains(&SourceKind::Window)
                    && self.windows.iter().any(|candidate| candidate.id == *id)
            }
            Selection::Virtual => {
                self.source_types.contains(&SourceKind::Virtual) && self.virtual_display.is_some()
            }
            Selection::Region {
                output,
                x,
                y,
                width,
                height,
            } => {
                let edge = 1..=MAX_REGION_EDGE;
                self.regions
                    && self.source_types.contains(&SourceKind::Monitor)
                    && edge.contains(width)
                    && edge.contains(height)
                    && self
                        .outputs
                        .iter()
                        .find(|candidate| &candidate.name == output)
                        .is_some_and(|candidate| {
                            region_overlaps(candidate, *x, *y, *width, *height)
                        })
            }
        }
    }

    /// Applies the size limits and serializes. Lists are capped, text is
    /// cut to [`MAX_TEXT_CHARS`], and windows are dropped from the end until
    /// the JSON fits [`MAX_REQUEST_BYTES`]. A dropped window is no longer
    /// offered, so a response cannot select it.
    pub fn encode(&mut self) -> Vec<u8> {
        self.encode_within(MAX_REQUEST_BYTES)
    }

    /// [`Self::encode`] with a smaller byte budget, for delivery paths that
    /// carry the request inside a larger message.
    pub fn encode_within(&mut self, limit: usize) -> Vec<u8> {
        self.outputs.truncate(MAX_OUTPUTS);
        self.windows.truncate(MAX_WINDOWS);
        for output in &mut self.outputs {
            for text in [&mut output.description, &mut output.make, &mut output.model] {
                cut(text);
            }
        }
        for window in &mut self.windows {
            cut(&mut window.title);
            if let Some(app_id) = &mut window.app_id {
                cut(app_id);
            }
        }
        loop {
            let bytes = serde_json::to_vec(&self).expect("request serializes");
            if bytes.len() <= limit || self.windows.pop().is_none() {
                return bytes;
            }
        }
    }
}

/// Whether a region overlaps `output`'s logical area (its pixel size over
/// its scale).
fn region_overlaps(output: &OutputInfo, x: i32, y: i32, width: u32, height: u32) -> bool {
    let scale = Some(output.scale)
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .unwrap_or(1.0);
    let (x, y) = (f64::from(x), f64::from(y));
    x < f64::from(output.width) / scale
        && y < f64::from(output.height) / scale
        && x + f64::from(width) > 0.0
        && y + f64::from(height) > 0.0
}

fn cut(text: &mut String) {
    if let Some((index, _)) = text.char_indices().nth(MAX_TEXT_CHARS) {
        text.truncate(index);
    }
}

/// Parses one response line.
pub fn parse_response(line: &str) -> Result<Response, ResponseError> {
    serde_json::from_str(line.trim()).map_err(|err| ResponseError::NotJson(err.to_string()))
}

/// Checks a parsed response against the request it answers. A cancel is
/// always valid. Anything else must carry the right version and select only
/// offered sources, at most one unless the request allowed more.
pub fn validate(request: &Request, response: Response) -> Result<Verdict, ResponseError> {
    if response.version != PROTOCOL_VERSION {
        return Err(ResponseError::Version(response.version));
    }
    if response.cancelled {
        return Ok(Verdict::Cancelled);
    }
    let count = response.selections.len();
    if count == 0 {
        return Err(ResponseError::NoSelection);
    }
    if count > MAX_SELECTIONS || (count > 1 && !request.multiple) {
        return Err(ResponseError::TooMany(count));
    }
    let mut chosen: Vec<Selection> = Vec::with_capacity(count);
    for selection in response.selections {
        if !request.offers(&selection) {
            return Err(ResponseError::NotOffered(describe(&selection)));
        }
        if !chosen.contains(&selection) {
            chosen.push(selection);
        }
    }
    Ok(Verdict::Selected {
        selections: chosen,
        remember: response.remember,
    })
}

/// A selection as a short phrase for a log line. Output names and ids are
/// clamped so a hostile answer cannot flood the log.
fn describe(selection: &Selection) -> String {
    match selection {
        Selection::Monitor { output } => {
            let name: String = output.chars().take(64).collect();
            format!("monitor {name:?}")
        }
        Selection::Window { id } => format!("window {id}"),
        Selection::Virtual => "the virtual display".to_string(),
        Selection::Region { output, .. } => {
            let name: String = output.chars().take(64).collect();
            format!("a region of monitor {name:?}")
        }
    }
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
