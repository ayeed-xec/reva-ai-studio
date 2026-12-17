use std::path::{Path, PathBuf};

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if name != "target" && name != "tests" {
                sources(&path, found);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn the_server_and_the_web_share_one_studio_time_zone() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let web = std::fs::read_to_string(root.join("web/src/ui/formatDate.ts")).unwrap_or_default();
    assert!(
        web.contains(&format!(
            "export const STUDIO_TIME_ZONE = '{}';",
            studio_plugin::STUDIO_TIME_ZONE
        )),
        "web/src/ui/formatDate.ts names another studio time zone"
    );
    let mut found = Vec::new();
    sources(&root.join("crates"), &mut found);
    let quoted = format!("'{}'", studio_plugin::STUDIO_TIME_ZONE);
    let hard_coded: Vec<String> = found
        .iter()
        .filter(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(&quoted)))
        .map(|path| path.display().to_string())
        .collect();
    assert_eq!(hard_coded, Vec::<String>::new());
}
