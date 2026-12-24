use crate::{
    config::{expand, Service},
    platform,
};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Defaults {
    pub java: String,
    pub node: String,
    pub go: String,
    pub python: String,
    pub maven: String,
    pub gradle: String,
}

#[derive(Default, Serialize)]
pub struct Installed {
    java: Vec<String>,
    node: Vec<String>,
    go: Vec<String>,
    python: Vec<String>,
    maven: Vec<String>,
    gradle: Vec<String>,
}

fn add(paths: &mut Vec<String>, path: PathBuf) {
    let value = path.to_string_lossy().to_string();
    if path.is_file() && !paths.contains(&value) {
        paths.push(value);
    }
}

fn versions(key: &str, root: &str, subdir: &str, bin: &str) -> Vec<String> {
    let dir = platform::login_env()
        .get(key)
        .map_or_else(|| expand(root), PathBuf::from)
        .join(subdir);
    let mut result = vec![];
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        add(&mut result, entry.path().join(bin));
    }
    result.sort_by_cached_key(|p| {
        let version = Path::new(p)
            .ancestors()
            .nth(2)
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy();
        std::cmp::Reverse(
            version
                .trim_start_matches('v')
                .split('.')
                .map(|v| v.parse::<u32>().unwrap_or_default())
                .collect::<Vec<_>>(),
        )
    });
    result
}

fn nvm() -> Vec<String> {
    versions("NVM_DIR", "~/.nvm", "versions/node", "bin/node")
}

pub fn installed(cwd: &str) -> Installed {
    let login = platform::login_env();
    let mut found = Installed {
        java: platform::java_homes(),
        ..Default::default()
    };
    if let Some(jdk) = login.get("JAVA_HOME").filter(|v| !found.java.contains(v)) {
        found.java.push(jdk.clone());
    }
    if !cwd.is_empty() {
        add(&mut found.python, expand(cwd).join(".venv/bin/python"));
    }
    let path = login
        .get("PATH")
        .cloned()
        .unwrap_or_else(|| env::var("PATH").unwrap_or_default());
    for dir in env::split_paths(&path).chain(
        [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/local/go/bin",
            "/usr/bin",
        ]
        .map(expand),
    ) {
        if !dir.is_absolute() {
            continue;
        }
        add(&mut found.node, dir.join("node"));
        add(&mut found.python, dir.join("python3"));
        add(&mut found.go, dir.join("go"));
        add(&mut found.maven, dir.join("mvn"));
        add(&mut found.gradle, dir.join("gradle"));
    }
    let dists = login
        .get("GRADLE_USER_HOME")
        .map_or_else(|| expand("~/.gradle"), PathBuf::from)
        .join("wrapper/dists");
    for dist in fs::read_dir(dists).into_iter().flatten().flatten() {
        for version in fs::read_dir(dist.path()).into_iter().flatten().flatten() {
            for unpacked in fs::read_dir(version.path()).into_iter().flatten().flatten() {
                add(&mut found.gradle, unpacked.path().join("bin/gradle"));
            }
        }
    }
    for p in nvm() {
        add(&mut found.node, p.into());
    }
    for p in versions("PYENV_ROOT", "~/.pyenv", "versions", "bin/python3") {
        add(&mut found.python, p.into());
    }
    found
}

impl Defaults {
    pub fn apply(&self, service: &mut Service) {
        service.build_bin = if service.kind == "gradle"
            || (matches!(service.kind.as_str(), "java" | "spring") && service.tool == "gradle")
        {
            self.gradle.clone()
        } else {
            self.maven.clone()
        };
        if !service.runtime.trim().is_empty() {
            return;
        }
        let cwd = expand(&service.cwd);
        service.runtime = match service.kind.as_str() {
            "spring" | "jar" | "java" | "maven" | "gradle" => self.java.clone(),
            "go" => self.go.clone(),
            "python" if !cwd.join(".venv/bin/python").is_file() => self.python.clone(),
            "npm" | "node" => {
                let version = cwd
                    .ancestors()
                    .find_map(|dir| fs::read_to_string(dir.join(".nvmrc")).ok());
                version
                    .and_then(|v| {
                        let wanted = v.trim().trim_start_matches('v');
                        if wanted.is_empty() {
                            return None;
                        }
                        nvm().into_iter().find(|p| {
                            let ver = Path::new(p)
                                .ancestors()
                                .nth(2)
                                .and_then(Path::file_name)
                                .unwrap_or_default()
                                .to_string_lossy();
                            let ver = ver.trim_start_matches('v');
                            ver == wanted || ver.starts_with(&format!("{wanted}."))
                        })
                    })
                    .unwrap_or_else(|| self.node.clone())
            }
            _ => String::new(),
        };
    }
}
