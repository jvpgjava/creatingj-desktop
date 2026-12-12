use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceTask {
    pub label: String,
    pub category: &'static str,
    pub command: String,
}

#[allow(clippy::too_many_lines)]
pub fn discover_workspace_tasks(root: &Path) -> Vec<WorkspaceTask> {
    let mut tasks = Vec::new();

    if root.join("Cargo.toml").is_file() {
        tasks.push(WorkspaceTask {
            label: "Cargo: Test Workspace".to_owned(),
            category: "Rust",
            command: "cargo test --workspace".to_owned(),
        });
        tasks.push(WorkspaceTask {
            label: "Cargo: Clippy Lint".to_owned(),
            category: "Rust",
            command: "cargo clippy --workspace --all-targets -- -D warnings".to_owned(),
        });
        tasks.push(WorkspaceTask {
            label: "Cargo: Build Release".to_owned(),
            category: "Rust",
            command: "cargo build --release".to_owned(),
        });
    }

    if root.join("pom.xml").is_file() {
        let mvn = if cfg!(windows) && root.join("mvnw.cmd").is_file() {
            ".\\mvnw.cmd"
        } else if root.join("mvnw").is_file() {
            "./mvnw"
        } else {
            "mvn"
        };
        tasks.push(WorkspaceTask {
            label: "Maven: Test".to_owned(),
            category: "Java",
            command: format!("{mvn} -B test"),
        });
        tasks.push(WorkspaceTask {
            label: "Maven: Clean Verify".to_owned(),
            category: "Java",
            command: format!("{mvn} -B clean verify"),
        });
    }

    if root.join("build.gradle").is_file() || root.join("build.gradle.kts").is_file() {
        let gradle = if cfg!(windows) && root.join("gradlew.bat").is_file() {
            ".\\gradlew.bat"
        } else if root.join("gradlew").is_file() {
            "./gradlew"
        } else {
            "gradle"
        };
        tasks.push(WorkspaceTask {
            label: "Gradle: Test".to_owned(),
            category: "Gradle",
            command: format!("{gradle} test"),
        });
        tasks.push(WorkspaceTask {
            label: "Gradle: Assemble".to_owned(),
            category: "Gradle",
            command: format!("{gradle} assemble"),
        });
    }

    if let Ok(raw) = fs::read_to_string(root.join("package.json"))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(scripts) = val.get("scripts").and_then(|s| s.as_object())
    {
        for (name, _) in scripts.iter().take(12) {
            tasks.push(WorkspaceTask {
                label: format!("npm run {name}"),
                category: "Node",
                command: format!("npm run {name}"),
            });
        }
    }

    if root.join("go.mod").is_file() {
        tasks.push(WorkspaceTask {
            label: "Go: Test All".to_owned(),
            category: "Go",
            command: "go test ./...".to_owned(),
        });
        tasks.push(WorkspaceTask {
            label: "Go: Build".to_owned(),
            category: "Go",
            command: "go build ./...".to_owned(),
        });
    }

    if root.join("pyproject.toml").is_file() || root.join("requirements.txt").is_file() {
        tasks.push(WorkspaceTask {
            label: "Python: Pytest".to_owned(),
            category: "Python",
            command: "pytest".to_owned(),
        });
    }

    if let Ok(raw) = fs::read_to_string(root.join("Makefile")) {
        for line in raw.lines().take(200) {
            if !line.starts_with(' ')
                && !line.starts_with('\t')
                && !line.starts_with('#')
                && !line.starts_with('.')
                && let Some((target, _)) = line.split_once(':')
            {
                let t = target.trim();
                if !t.is_empty() && !t.contains(' ') && !t.contains('=') && tasks.len() < 24 {
                    tasks.push(WorkspaceTask {
                        label: format!("Make: {t}"),
                        category: "Make",
                        command: format!("make {t}"),
                    });
                }
            }
        }
    }

    tasks
}
