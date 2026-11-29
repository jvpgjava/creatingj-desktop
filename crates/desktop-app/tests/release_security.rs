use creatingj_settings::StudioSettings;
use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root must exist")
        .to_path_buf()
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn workspace_sources_contain_no_provider_keys_or_direct_upstream_urls() {
    let root = workspace_root();
    let crates_dir = root.join("crates");
    let mut files = Vec::new();
    collect_rs_files(&crates_dir, &mut files);
    assert_ne!(files.len(), 0);

    let forbidden = [
        "STAC_API_KEY",
        "CRJ_API_KEY",
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "api.openai.com",
        "api.anthropic.com",
        "generativelanguage.googleapis.com",
    ];

    for file in files {
        if file
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n == "release_security.rs")
        {
            continue;
        }
        let content = fs::read_to_string(&file).expect("read rs file");
        for token in forbidden {
            assert!(
                !content
                    .to_ascii_lowercase()
                    .contains(&token.to_ascii_lowercase()),
                "Token proibido '{token}' encontrado em {}",
                file.display()
            );
        }
    }
}

#[test]
fn workspace_forbids_unsafe_code_and_settings_never_store_secrets() {
    let root = workspace_root();
    let manifest = fs::read_to_string(root.join("Cargo.toml")).expect("read Cargo.toml");
    assert!(manifest.contains("unsafe_code = \"forbid\""));

    let settings = StudioSettings::default_workspace_layout();
    let serialized = serde_json::to_string(&settings).expect("serialize settings");
    let lower = serialized.to_ascii_lowercase();
    for bad in [
        "api_key", "apikey", "secret", "password", "token", "provider",
    ] {
        assert!(
            !lower.contains(bad),
            "Campo sensível '{bad}' não deve existir em StudioSettings"
        );
    }
}
