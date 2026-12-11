use super::shader_presets::*;

#[test]
fn preset_stage_files_are_all_embedded() {
    for preset in PRESETS.iter().chain([&TEMPLATE]) {
        assert!(!preset.stages.is_empty(), "{}", preset.name);
        for stage in preset.stages {
            assert!(file_source(stage.file).is_some(), "{}", stage.file);
        }
    }
}

#[test]
fn files_resolve_with_or_without_the_extension() {
    assert_eq!(file_source("acrylic"), file_source("acrylic.frag"));
    assert!(file_source("acrylic").is_some());
    assert!(file_source("../acrylic.frag").is_none());
    assert!(file_source("").is_none());
}

#[test]
fn shipped_files_match_the_share_directory_listing() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/share/shaders");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    on_disk.sort();
    let embedded: Vec<&str> = FILES.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        on_disk, embedded,
        "a new share/shaders file needs an entry in FILES, in name order"
    );
}

/// The documented block for each preset is exactly what the code prints, so
/// the docs cannot drift from the presets.
#[test]
fn documentation_lists_every_preset_block() {
    let docs = include_str!("../../DOCUMENTATION.md");
    for preset in PRESETS {
        let block = definition_block(preset.name, preset, None);
        assert!(
            docs.contains(&block),
            "DOCUMENTATION.md is missing the block for {}:\n{block}",
            preset.name
        );
    }
}

#[test]
fn definition_block_swaps_only_the_last_file() {
    let acrylic = preset("acrylic").unwrap();
    let block = definition_block("mine", acrylic, Some("shaders/mine.frag"));
    assert!(block.starts_with("shader mine {\n"));
    assert!(block.contains("file = \"preset:gauss-h.frag\""));
    assert!(block.contains("file = \"shaders/mine.frag\""));
    assert!(!block.contains("preset:acrylic.frag"));
}
