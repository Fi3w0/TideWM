use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tidewm-shot-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn canvas() -> Canvas {
    Canvas {
        width: 3,
        height: 2,
        rgb: (0..18).collect(),
    }
}

fn mode_of(path: &Path) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&fs::metadata(path).unwrap().permissions()) & 0o777
}

#[test]
fn uris_encode_everything_but_unreserved_bytes() {
    assert_eq!(
        file_uri(Path::new("/home/a b/%x/ñ.png")),
        "file:///home/a%20b/%25x/%C3%B1.png"
    );
    assert_eq!(
        file_uri(Path::new("/run/user/1000/s-1.png")),
        "file:///run/user/1000/s-1.png"
    );
}

#[test]
fn names_sort_by_time_and_only_ours_are_recognised() {
    assert!(file_name(9, 1, 0) < file_name(10, 1, 0));
    assert!(is_screenshot_name(OsStr::new(&file_name(5, 2, 3))));
    assert!(!is_screenshot_name(OsStr::new("notes.png")));
    assert!(!is_screenshot_name(OsStr::new("screenshot-1.txt")));
}

#[test]
fn a_saved_screenshot_is_a_private_png_that_decodes_back() {
    let dir = scratch("save");
    let path = save_png(&dir.join("nested"), &canvas()).unwrap();
    assert_eq!(mode_of(&path), 0o600);
    assert_eq!(mode_of(path.parent().unwrap()), 0o700);
    let image = image::open(&path).unwrap().to_rgb8();
    assert_eq!(image.dimensions(), (3, 2));
    assert_eq!(image.as_raw(), &canvas().rgb);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pruning_keeps_the_newest_and_leaves_other_files_alone() {
    let dir = scratch("prune");
    fs::create_dir_all(&dir).unwrap();
    for stamp in 0..5u128 {
        fs::write(dir.join(file_name(stamp, 1, 0)), b"x").unwrap();
    }
    fs::write(dir.join("keep-me.png"), b"x").unwrap();
    prune(&dir, 2);
    let mut left: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(
        left,
        vec![
            "keep-me.png".to_string(),
            file_name(3, 1, 0),
            file_name(4, 1, 0)
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}
