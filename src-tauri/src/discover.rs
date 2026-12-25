use crate::config::{expand, Result, Service};
use crate::locale::Message;
use regex::Regex;
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Serialize)]
pub struct Candidate {
    pub service: Service,
    pub source: String,
    pub hint: Message,
    pub origin: String,
    pub warnings: Vec<Message>,
}

#[derive(Default, Serialize)]
pub struct Scan {
    pub entries: Vec<Candidate>,
    pub merged: usize,
    pub limited: bool,
    pub skipped: Vec<Message>,
    #[serde(skip)]
    pub(crate) projects: Vec<PathBuf>,
    #[serde(skip)]
    pub(crate) builds: Vec<PathBuf>,
    #[serde(skip)]
    pub(crate) maven_roots: HashMap<PathBuf, PathBuf>,
    #[serde(skip)]
    visited: usize,
}

pub fn read(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 4 * 1024 * 1024 {
        return None;
    }
    fs::read_to_string(path).ok()
}

pub fn scripts(dir: &Path) -> Vec<(String, String)> {
    let Some(text) = read(&dir.join("package.json")) else {
        return vec![];
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return vec![];
    };
    let mut list = vec![];
    if let Some(scripts) = json["scripts"].as_object() {
        for (name, value) in scripts {
            if let Some(cmd) = value.as_str() {
                list.push((name.clone(), cmd.to_string()));
            }
        }
    }
    list.sort_by_key(|(name, _)| {
        ["dev", "start", "serve", "app", "preview"]
            .iter()
            .position(|s| s == name)
            .unwrap_or(9)
    });
    list
}

pub(crate) fn manager(dir: &Path) -> Option<&'static str> {
    if let Some(name) = read(&dir.join("package.json"))
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|pkg| {
            let name = pkg["packageManager"].as_str()?.split('@').next()?;
            ["npm", "pnpm", "yarn", "bun"]
                .into_iter()
                .find(|tool| *tool == name)
        })
    {
        return Some(name);
    }
    for (file, tool) in [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
        ("package-lock.json", "npm"),
        ("npm-shrinkwrap.json", "npm"),
    ] {
        if dir.join(file).is_file() {
            return Some(tool);
        }
    }
    None
}

// Only recognize modules actually declared in this aggregator. A nearby pom.xml
// can also belong to a different project in the same checkout.
fn maven_modules(dir: &Path, pom: &str, roots: &mut HashMap<PathBuf, PathBuf>) {
    let Some(doc) = xml(pom) else { return };
    for name in doc
        .root_element()
        .children()
        .filter(|n| n.tag_name().name() == "modules")
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "module")
        .filter_map(|n| n.text())
        .map(str::trim)
    {
        let path = Path::new(name);
        if !name.is_empty()
            && path.components().all(|c| {
                matches!(
                    c,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            })
        {
            roots.insert(dir.join(path), dir.to_owned());
        }
    }
}

pub(crate) fn xml(text: &str) -> Option<roxmltree::Document<'_>> {
    roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            nodes_limit: 120_000,
            ..Default::default()
        },
    )
    .ok()
}

pub(crate) fn files(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
        .map(|e| e.path())
        .take(3000)
        .collect();
    list.sort();
    list
}

pub(crate) fn build_tool(dir: &Path) -> &'static str {
    if dir.join("build.gradle").is_file() || dir.join("build.gradle.kts").is_file() {
        "gradle"
    } else {
        "maven"
    }
}

pub(crate) fn spring_classes(
    dir: &Path,
    depth: u8,
    remaining: &mut usize,
    found: &mut Vec<String>,
) {
    static PACKAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s*package\s+([\w.]+)").unwrap());
    if depth == 0 || *remaining == 0 {
        return;
    }
    for path in files(dir) {
        if *remaining == 0 {
            break;
        }
        *remaining -= 1;
        if path.is_dir() {
            spring_classes(&path, depth - 1, remaining, found);
            continue;
        }
        if !matches!(
            path.extension().and_then(|x| x.to_str()),
            Some("java" | "kt")
        ) {
            continue;
        }
        let Some(text) = read(&path) else { continue };
        if text.contains("@SpringBootApplication") || text.contains("SpringApplication.run(") {
            let package = PACKAGE
                .captures(&text)
                .map(|c| format!("{}.", &c[1]))
                .unwrap_or_default();
            let suffix =
                if path.extension().is_some_and(|e| e == "kt") && text.contains("fun main(") {
                    "Kt"
                } else {
                    ""
                };
            found.push(format!(
                "{package}{}{suffix}",
                path.file_stem().unwrap().to_string_lossy()
            ));
        }
    }
}

impl Scan {
    fn add(&mut self, s: Service, source: &str, hint: &str) {
        if self.entries.len() >= 500 {
            self.limited = true;
            return;
        }
        let Ok(preview) = s.preview() else { return };
        self.entries.push(Candidate {
            service: s,
            origin: String::new(),
            warnings: Vec::new(),
            source: source.into(),
            hint: if hint.is_empty() {
                preview
            } else {
                hint.into()
            },
        });
    }

    fn project(&mut self, dir: &Path, depth: u8) {
        if self.visited >= 1200 || self.entries.len() >= 500 {
            self.limited = true;
            return;
        }
        self.visited += 1;
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        if dir.join(".idea").is_dir() || dir.join(".run").is_dir() {
            self.projects.push(dir.to_owned());
        }
        let scripts = scripts(dir);
        if !scripts.is_empty() {
            let pm = manager(dir).unwrap_or("npm");
            for (key, cmd) in scripts {
                let mut s = Service::new("npm", &format!("{name} · {key}"), dir, &key);
                s.tool = pm.into();
                self.add(s, "package.json", &cmd);
            }
        }
        for file in ["pom.xml", "build.gradle", "build.gradle.kts"] {
            let Some(build) = read(&dir.join(file)) else {
                continue;
            };
            self.builds.push(dir.to_owned());
            let tool = if file == "pom.xml" { "maven" } else { "gradle" };
            if tool == "maven" {
                maven_modules(dir, &build, &mut self.maven_roots);
            }
            let mut classes = vec![];
            spring_classes(&dir.join("src/main"), 18, &mut 2500, &mut classes);
            if classes.is_empty() && build.contains("<packaging>pom</packaging>") {
                continue;
            }
            if classes.is_empty()
                && (build.contains("spring-boot-maven-plugin")
                    || (tool == "gradle"
                        && build.contains("org.springframework.boot")
                        && !build.contains("apply false")))
            {
                classes.push("".into());
            }
            if classes.is_empty() {
                if self.maven_roots.contains_key(dir)
                    && !build.contains("exec-maven-plugin")
                    && !build.contains("<mainClass>")
                {
                    continue;
                }
                let task = if tool == "gradle" {
                    "run"
                } else {
                    "compile exec:java"
                };
                self.add(Service::new(tool, &name, dir, task), file, "");
            }
            for class in classes {
                let label = class
                    .rsplit('.')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&name);
                let mut s = Service::new("spring", label, dir, &class);
                s.tool = tool.into();
                if let Some(root) = self.maven_roots.get(dir).filter(|_| tool == "maven") {
                    s.module_dir = s.cwd;
                    s.cwd = root.to_string_lossy().into();
                }
                self.add(s, file, "");
            }
        }
        if dir.join("Cargo.toml").is_file()
            && (dir.join("src/main.rs").exists()
                || read(&dir.join("Cargo.toml")).is_some_and(|t| t.contains("[[bin]]")))
        {
            self.add(Service::new("cargo", &name, dir, ""), "Cargo.toml", "");
        }
        if dir.join("main.go").is_file()
            || dir.join("go.mod").is_file()
                && files(dir)
                    .iter()
                    .any(|p| p.extension().is_some_and(|e| e == "go"))
        {
            self.add(Service::new("go", &name, dir, "."), "Go", "");
        }
        for (file, entry) in [
            ("manage.py", "manage.py runserver"),
            ("main.py", "main.py"),
            ("app.py", "app.py"),
            ("server.py", "server.py"),
        ] {
            if dir.join(file).is_file() {
                self.add(
                    Service::new("python", &format!("{name} · {file}"), dir, entry),
                    file,
                    "",
                );
            }
        }
        if depth == 0 {
            return;
        }
        for sub in files(dir) {
            let subname = sub.file_name().unwrap_or_default().to_string_lossy();
            if subname.starts_with('.')
                || matches!(
                    subname.as_ref(),
                    "node_modules"
                        | "dist"
                        | "build"
                        | "out"
                        | "vendor"
                        | "target"
                        | "venv"
                        | "__pycache__"
                        | "coverage"
                        | "bin"
                        | "Pods"
                        | "test"
                        | "tests"
                        | "__tests__"
                )
            {
                continue;
            }
            if sub.is_dir() {
                self.project(&sub, depth - 1);
            }
        }
    }
}
pub fn scan(path: &str) -> Result<Scan> {
    scan_with_depth(path, 4)
}

pub fn scan_root(path: &str) -> Result<Scan> {
    scan_with_depth(path, 0)
}

fn scan_with_depth(path: &str, depth: u8) -> Result<Scan> {
    let mut dir = expand(path);
    if !dir.is_dir() || !dir.is_absolute() {
        return Err(tr!(
            "请选择有效的项目目录",
            "Choose a valid project directory."
        ));
    }
    if dir.ends_with(".idea/runConfigurations") {
        dir.pop();
    }
    if dir.ends_with(".run") || dir.ends_with(".idea") {
        dir.pop();
    }
    let dir = dir.canonicalize().unwrap_or(dir);
    let mut scan = Scan::default();
    scan.project(&dir, depth);
    if depth == 0 {
        // A root run configuration may name a Maven module even without an
        // .iml file. Resolve declared builds without discovering child services.
        let mut modules: Vec<_> = scan
            .maven_roots
            .keys()
            .filter(|path| {
                **path != dir
                    && path.join("pom.xml").is_file()
                    && path
                        .canonicalize()
                        .is_ok_and(|resolved| resolved.starts_with(&dir))
            })
            .cloned()
            .collect();
        modules.sort();
        scan.builds.extend(modules);
    }
    crate::idea::import(&mut scan, &dir);
    Ok(scan)
}
