//! Welcome card shown while `show_welcome_hint` is enabled and no real
//! window is mapped ("Tide chart" design): a deep-water sidebar with the
//! greeting, and on the right the first actions with the tools found on
//! this machine, the most useful keys, where the docs are, and a first
//! config edit. Content comes from the live config (binds, detected tools,
//! config path). The layout is built once in logical pixels on load/reload
//! and rasterized on the CPU once per output scale; render call sites decide
//! visibility from live config and Space state.

use std::cell::RefCell;

use fontdue::Font;
use smithay::{
    backend::allocator::Fourcc,
    backend::renderer::element::{
        memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
        Kind,
    },
    backend::renderer::gles::GlesRenderer,
    input::keyboard::{xkb, Keysym},
    utils::{Physical, Rectangle, Size, Transform},
};

use crate::config::{Action, Config, Direction, Keybind, Mods, WorkspaceRef};

type Rgb = (u8, u8, u8);

const NAVY: Rgb = (16, 28, 43);
const CARD_LINE: Rgb = (43, 74, 98);
const SIDE_STOPS: [Rgb; 3] = [(15, 74, 99), (12, 42, 66), (10, 26, 46)];
const TEXT: Rgb = (230, 237, 243);
const ACCENT: Rgb = (123, 224, 245);
const SIDE_TEXT: Rgb = (185, 212, 226);
const SIDE_DIM: Rgb = (143, 178, 196);
const SIDE_RULE: Rgb = (44, 66, 84);
const KEY: Rgb = (92, 198, 230);
const CYAN: Rgb = (62, 196, 224);
const PILL_TEXT: Rgb = (6, 34, 43);
const LABEL: Rgb = (159, 179, 200);
const WARN: Rgb = (227, 184, 102);
const WARN_LINE: Rgb = (107, 90, 52);
const WARN_BG: Rgb = (27, 36, 46);
const FIX: Rgb = (185, 197, 209);
const DIM_KEY: Rgb = (138, 133, 118);
const STEP_BG: Rgb = (13, 26, 41);
const STEP_LINE: Rgb = (31, 58, 80);
const ROW_LINE: Rgb = (26, 43, 61);
const DOCS_LINE: Rgb = (42, 67, 88);
const BOX_BG: Rgb = (13, 25, 40);
const BOX_LINE: Rgb = (36, 52, 73);

/// Card geometry in logical pixels.
const CARD_W: f32 = 880.0;
const SIDE_W: f32 = 270.0;
const RADIUS: f32 = 20.0;
const MAIN_X: f32 = SIDE_W + 28.0;
const MAIN_W: f32 = CARD_W - SIDE_W - 56.0;
/// Smallest gap kept between the card and the output edge.
const MARGIN: f32 = 24.0;
/// Below this shrink factor the key lists are dropped instead.
const MIN_FULL_FIT: f32 = 0.8;
/// Rasterized buffers kept at once (one per output scale in use).
const MAX_CACHED: usize = 4;

const DOCS_URL: &str = "github.com/Fi3w0/TideWM";

/// In H J K L order.
const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Down,
    Direction::Up,
    Direction::Right,
];

/// (draw scale in thousandths, full layout?) and the buffer with its size.
type CacheEntry = ((u32, bool), MemoryRenderBuffer, (i32, i32));

pub struct WelcomeHint {
    full: Layout,
    /// Without the key lists, for outputs too short for `full`.
    compact: Layout,
    cache: RefCell<Vec<CacheEntry>>,
}

/// Largest ARGB buffer `rasterize` will allocate for a single welcome card
/// (64 MiB). Guards against an extreme output scale causing OOM or integer
/// overflow in `w * h * 4`.
const MAX_RASTER_BYTES: i64 = 64 * 1024 * 1024;

/// Clamps `output_scale` to a sane range and computes `(scale, draw_scale, use_full)`.
fn draw_scale_for_output(
    output_size: Size<i32, Physical>,
    output_scale: f64,
    full_height: f32,
    compact_height: f32,
) -> (f32, f32, bool) {
    let scale = if output_scale.is_finite() {
        output_scale.clamp(0.1, 16.0) as f32
    } else {
        1.0
    };
    let logical_w = output_size.w as f32 / scale;
    let logical_h = output_size.h as f32 / scale;
    let fit = |height: f32| {
        ((logical_w - 2.0 * MARGIN) / CARD_W)
            .min((logical_h - 2.0 * MARGIN) / height)
            .clamp(0.25, 1.0)
    };
    // Shrink the full card a little before dropping its key lists.
    let use_full = fit(full_height) >= MIN_FULL_FIT;
    let height = if use_full {
        full_height
    } else {
        compact_height
    };
    let draw_scale = scale * fit(height);
    (scale, draw_scale, use_full)
}

impl WelcomeHint {
    pub fn build(config: &Config) -> Self {
        let content = WelcomeContent::new(
            &config.terminal,
            &config.keybinds,
            &Config::path(),
            &crate::tools::is_installed,
        );
        let font = crate::toast::font();
        Self {
            full: layout(&content, font, true),
            compact: layout(&content, font, false),
            cache: RefCell::new(Vec::new()),
        }
    }

    /// Centered on the output, shrunk (lists first, then the whole card)
    /// so it always fits, and drawn at the output's scale so text stays
    /// sharp at fractional scales.
    pub fn render_element(
        &self,
        renderer: &mut GlesRenderer,
        output_size: Size<i32, Physical>,
        output_scale: f64,
    ) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
        let (scale, draw_scale, use_full) = draw_scale_for_output(
            output_size,
            output_scale,
            self.full.height,
            self.compact.height,
        );
        let layout = if use_full { &self.full } else { &self.compact };
        let key = ((draw_scale * 1000.0).round() as u32, use_full);

        let mut cache = self.cache.borrow_mut();
        if !cache.iter().any(|(k, _, _)| *k == key) {
            if cache.len() >= MAX_CACHED {
                cache.remove(0);
            }
            let (pixels, w, h) = rasterize(layout, crate::toast::font(), draw_scale);
            let buffer = MemoryRenderBuffer::from_slice(
                &pixels,
                Fourcc::Argb8888,
                (w, h),
                1,
                Transform::Normal,
                None,
            );
            cache.push((key, buffer, (w, h)));
        }
        let (_, buffer, (w, h)) = cache.iter().find(|(k, _, _)| *k == key)?;
        let location = (
            ((output_size.w - w) / 2) as f64,
            ((output_size.h - h) / 2) as f64,
        );
        // The buffer already holds physical pixels: sample all of it (src
        // in buffer pixels at buffer scale 1) into a logical size that maps
        // back to those pixels, so the renderer does not scale it again.
        let logical = Size::from((
            (*w as f32 / scale).round() as i32,
            (*h as f32 / scale).round() as i32,
        ));
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            location,
            buffer,
            None,
            Some(Rectangle::from_size((*w as f64, *h as f64).into())),
            Some(logical),
            Kind::Unspecified,
        )
        .ok()
    }
}

// ---------------------------------------------------------------- content

#[derive(Debug, Clone, PartialEq)]
enum Tool {
    Found(String),
    /// Only the xterm fallback: it works, but the card suggests a nicer one.
    OnlyXterm,
    Missing,
}

/// One of the two big "first action" rows.
#[derive(Debug, Clone, PartialEq)]
struct StartRow {
    /// Empty when nothing is bound.
    keys: String,
    tool: Tool,
    /// Bound to something other than the shipped key.
    yours: bool,
}

/// Card text derived from the live config. Binds are looked up, never
/// assumed, so a rebound or removed action shows what is actually pressed.
#[derive(Debug)]
struct WelcomeContent {
    terminal: StartRow,
    /// `None` when no bind runs a known launcher.
    launcher: Option<StartRow>,
    windows: Vec<(String, &'static str)>,
    workspaces: Vec<(String, &'static str)>,
    /// (keys, what, tool) for screenshot, volume and brightness keys whose
    /// tool is installed.
    extras: Vec<(&'static str, &'static str, String)>,
    /// The `Super+/` bind, when one exists.
    all_binds: Option<String>,
    config_path: String,
    config_dir: String,
    config_file: String,
    editor: Option<&'static str>,
}

impl WelcomeContent {
    fn new(
        terminal: &str,
        keybinds: &[Keybind],
        path: &std::path::Path,
        installed: &dyn Fn(&str) -> bool,
    ) -> Self {
        let bound = |pred: &dyn Fn(&Action) -> bool| keybinds.iter().find(|b| pred(&b.action));
        let keys_of = |bind: Option<&Keybind>| bind.map(format_keybind).unwrap_or_default();

        let terminal_program = program_name(terminal);
        let terminal_bind = bound(&|a| matches!(a, Action::SpawnTerminal)).or_else(|| {
            bound(&|a| {
                matches!(a, Action::Spawn(cmd)
                    if terminal_program.is_some() && program_name(cmd) == terminal_program)
            })
        });
        let terminal_keys = keys_of(terminal_bind);
        let terminal = StartRow {
            yours: !terminal_keys.is_empty() && terminal_keys != "Super+Return",
            keys: terminal_keys,
            tool: match terminal_program {
                Some(_) if !installed(terminal) => Tool::Missing,
                Some("xterm") => Tool::OnlyXterm,
                Some(name) => Tool::Found(name.to_string()),
                None => Tool::Missing,
            },
        };

        let launcher = keybinds.iter().find_map(|bind| match &bind.action {
            Action::Spawn(cmd) => program_name(cmd)
                .filter(|program| crate::tools::LAUNCHERS.contains(program))
                .map(|program| {
                    let keys = format_keybind(bind);
                    StartRow {
                        yours: keys != "Super+D",
                        keys,
                        tool: if installed(cmd) {
                            Tool::Found(program.to_string())
                        } else {
                            Tool::Missing
                        },
                    }
                }),
            _ => None,
        });

        let focus =
            DIRECTIONS.map(|d| bound(&|a| matches!(a, Action::FocusDirection(x) if *x == d)));
        let swap = DIRECTIONS.map(|d| bound(&|a| matches!(a, Action::SwapDirection(x) if *x == d)));
        let workspace = |n: u32, send: bool| {
            bound(&move |a| match a {
                Action::SwitchWorkspace(WorkspaceRef::Number(x)) => !send && *x == n,
                Action::MoveToWorkspace(WorkspaceRef::Number(x)) => send && *x == n,
                _ => false,
            })
        };
        let keep = |rows: [(&'static str, String); 4]| {
            rows.into_iter()
                .filter(|(_, keys)| !keys.is_empty())
                .map(|(what, keys)| (keys, what))
                .collect::<Vec<_>>()
        };
        let windows = keep([
            ("focus", group(&focus, " ")),
            ("move", group(&swap, " ")),
            (
                "fullscreen",
                keys_of(bound(&|a| matches!(a, Action::ToggleFullscreen))),
            ),
            (
                "close",
                keys_of(bound(&|a| matches!(a, Action::CloseWindow))),
            ),
        ]);
        let workspaces = keep([
            (
                "go to",
                group(&[workspace(1, false), workspace(10, false)], "…"),
            ),
            (
                "send window",
                group(&[workspace(1, true), workspace(10, true)], "…"),
            ),
            (
                "overview",
                keys_of(bound(&|a| matches!(a, Action::ToggleOverview))),
            ),
            ("log out", keys_of(bound(&|a| matches!(a, Action::Quit)))),
        ]);

        let plain_key = |name: &str, mods: Mods| {
            let sym = xkb::keysym_from_name(name, xkb::KEYSYM_NO_FLAGS);
            keybinds
                .iter()
                .find(|b| b.keysym == sym && b.mods == mods && b.held_keysyms.is_empty())
        };
        let extras = [
            ("Print", "Print", "screenshot"),
            ("XF86AudioRaiseVolume", "Volume keys", "volume"),
            ("XF86MonBrightnessUp", "Brightness keys", "brightness"),
        ]
        .into_iter()
        .filter_map(
            |(sym, keys, what)| match &plain_key(sym, Mods::default())?.action {
                Action::Spawn(cmd) if installed(cmd) => {
                    Some((keys, what, program_name(cmd)?.to_string()))
                }
                _ => None,
            },
        )
        .collect();
        let super_only = Mods {
            logo: true,
            ..Default::default()
        };

        Self {
            terminal,
            launcher,
            windows,
            workspaces,
            extras,
            all_binds: plain_key("slash", super_only).map(format_keybind),
            config_path: home_relative(path),
            config_dir: path.parent().map(home_relative).unwrap_or_default(),
            config_file: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            editor: ["nano", "vim", "vi"]
                .into_iter()
                .find(|editor| installed(editor)),
        }
    }
}

/// `Super+H J K L` when every bind exists and shares its modifiers, else
/// the first bind's keys alone.
fn group(binds: &[Option<&Keybind>], separator: &str) -> String {
    let Some(first) = binds.iter().flatten().next() else {
        return String::new();
    };
    let shared = binds
        .iter()
        .all(|b| b.is_some_and(|b| b.mods == first.mods && b.held_keysyms == first.held_keysyms));
    if !shared {
        return format_keybind(first);
    }
    let keys: Vec<String> = binds.iter().flatten().map(|b| key_name(b.keysym)).collect();
    modifier_prefix(first) + &keys.join(separator)
}

/// Basename of a command's program, so `spawn:/usr/bin/kitty -1` matches
/// `terminal = kitty`.
fn program_name(cmd: &str) -> Option<&str> {
    let program = cmd.split_whitespace().next()?;
    program.rsplit('/').next().filter(|name| !name.is_empty())
}

fn modifier_prefix(bind: &Keybind) -> String {
    let mut out = String::new();
    for (held, name) in [
        (bind.mods.logo, "Super"),
        (bind.mods.ctrl, "Ctrl"),
        (bind.mods.alt, "Alt"),
        (bind.mods.shift, "Shift"),
    ] {
        if held {
            out.push_str(name);
            out.push('+');
        }
    }
    for sym in &bind.held_keysyms {
        out.push_str(&key_name(*sym));
        out.push('+');
    }
    out
}

fn format_keybind(bind: &Keybind) -> String {
    modifier_prefix(bind) + &key_name(bind.keysym)
}

/// `H`, `Return`, `Space`, `/`.
fn key_name(keysym: Keysym) -> String {
    let name = xkb::keysym_get_name(keysym);
    if name == "slash" {
        return "/".into();
    }
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if name.chars().count() == 1 => first.to_uppercase().collect(),
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => name,
    }
}

fn home_relative(path: &std::path::Path) -> String {
    if let Some(home) = std::env::var_os("HOME") {
        if let Ok(rest) = path.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    }
    path.display().to_string()
}

// ---------------------------------------------------------------- layout

#[derive(Debug)]
enum Op {
    Rect {
        rect: (f32, f32, f32, f32),
        radius: f32,
        fill: Rgb,
        line: Option<Rgb>,
    },
    Text {
        x: f32,
        baseline: f32,
        size: f32,
        rgb: Rgb,
        bold: bool,
        text: String,
    },
}

#[derive(Debug)]
struct Layout {
    ops: Vec<Op>,
    height: f32,
}

fn text_width(font: &Font, text: &str, size: f32) -> f32 {
    text.chars()
        .map(|ch| font.metrics(ch, size).advance_width)
        .sum()
}

struct Builder<'a> {
    font: &'a Font,
    ops: Vec<Op>,
    y: f32,
}

impl Builder<'_> {
    fn width(&self, text: &str, size: f32) -> f32 {
        text_width(self.font, text, size)
    }

    fn text(&mut self, x: f32, baseline: f32, size: f32, rgb: Rgb, text: &str) {
        self.ops.push(Op::Text {
            x,
            baseline,
            size,
            rgb,
            bold: false,
            text: text.to_string(),
        });
    }

    fn bold(&mut self, x: f32, baseline: f32, size: f32, rgb: Rgb, text: &str) {
        self.text(x, baseline, size, rgb, text);
        if let Some(Op::Text { bold, .. }) = self.ops.last_mut() {
            *bold = true;
        }
    }

    fn rect(&mut self, rect: (f32, f32, f32, f32), radius: f32, fill: Rgb, line: Option<Rgb>) {
        self.ops.push(Op::Rect {
            rect,
            radius,
            fill,
            line,
        });
    }

    /// Word-wraps colored segments into `width` from the current `y` and
    /// moves `y` below them.
    fn flow(&mut self, x: f32, width: f32, size: f32, segments: &[(&str, Rgb)]) {
        let line_h = (size * 1.45).round();
        let space = self.width(" ", size);
        let mut pen = 0.0;
        let mut baseline = self.y + size;
        for (text, rgb) in segments {
            let words: Vec<String> = text
                .split_whitespace()
                .flat_map(|w| self.fit_word(w, width, size))
                .collect();
            for word in &words {
                let w = self.width(word, size);
                if pen > 0.0 && pen + w > width {
                    pen = 0.0;
                    baseline += line_h;
                }
                self.text(x + pen, baseline, size, *rgb, word);
                pen += w + space;
            }
        }
        self.y = baseline - size + line_h;
    }

    /// A word wider than `width` (a long path) split into pieces that fit.
    fn fit_word(&self, word: &str, width: f32, size: f32) -> Vec<String> {
        let mut pieces = vec![String::new()];
        for c in word.chars() {
            let last = pieces.last_mut().unwrap();
            last.push(c);
            if last.chars().count() > 1 && self.width(last, size) > width {
                last.pop();
                pieces.push(c.to_string());
            }
        }
        pieces
    }

    /// A main-column box drawn behind the ops pushed since `start`.
    fn boxed(&mut self, start: usize, top: f32, h: f32, colors: (Rgb, Rgb), radius: f32) {
        let op = Op::Rect {
            rect: (MAIN_X, top, MAIN_W, h),
            radius,
            fill: colors.0,
            line: Some(colors.1),
        };
        self.ops.insert(start, op);
    }

    /// One "first action" row: label, tool name, optional "your key"
    /// pill, the key on the right, and a fix line when something is off.
    fn step(&mut self, row: &StartRow, label: &str, missing: &str, fix: &str) {
        let start = self.ops.len();
        let top = self.y;
        let absent = row.tool == Tool::Missing;
        let baseline = top + 30.0;
        let label = if absent { missing } else { label };
        let mut x = MAIN_X + 14.0;
        self.bold(x, baseline, 16.0, TEXT, label);
        x += self.width(label, 16.0) + 9.0;
        let tool = match &row.tool {
            Tool::Found(name) => Some((name.as_str(), CYAN)),
            Tool::OnlyXterm => Some(("xterm", WARN)),
            Tool::Missing => None,
        };
        if let Some((name, rgb)) = tool {
            self.text(x, baseline, 13.0, rgb, name);
            x += self.width(name, 13.0) + 9.0;
        }
        if row.yours {
            let w = self.width("YOUR KEY", 10.0) + 10.0;
            self.rect((x, baseline - 12.0, w, 16.0), 4.0, CYAN, None);
            self.text(x + 5.0, baseline - 0.5, 10.0, PILL_TEXT, "YOUR KEY");
        }
        let keys = if row.keys.is_empty() {
            "unbound"
        } else {
            &row.keys
        };
        let w = self.width(keys, 18.0);
        let key_x = MAIN_X + MAIN_W - 14.0 - w;
        let key_rgb = if absent { DIM_KEY } else { KEY };
        self.text(key_x, baseline + 1.0, 18.0, key_rgb, keys);
        if absent {
            self.rect((key_x, baseline - 5.0, w, 1.2), 0.0, DIM_KEY, None);
        }
        self.y = baseline + 12.0;
        if !fix.is_empty() {
            self.flow(MAIN_X + 14.0, MAIN_W - 28.0, 13.5, &[(fix, FIX)]);
            self.y += 4.0;
        }
        let colors = match row.tool {
            Tool::Missing => (WARN_BG, WARN_LINE),
            Tool::OnlyXterm => (STEP_BG, WARN_LINE),
            Tool::Found(_) => (STEP_BG, STEP_LINE),
        };
        let h = self.y - top;
        self.boxed(start, top, h, colors, 12.0);
        self.y = top + h + 10.0;
    }

    /// A titled key list at `self.y`; moves `y` below it.
    fn list(&mut self, x: f32, w: f32, title: &str, rows: &[(String, &str, Option<&str>)]) {
        self.text(x, self.y + 11.0, 11.0, LABEL, title);
        let mut y = self.y + 18.0;
        for (i, (keys, what, tool)) in rows.iter().enumerate() {
            let baseline = y + 18.0;
            self.text(x, baseline, 13.0, KEY, keys);
            let mut right = x + w - self.width(what, 14.0);
            self.text(right, baseline, 14.0, TEXT, what);
            if let Some(tool) = tool {
                right -= self.width(tool, 12.0) + 8.0;
                self.text(right, baseline, 12.0, CYAN, tool);
            }
            if i + 1 < rows.len() {
                self.rect((x, y + 26.0, w, 1.0), 0.0, ROW_LINE, None);
            }
            y += 26.0;
        }
        self.y = y;
    }
}

fn layout(c: &WelcomeContent, font: &Font, lists: bool) -> Layout {
    let mut b = Builder {
        font,
        ops: Vec::new(),
        y: 24.0,
    };

    let terminal_fix = match c.terminal.tool {
        Tool::Missing => "To install one, log out and pick another session, or press Ctrl+Alt+F2 for a text console (TTY), then install foot or kitty.",
        Tool::OnlyXterm => "Only xterm found. Install foot or kitty for a nicer one.",
        Tool::Found(_) => "",
    };
    b.step(
        &c.terminal,
        "Open a terminal",
        "No terminal found",
        terminal_fix,
    );
    if let Some(launcher) = &c.launcher {
        let fix = match launcher.tool {
            Tool::Missing => "Install fuzzel or wofi and this key opens it.",
            _ => "",
        };
        b.step(launcher, "Open an app", "No app launcher found", fix);
    }

    if lists {
        let rows = |items: &[(String, &'static str)]| {
            items
                .iter()
                .map(|(keys, what)| (keys.clone(), *what, None))
                .collect::<Vec<_>>()
        };
        let col_w = (MAIN_W - 26.0) / 2.0;
        let top = b.y + 4.0;
        b.y = top;
        b.list(MAIN_X, col_w, "WINDOWS", &rows(&c.windows));
        let left = b.y;
        b.y = top;
        b.list(
            MAIN_X + col_w + 26.0,
            col_w,
            "WORKSPACES",
            &rows(&c.workspaces),
        );
        b.y = b.y.max(left) + 12.0;
        if !c.extras.is_empty() {
            let extras: Vec<_> = c
                .extras
                .iter()
                .map(|(keys, what, tool)| (keys.to_string(), *what, Some(tool.as_str())))
                .collect();
            b.list(MAIN_X, MAIN_W, "ALSO ON THIS MACHINE", &extras);
            b.y += 12.0;
        }
    }

    if let Some(keys) = &c.all_binds {
        b.flow(
            MAIN_X,
            MAIN_W,
            14.0,
            &[(keys, KEY), ("shows every keybind any time.", LABEL)],
        );
        b.y += 6.0;
    }

    b.rect((MAIN_X, b.y + 4.0, MAIN_W, 1.0), 0.0, DOCS_LINE, None);
    b.text(MAIN_X, b.y + 30.0, 11.0, LABEL, "MAKE IT YOURS");
    let url_baseline = b.y + 56.0;
    b.text(MAIN_X, url_baseline, 18.0, ACCENT, DOCS_URL);
    let url_w = b.width(DOCS_URL, 18.0);
    b.rect((MAIN_X, url_baseline + 5.0, url_w, 2.0), 0.0, CYAN, None);
    b.y = url_baseline + 14.0;
    b.flow(
        MAIN_X,
        MAIN_W,
        14.0,
        &[
            (
                "Read the docs to learn how to add binds and settings. Your config is",
                LABEL,
            ),
            (&c.config_path, KEY),
            ("and changes apply when you save.", LABEL),
        ],
    );

    // "Your first edit" box.
    let start = b.ops.len();
    let top = b.y + 12.0;
    b.text(MAIN_X + 14.0, top + 22.0, 11.0, LABEL, "YOUR FIRST EDIT");
    b.y = top + 32.0;
    let cd = format!("cd {}", c.config_dir);
    let open = c.editor.map(|editor| format!("{editor} {}", c.config_file));
    let steps: [Vec<(&str, Rgb)>; 4] = [
        if c.terminal.keys.is_empty() {
            vec![("Open a terminal.", TEXT)]
        } else {
            vec![
                ("Press", TEXT),
                (&c.terminal.keys, KEY),
                ("to open a terminal.", TEXT),
            ]
        },
        vec![("Type", TEXT), (&cd, KEY), ("and press Enter.", TEXT)],
        match &open {
            Some(open) => vec![("Type", TEXT), (open, KEY), ("and press Enter.", TEXT)],
            None => vec![
                ("Open", TEXT),
                (&c.config_file, KEY),
                ("in any text editor.", TEXT),
            ],
        },
        if c.editor == Some("nano") {
            vec![
                ("Change something and save", TEXT),
                ("(Ctrl+O, Enter, Ctrl+X in nano).", LABEL),
                ("TideWM applies it right away.", TEXT),
            ]
        } else {
            vec![(
                "Change something and save. TideWM applies it right away.",
                TEXT,
            )]
        },
    ];
    for (i, segments) in steps.iter().enumerate() {
        b.text(MAIN_X + 14.0, b.y + 14.0, 14.0, CYAN, &(i + 1).to_string());
        b.flow(MAIN_X + 32.0, MAIN_W - 46.0, 14.0, segments);
        b.y += 2.0;
    }
    let h = b.y - top + 8.0;
    b.boxed(start, top, h, (BOX_BG, BOX_LINE), 10.0);
    let main_bottom = top + h + 24.0;

    // Sidebar: greeting at the top, the hiding note at the bottom.
    let mut side = Builder {
        font,
        ops: Vec::new(),
        y: 120.0,
    };
    side.bold(24.0, 62.0, 34.0, TEXT, "Welcome");
    side.bold(24.0, 100.0, 34.0, ACCENT, "aboard");
    side.flow(
        24.0,
        SIDE_W - 48.0,
        15.0,
        &[(
            "TideWM is a Wayland desktop that arranges your windows three ways, and you can switch between them live.",
            SIDE_TEXT,
        )],
    );
    let height = main_bottom.max(side.y + 110.0).ceil();
    let first = side.ops.len();
    side.y = 0.0;
    side.flow(
        24.0,
        SIDE_W - 48.0,
        13.0,
        &[("This card hides when you open your first window.", SIDE_DIM)],
    );
    let shift = height - 26.0 - side.y;
    for op in &mut side.ops[first..] {
        if let Op::Text { baseline, .. } = op {
            *baseline += shift;
        }
    }
    side.rect(
        (24.0, shift - 14.0, SIDE_W - 48.0, 1.0),
        0.0,
        SIDE_RULE,
        None,
    );

    let mut ops = b.ops;
    ops.extend(side.ops);
    Layout { ops, height }
}

// ---------------------------------------------------------------- raster

/// Coverage of a rounded rectangle at pixel (`px`, `py`), sampled at the
/// pixel center.
fn coverage(px: i32, py: i32, (x, y, w, h): (f32, f32, f32, f32), radius: f32) -> f32 {
    let fx = px as f32 + 0.5 - (x + w / 2.0);
    let fy = py as f32 + 0.5 - (y + h / 2.0);
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let dx = fx.abs() - (w / 2.0 - r);
    let dy = fy.abs() - (h / 2.0 - r);
    let outside = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
    (0.5 - outside).clamp(0.0, 1.0)
}

/// Blends an opaque color with alpha `a` over premultiplied ARGB.
fn blend(pixels: &mut [u8], i: usize, (r, g, b): Rgb, a: f32) {
    if a <= 0.0 {
        return;
    }
    for (channel, value) in [(0, b), (1, g), (2, r), (3, 255)] {
        let dst = pixels[i + channel] as f32;
        pixels[i + channel] = (value as f32 * a + dst * (1.0 - a)).round() as u8;
    }
}

/// Fills a rounded rectangle, with an optional `(color, thickness)` border.
fn paint_rect(
    pixels: &mut [u8],
    (cw, ch): (i32, i32),
    rect: (f32, f32, f32, f32),
    radius: f32,
    fill: Option<Rgb>,
    line: Option<(Rgb, f32)>,
) {
    let (x, y, w, h) = rect;
    for py in (y.floor() as i32).max(0)..((y + h).ceil() as i32).min(ch) {
        for px in (x.floor() as i32).max(0)..((x + w).ceil() as i32).min(cw) {
            let outer = coverage(px, py, rect, radius);
            if outer <= 0.0 {
                continue;
            }
            let i = ((py * cw + px) * 4) as usize;
            let inner = match line {
                Some((_, t)) => {
                    let inset = (x + t, y + t, w - 2.0 * t, h - 2.0 * t);
                    coverage(px, py, inset, radius - t)
                }
                None => outer,
            };
            if let Some(rgb) = fill {
                blend(pixels, i, rgb, inner);
            }
            if let Some((rgb, _)) = line {
                blend(pixels, i, rgb, outer - inner);
            }
        }
    }
}

fn draw_text(
    pixels: &mut [u8],
    (cw, ch): (i32, i32),
    font: &Font,
    text: &str,
    (x, baseline): (f32, f32),
    size: f32,
    rgb: Rgb,
) {
    let mut pen = x;
    for c in text.chars() {
        let (metrics, bitmap) = font.rasterize(c, size);
        let gx0 = (pen + metrics.xmin as f32).round() as i32;
        let gy0 = (baseline - metrics.ymin as f32 - metrics.height as f32).round() as i32;
        for gy in 0..metrics.height {
            for gx in 0..metrics.width {
                let alpha = bitmap[gy * metrics.width + gx];
                let (px, py) = (gx0 + gx as i32, gy0 + gy as i32);
                if alpha == 0 || px < 0 || py < 0 || px >= cw || py >= ch {
                    continue;
                }
                let i = ((py * cw + px) * 4) as usize;
                blend(pixels, i, rgb, alpha as f32 / 255.0);
            }
        }
        pen += metrics.advance_width;
    }
}

/// Draws `layout` at `scale` physical pixels per logical pixel into a
/// premultiplied ARGB buffer.
fn rasterize(layout: &Layout, font: &Font, scale: f32) -> (Vec<u8>, i32, i32) {
    if !scale.is_finite() || scale <= 0.0 {
        return (vec![0u8; 4], 1, 1);
    }
    let w_f = (CARD_W * scale).ceil();
    let h_f = (layout.height * scale).ceil();
    if !w_f.is_finite()
        || !h_f.is_finite()
        || w_f <= 0.0
        || h_f <= 0.0
        || w_f > i32::MAX as f32
        || h_f > i32::MAX as f32
    {
        return (vec![0u8; 4], 1, 1);
    }
    let w = w_f as i32;
    let h = h_f as i32;
    let Some(bytes) = (w as i64)
        .checked_mul(h as i64)
        .and_then(|area| area.checked_mul(4))
        .filter(|&bytes| bytes > 0 && bytes <= MAX_RASTER_BYTES)
    else {
        return (vec![0u8; 4], 1, 1);
    };
    let canvas = (w, h);
    let card = (0.0, 0.0, w as f32, h as f32);
    let mut pixels = vec![0u8; bytes as usize];
    for py in 0..h {
        // Three-stop vertical gradient for the sidebar.
        let t = py as f32 / h as f32;
        let (from, to, k) = if t < 0.55 {
            (SIDE_STOPS[0], SIDE_STOPS[1], t / 0.55)
        } else {
            (SIDE_STOPS[1], SIDE_STOPS[2], (t - 0.55) / 0.45)
        };
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k) as u8;
        let side = (mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2));
        for px in 0..w {
            let rgb = if (px as f32) < SIDE_W * scale {
                side
            } else {
                NAVY
            };
            let a = coverage(px, py, card, RADIUS * scale);
            blend(&mut pixels, ((py * w + px) * 4) as usize, rgb, a);
        }
    }
    let border = scale.max(1.0);
    paint_rect(
        &mut pixels,
        canvas,
        card,
        RADIUS * scale,
        None,
        Some((CARD_LINE, border)),
    );

    for op in &layout.ops {
        match op {
            Op::Rect {
                rect: (x, y, rw, rh),
                radius,
                fill,
                line,
            } => {
                let rect = (x * scale, y * scale, rw * scale, (rh * scale).max(1.0));
                let line = line.map(|rgb| (rgb, border));
                paint_rect(&mut pixels, canvas, rect, radius * scale, Some(*fill), line);
            }
            Op::Text {
                x,
                baseline,
                size,
                rgb,
                bold,
                text,
            } => {
                let at = (x * scale, baseline * scale);
                draw_text(&mut pixels, canvas, font, text, at, size * scale, *rgb);
                if *bold {
                    // A second pass a fraction of a pixel over: the one
                    // bundled font has no bold face.
                    let at = (at.0 + 0.6 * scale, at.1);
                    draw_text(&mut pixels, canvas, font, text, at, size * scale, *rgb);
                }
            }
        }
    }
    (pixels, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOGO: Mods = Mods {
        logo: true,
        ctrl: false,
        alt: false,
        shift: false,
    };

    fn bind(mods: Mods, key: &str, action: Action) -> Keybind {
        Keybind {
            mods,
            held_keysyms: Vec::new(),
            keysym: xkb::keysym_from_name(key, xkb::KEYSYM_CASE_INSENSITIVE),
            action,
            combo: String::new(),
            action_text: String::new(),
        }
    }

    fn shipped() -> Vec<Keybind> {
        let shift = Mods {
            shift: true,
            ..LOGO
        };
        let plain = Mods::default();
        let mut binds = vec![
            bind(LOGO, "Return", Action::SpawnTerminal),
            bind(LOGO, "d", Action::Spawn("fuzzel".into())),
            bind(LOGO, "q", Action::CloseWindow),
            bind(shift, "q", Action::Quit),
            bind(LOGO, "f", Action::ToggleFullscreen),
            bind(LOGO, "o", Action::ToggleOverview),
            bind(plain, "Print", Action::Spawn("grim".into())),
            bind(
                plain,
                "XF86AudioRaiseVolume",
                Action::Spawn("wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+".into()),
            ),
            bind(
                plain,
                "XF86MonBrightnessUp",
                Action::Spawn("brightnessctl set 5%+".into()),
            ),
        ];
        for (key, dir) in ["h", "j", "k", "l"].into_iter().zip(DIRECTIONS) {
            binds.push(bind(LOGO, key, Action::FocusDirection(dir)));
            binds.push(bind(shift, key, Action::SwapDirection(dir)));
        }
        for n in 1..=10u32 {
            let key = (n % 10).to_string();
            let number = WorkspaceRef::Number(n);
            binds.push(bind(LOGO, &key, Action::SwitchWorkspace(number.clone())));
            binds.push(bind(shift, &key, Action::MoveToWorkspace(number)));
        }
        binds
    }

    fn content(terminal: &str, binds: &[Keybind], installed: &[&str]) -> WelcomeContent {
        let installed = |cmd: &str| program_name(cmd).is_some_and(|p| installed.contains(&p));
        WelcomeContent::new(
            terminal,
            binds,
            std::path::Path::new("/etc/tide/config.wave"),
            &installed,
        )
    }

    /// Every text op stays inside its column of the card, in both layouts.
    fn assert_fits(c: &WelcomeContent) {
        let font = crate::toast::font();
        for lists in [true, false] {
            let layout = layout(c, font, lists);
            for op in &layout.ops {
                if let Op::Text {
                    x,
                    baseline,
                    size,
                    text,
                    ..
                } = op
                {
                    let right = x + text_width(font, text, *size);
                    let limit = if *x < SIDE_W {
                        SIDE_W - 12.0
                    } else {
                        CARD_W - 12.0
                    };
                    assert!(right <= limit, "{text:?} ends at {right}");
                    assert!(
                        *baseline <= layout.height - 8.0,
                        "{text:?} is below the card"
                    );
                }
            }
        }
    }

    #[test]
    fn everything_found_names_each_tool() {
        let c = content(
            "kitty",
            &shipped(),
            &["kitty", "fuzzel", "grim", "wpctl", "nano"],
        );
        assert_eq!(
            c.terminal,
            StartRow {
                keys: "Super+Return".into(),
                tool: Tool::Found("kitty".into()),
                yours: false,
            }
        );
        let launcher = c.launcher.as_ref().unwrap();
        assert_eq!(launcher.tool, Tool::Found("fuzzel".into()));
        assert_eq!(c.windows[0], ("Super+H J K L".into(), "focus"));
        assert_eq!(c.windows[1], ("Super+Shift+H J K L".into(), "move"));
        assert_eq!(c.workspaces[0], ("Super+1…0".into(), "go to"));
        assert_eq!(c.workspaces[3], ("Super+Shift+Q".into(), "log out"));
        assert_eq!(
            c.extras,
            vec![
                ("Print", "screenshot", "grim".to_string()),
                ("Volume keys", "volume", "wpctl".to_string()),
            ]
        );
        // No Super+/ bind, so no line about it.
        assert_eq!(c.all_binds, None);
        assert_eq!(c.config_path, "/etc/tide/config.wave");
        assert_eq!(c.config_dir, "/etc/tide");
        assert_eq!(c.editor, Some("nano"));
        assert_fits(&c);
    }

    #[test]
    fn missing_launcher_and_xterm_only() {
        let c = content("xterm", &shipped(), &["xterm", "vi"]);
        assert_eq!(c.terminal.tool, Tool::OnlyXterm);
        assert_eq!(c.launcher.as_ref().unwrap().tool, Tool::Missing);
        assert!(c.extras.is_empty());
        assert_eq!(c.editor, Some("vi"));
        assert_fits(&c);
    }

    #[test]
    fn no_terminal_and_no_editor() {
        let c = content("xterm", &shipped(), &[]);
        assert_eq!(c.terminal.tool, Tool::Missing);
        assert_eq!(c.launcher.as_ref().unwrap().tool, Tool::Missing);
        assert_eq!(c.editor, None);
        assert_fits(&c);
    }

    #[test]
    fn brightness_row_appears_with_brightnessctl() {
        let c = content("foot", &shipped(), &["foot", "brightnessctl"]);
        assert_eq!(
            c.extras,
            vec![("Brightness keys", "brightness", "brightnessctl".to_string())]
        );
        assert_fits(&c);
    }

    #[test]
    fn rebound_keys_show_the_users_keys() {
        let key = |name| xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE);
        let mut binds = shipped();
        for b in &mut binds {
            match &b.action {
                Action::SpawnTerminal => b.keysym = key("t"),
                Action::Spawn(cmd) if cmd == "fuzzel" => b.keysym = key("space"),
                Action::CloseWindow => b.keysym = key("w"),
                _ => {}
            }
        }
        binds.push(bind(LOGO, "slash", Action::ToggleOverview));
        let c = content("kitty", &binds, &["kitty", "fuzzel"]);
        assert_eq!(
            (c.terminal.keys.as_str(), c.terminal.yours),
            ("Super+T", true)
        );
        let launcher = c.launcher.as_ref().unwrap();
        assert_eq!(
            (launcher.keys.as_str(), launcher.yours),
            ("Super+Space", true)
        );
        assert_eq!(c.windows[3], ("Super+W".into(), "close"));
        assert_eq!(c.all_binds.as_deref(), Some("Super+/"));
        assert_fits(&c);
    }

    #[test]
    fn long_config_paths_wrap_inside_the_card() {
        let long = format!(
            "/tmp/{}/tidewm/config.wave",
            "very-long-directory-name-".repeat(6)
        );
        let installed = |cmd: &str| program_name(cmd) == Some("kitty");
        let c = WelcomeContent::new("kitty", &shipped(), std::path::Path::new(&long), &installed);
        assert_fits(&c);
    }

    #[test]
    fn terminal_bound_by_command_is_still_found() {
        let binds = vec![bind(
            LOGO,
            "t",
            Action::Spawn("/usr/bin/foot --server".into()),
        )];
        let c = content("foot", &binds, &["foot"]);
        assert_eq!(c.terminal.keys, "Super+T");
        assert!(c.launcher.is_none());
        assert!(c.windows.is_empty());
    }

    #[test]
    fn short_outputs_get_the_compact_card() {
        let c = content("kitty", &shipped(), &["kitty", "fuzzel", "grim", "wpctl"]);
        let font = crate::toast::font();
        let compact = layout(&c, font, false);
        assert!(compact.height < layout(&c, font, true).height);
        let (pixels, w, h) = rasterize(&compact, font, 0.5);
        assert_eq!((w, h), (440, (compact.height * 0.5).ceil() as i32));
        assert_eq!(pixels.len(), (w * h * 4) as usize);
    }

    #[test]
    fn huge_scale_is_clamped_and_rasterize_rejects_oversized_buffers() {
        let c = content("kitty", &shipped(), &["kitty", "fuzzel"]);
        let font = crate::toast::font();
        let compact = layout(&c, font, false);
        let (pixels, w, h) = rasterize(&compact, font, 250.0);
        assert_eq!((w, h), (1, 1));
        assert_eq!(pixels.len(), 4);

        let (scale, draw_scale, _) = draw_scale_for_output(
            Size::from((1920, 1080)),
            1000.0,
            layout(&c, font, true).height,
            compact.height,
        );
        assert_eq!(scale, 16.0);
        assert!(draw_scale <= 16.0);
    }
}
