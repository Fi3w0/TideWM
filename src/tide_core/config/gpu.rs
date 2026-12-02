use super::*;

/// Which DRM device TideWM should use for its own GLES rendering and
/// scanout. Paths may name either a primary (`cardN`) or render node; the
/// backend resolves both to the same physical device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuSelector {
    Auto,
    Path(PathBuf),
    Vendor(GpuVendor),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Amd,
    Nvidia,
    Intel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuConfig {
    pub render: GpuSelector,
    pub exclude: Vec<GpuSelector>,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            render: GpuSelector::Auto,
            exclude: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct GpuConfigRaw {
    render: String,
    exclude: Vec<String>,
}

impl Default for GpuConfigRaw {
    fn default() -> Self {
        Self {
            render: "auto".to_string(),
            exclude: Vec::new(),
        }
    }
}

impl GpuConfig {
    pub(super) fn from_raw(
        raw: GpuConfigRaw,
        sources: &HashMap<String, waves::SourcePosition>,
        warnings: &mut Vec<String>,
    ) -> Self {
        let render = parse_gpu_selector(&raw.render, true).unwrap_or_else(|| {
            warnings::report_at(warnings, sources.get("render"), format!(
                "Invalid gpu.render {:?}; using auto (expected auto, /dev/dri/..., or vendor:amd|nvidia|intel)",
                raw.render
            ));
            GpuSelector::Auto
        });
        let exclude = raw
            .exclude
            .into_iter()
            .filter_map(|value| match parse_gpu_selector(&value, false) {
                Some(selector) => Some(selector),
                None => {
                    warnings::report_at(warnings, sources.get("exclude"), format!(
                        "Invalid gpu.exclude entry {value:?}; ignoring (expected /dev/dri/... or vendor:amd|nvidia|intel)"
                    ));
                    None
                }
            })
            .collect();
        Self { render, exclude }
    }
}

fn parse_gpu_selector(value: &str, allow_auto: bool) -> Option<GpuSelector> {
    let value = value.trim();
    match value.to_ascii_lowercase().as_str() {
        "auto" if allow_auto => Some(GpuSelector::Auto),
        "vendor:amd" => Some(GpuSelector::Vendor(GpuVendor::Amd)),
        "vendor:nvidia" => Some(GpuSelector::Vendor(GpuVendor::Nvidia)),
        "vendor:intel" => Some(GpuSelector::Vendor(GpuVendor::Intel)),
        _ => {
            let path = PathBuf::from(value);
            (path.is_absolute() && path.starts_with("/dev/dri")).then_some(GpuSelector::Path(path))
        }
    }
}

pub(super) fn apply_gpu_block(gpu: &mut GpuConfigRaw, body: &[waves::Entry]) {
    for (entry, _source) in warnings::located(body) {
        let waves::Entry::Assign(key, value) = entry else {
            warnings::unexpected_entry(entry, "gpu", &[]);
            continue;
        };
        warnings::match_names!(key.as_str(), "key", "gpu", {
            "render" => gpu.render = value.clone(),
            "exclude" => {
                gpu.exclude = if value.trim() == "[]" {
                    Vec::new()
                } else if let Some(values) = parse_list_value(value) {
                    values
                } else {
                    vec![value.clone()]
                };
            },
        });
    }
}
