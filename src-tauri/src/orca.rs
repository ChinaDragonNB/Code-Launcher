use crate::{
    config::{entry_words, expand, Result, Service, Worktree},
    discover, idea,
};
use serde::Serialize;
use std::{
    collections::{hash_map::DefaultHasher, HashSet},
    fs,
    hash::{Hash, Hasher},
    path::{Component, Path, PathBuf},
};

// Ownership must also work when the worktree is already gone.
fn normalized(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            _ => result.push(part),
        }
    }
    result
}

pub fn working_directory(cwd: &str) -> PathBuf {
    normalized(&expand(cwd))
}

// Legacy manual imports have UUIDs. Match the selected workspace directory
// by path components so a sibling such as "Orca-old" remains independent.
pub fn is_service(id: &str, cwd: &str, roots: &[PathBuf]) -> bool {
    if id.starts_with("orca-") {
        return true;
    }
    if roots.is_empty() {
        return false;
    }
    let cwd = working_directory(cwd);
    roots.iter().any(|dir| {
        let dir = normalized(dir);
        dir.is_absolute() && dir.parent().is_some() && cwd != dir && cwd.starts_with(dir)
    })
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Project {
    pub path: PathBuf,
    #[serde(rename = "homePath", skip_serializing_if = "Option::is_none")]
    pub home_path: Option<PathBuf>,
    pub group: String,
    pub identity: String,
}

impl Project {
    pub fn binding(&self) -> Worktree {
        Worktree {
            path: self.path.clone(),
            identity: self.identity.clone(),
        }
    }
}

impl Worktree {
    pub fn check(&self) -> Result<()> {
        if project(&self.path, "").is_some_and(|p| p.identity == self.identity) {
            return Ok(());
        }
        Err(tr!(
            "工作树已移除或替换，请重新识别服务。",
            "The worktree was removed or replaced. Rescan services."
        ))
    }
}

// Orca puts worktrees under <workspace>/<repository>/<task>. Also accept
// checkouts directly under the workspace, without walking their source trees.
pub fn projects(cwd: &str) -> Result<Vec<Project>> {
    let root = expand(cwd);
    if !root.is_absolute() || !root.is_dir() {
        return Err(tr!(
            "找不到 Worktree 工作空间，请检查目录。",
            "Worktree workspace not found. Check the selected folder."
        ));
    }
    // Match the canonical working directories returned by discover::scan.
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let mut projects = Vec::new();
    let entries = fs::read_dir(&root).map_err(|e| {
        tr!(
            "无法读取 Worktree 工作空间 ({e})",
            "Could not read the Worktree workspace ({e})"
        )
    })?;
    for dir in folders(entries) {
        if let Some(entry) = project(&dir, "") {
            projects.push(entry);
        } else if let Ok(children) = fs::read_dir(&dir) {
            let group = dir.file_name().unwrap().to_string_lossy();
            projects.extend(folders(children).filter_map(|path| project(&path, &group)));
        }
    }
    projects.sort_by(|a, b| (&a.group, &a.path).cmp(&(&b.group, &b.path)));
    Ok(projects)
}

fn folders(entries: fs::ReadDir) -> impl Iterator<Item = PathBuf> {
    entries.flatten().filter_map(|entry| {
        // In particular, never list worktrees staged in .orca-preparing.
        let name = entry.file_name();
        let name = name.to_str()?;
        if name.starts_with('.') || name == "node_modules" || !entry.file_type().ok()?.is_dir() {
            return None;
        }
        Some(entry.path())
    })
}

fn project(dir: &Path, group: &str) -> Option<Project> {
    const MARKERS: &[&str] = &[
        "package.json",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "Cargo.toml",
        "go.mod",
        "main.go",
        "pyproject.toml",
        "main.py",
        "app.py",
        "server.py",
        "manage.py",
    ];
    let git = dir
        .join(".git")
        .symlink_metadata()
        .ok()
        .filter(|m| m.is_file() || m.is_dir());
    if git.is_none() && !MARKERS.iter().any(|marker| dir.join(marker).is_file()) {
        return None;
    }
    // A worktree may be replaced at the same path between two polls. Track
    // the directory and Git marker without rescanning sources on every build.
    let mut key = DefaultHasher::new();
    for meta in std::iter::once(dir.symlink_metadata().ok()?).chain(git) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino()).hash(&mut key);
        }
        meta.created().ok().hash(&mut key);
        if meta.is_file() {
            meta.modified().ok().hash(&mut key);
        }
    }
    Some(Project {
        path: dir.to_owned(),
        home_path: home_path(dir),
        group: group.into(),
        identity: format!("{:016x}", key.finish()),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub service: Service,
    pub source: String,
    pub inherited: bool,
}

// A .git file alone is not proof of a linked worktree. Verify Git's backlink
// before looking for any settings outside the selected workspace.
fn main_checkout(root: &Path) -> Option<PathBuf> {
    let marker = root.join(".git");
    let pointer = discover::read(&marker)?;
    let git = root
        .join(pointer.trim().strip_prefix("gitdir: ")?)
        .canonicalize()
        .ok()?;
    let common = git
        .join(discover::read(&git.join("commondir"))?.trim())
        .canonicalize()
        .ok()?;
    if !common.ends_with(".git") || git.parent()? != common.join("worktrees") {
        return None;
    }
    let backlink = discover::read(&git.join("gitdir"))?;
    if git.join(backlink.trim()).canonicalize().ok()? != marker {
        return None;
    }
    Some(common.parent()?.to_owned())
}

fn project_dir(root: &Path, path: &Path) -> Option<PathBuf> {
    let dir = path.canonicalize().ok()?;
    (dir.is_dir() && dir.starts_with(root)).then_some(dir)
}

fn home_path(path: &Path) -> Option<PathBuf> {
    let home = expand("~");
    home.is_absolute().then_some(())?;
    Some(Path::new("~").join(path.strip_prefix(home).ok()?))
}

#[derive(Clone, Copy, PartialEq)]
enum Syntax {
    Plain,
    Shell,
    NodeOptions,
}

// Consume only the path prefix. Splitting and rejoining a shell command would
// change its operators, expansions and redirections.
fn prefix_len(text: &str, path: &str, escaped: bool) -> Option<usize> {
    if text.starts_with(path) {
        return Some(path.len());
    }
    if !escaped {
        return None;
    }
    let mut chars = text.chars();
    for expected in path.chars() {
        let mut next = chars.next()?;
        if next == '\\' {
            next = chars.next()?;
        }
        if next != expected {
            return None;
        }
    }
    Some(text.len() - chars.as_str().len())
}

// Match whole directories, including at the end of --root=... and in path
// lists. IDE macros may expand to unquoted paths containing spaces.
fn remap_paths(text: &str, source: &str, root: &str, syntax: Syntax) -> String {
    if text.is_empty() {
        return String::new();
    }
    let home = home_path(Path::new(source));
    let mut output = String::with_capacity(text.len());
    let mut start = 0;
    let mut quote = None;
    let mut chars = text.char_indices();
    while let Some((pos, c)) = chars.next() {
        if pos < start {
            continue;
        }
        if syntax != Syntax::Plain {
            match (quote, c) {
                (Some(q), c) if q == c => quote = None,
                (None, '"') => quote = Some(c),
                (None, '\'') if syntax == Syntax::Shell => quote = Some(c),
                (None | Some('"'), '\\') => {
                    chars.next();
                }
                _ => {}
            }
        }
        let path = match c {
            '/' => source,
            '~' if quote.is_none() => {
                let Some(path) = home.as_ref().and_then(|p| p.to_str()) else {
                    continue;
                };
                path
            }
            _ => continue,
        };
        let before = &text[..pos];
        let boundary = |c: char| c.is_whitespace() || "'\"=,:;|&()<>".contains(c);
        if !(before.is_empty() || before.ends_with(boundary) || before.ends_with("file://")) {
            continue;
        }
        let escaped = syntax == Syntax::Shell && quote.is_none();
        // A copied configuration can mix local macros and absolute paths
        // from the original checkout. Quote either prefix exactly once.
        let Some(len) = [root, path]
            .into_iter()
            .filter_map(|prefix| {
                let len = prefix_len(&text[pos..], prefix, escaped)?;
                let rest = &text[pos + len..];
                let end = |ch: char| boundary(ch) && !(quote.is_some() && ch.is_whitespace());
                (rest.is_empty() || rest.starts_with('/') || rest.starts_with(end)).then_some(len)
            })
            .max()
        else {
            continue;
        };
        let end = pos + len;
        output.push_str(&text[start..pos]);
        start = end;
        match (syntax, quote) {
            (Syntax::Plain, _) => output.push_str(root),
            // Node parses NODE_OPTIONS itself. It accepts double quotes and
            // treats shell single quotes as part of the filename.
            (Syntax::NodeOptions, _) => {
                let wrap = quote.is_none() && root.contains([' ', '"', '\\']);
                if wrap {
                    output.push('"');
                }
                output.push_str(&root.replace('\\', "\\\\").replace('"', "\\\""));
                if wrap {
                    output.push('"');
                }
            }
            (_, Some('\'')) => output.push_str(&root.replace('\'', "'\\''")),
            (_, Some('"')) => {
                for c in root.chars() {
                    if matches!(c, '\\' | '"' | '$' | '`') {
                        output.push('\\');
                    }
                    output.push(c);
                }
            }
            _ => output
                .push_str(&shlex::try_quote(root).expect("filesystem paths cannot contain NUL")),
        }
    }
    output.push_str(&text[start..]);
    output
}

fn relocate(s: &mut Service, source: &Path, root: &Path) -> Option<()> {
    let local_path = |path: &Path| {
        if path.starts_with(root) {
            Some(path.to_owned())
        } else {
            Some(root.join(path.strip_prefix(source).ok()?))
        }
    };
    let old_cwd = expand(&s.cwd);
    let cwd = project_dir(root, &local_path(&old_cwd)?)?;
    s.cwd = cwd.to_str()?.into();
    if !s.module_dir.is_empty() {
        let old = old_cwd.join(expand(&s.module_dir));
        s.module_dir = project_dir(root, &local_path(&old)?)?.to_str()?.into();
    }
    let from = source.to_str()?;
    let to = root.to_str()?;
    s.args = remap_paths(&s.args, from, to, Syntax::Shell);
    let options = if s.kind == "npm" {
        Syntax::NodeOptions
    } else {
        Syntax::Shell
    };
    s.options = remap_paths(&s.options, from, to, options);
    s.env = remap_paths(&s.env, from, to, Syntax::Plain);
    s.target = match s.kind.as_str() {
        "node" | "jar" => local_path(&expand(&s.target))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| s.target.clone()),
        "shell" | "maven" | "gradle" => remap_paths(&s.target, from, to, Syntax::Shell),
        "python" | "go" => {
            // Match Service::plan, which accepts a single unquoted file path
            // as well as an argument list such as "manage.py runserver".
            let path = remap_paths(&s.target, from, to, Syntax::Plain);
            if cwd.join(expand(&path)).exists() {
                path
            } else {
                remap_paths(&s.target, from, to, Syntax::Shell)
            }
        }
        _ => remap_paths(&s.target, from, to, Syntax::Plain),
    };
    if let Some(local) = local_path(&expand(&s.runtime)) {
        s.runtime = if local.exists() {
            local.to_str()?.into()
        } else {
            String::new()
        };
    }
    // Only use files that exist in this worktree. In particular, a missing
    // ignored .env is never copied or read from the original checkout.
    s.env_file = s
        .env_file
        .lines()
        .filter_map(|file| {
            let original = old_cwd.join(expand(file));
            let local = local_path(&original)?.canonicalize().ok()?;
            (local.starts_with(root) && local.is_file())
                .then(|| local.to_string_lossy().into_owned())
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(())
}

// Root-level configurations may explicitly target a subdirectory such as
// cmd/api. Never search subdirectories for additional IDE projects.
fn original_ide(scan: &discover::Scan, source: &Path, root: &Path) -> Vec<discover::Candidate> {
    if !source.join(".idea").is_dir() && !source.join(".run").is_dir() {
        return Vec::new();
    }
    let original = |p: &Path| {
        p.strip_prefix(root)
            .ok()
            .map(|relative| source.join(relative))
    };
    let mut parent = discover::Scan::default();
    parent.builds = scan.builds.iter().filter_map(|p| original(p)).collect();
    parent.maven_roots = scan
        .maven_roots
        .iter()
        .filter_map(|(p, base)| Some((original(p)?, original(base)?)))
        .collect();
    parent.projects.push(source.to_owned());
    idea::import(&mut parent, source);
    parent.entries
}

fn same_entry(saved: &Service, candidate: &Service) -> bool {
    saved.id == candidate.id
        || (saved.kind == candidate.kind
            && saved.cwd == candidate.cwd
            && saved.module_dir == candidate.module_dir
            && saved.tool == candidate.tool
            && saved.mode == candidate.mode
            && saved.runtime == candidate.runtime
            && saved.target == candidate.target
            && saved.profile == candidate.profile
            && saved.args == candidate.args
            && saved.env_file == candidate.env_file
            && saved.env == candidate.env
            && saved.options == candidate.options)
}

fn covers(s: &Service, inferred: &Service) -> bool {
    if same_entry(s, inferred) {
        return true;
    }
    if s.kind == "go" && inferred.kind == "go" {
        let cwd = Path::new(&s.cwd);
        let target = cwd.join(&s.target);
        let entry = Path::new(&inferred.cwd);
        return target == entry || target == entry.join("main.go");
    }
    if s.kind == "python" && inferred.kind == "python" && s.cwd == inferred.cwd {
        // PyCharm usually names the script by absolute path, while the root
        // scan uses a relative name. Only suppress the inferred fallback.
        let cwd = Path::new(&s.cwd);
        let script = |target: &str| {
            let words = entry_words(cwd, target.trim()).ok()?;
            cwd.join(words.first()?).canonicalize().ok()
        };
        return matches!((script(&s.target), script(&inferred.target)), (Some(a), Some(b)) if a == b);
    }
    idea::covers_inferred(s, inferred)
}

fn service_id(key: impl Hash) -> String {
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    format!("orca-{:016x}", hash.finish())
}

fn ide_key(root: &Path, file: &str, service: &Service) -> String {
    service_id((root, "JetBrains", file, &service.kind, &service.name))
}

// Keep the field order used by the original Service hash, with a blank
// per-scan UUID. Adding ownership metadata must not orphan edited variants.
fn ide_variant_id(key: &str, s: &Service) -> String {
    service_id((
        key,
        "",
        (
            &s.name,
            &s.kind,
            &s.cwd,
            &s.module_dir,
            &s.tool,
            &s.mode,
            &s.build_bin,
        ),
        (
            &s.target,
            &s.runtime,
            &s.profile,
            &s.args,
            &s.options,
            &s.env,
            &s.env_file,
        ),
    ))
}

// Count siblings within each checkout. A local copy of a single configuration
// still takes precedence over its original, even if its arguments changed.
fn ide_variants(root: &Path, entries: &[discover::Candidate]) -> HashSet<String> {
    let mut keys = HashSet::new();
    let mut variants = HashSet::new();
    for item in entries.iter().filter(|item| item.source == "JetBrains") {
        let key = ide_key(root, &item.origin, &item.service);
        if !keys.insert(key.clone()) {
            variants.insert(key);
        }
    }
    variants
}

// Manual imports keep all scripts and preview metadata, but use the same
// worktree-local paths and environment files as automatic suggestions.
pub fn inspect(cwd: &str) -> Result<discover::Scan> {
    let root = expand(cwd).canonicalize().map_err(|e| e.to_string())?;
    let binding = project(&root, "").map(|p| p.binding());
    let source = main_checkout(&root);
    let mut scan = inspect_local(cwd, &root, source.as_deref().unwrap_or(&root))?;
    if let Some(tree) = binding {
        tree.check()?;
        for item in &mut scan.entries {
            item.service.worktree = Some(tree.clone());
            if item.source == "JetBrains" {
                item.hint = idea::hint(&item.service);
            }
        }
    }
    Ok(scan)
}

fn inspect_local(cwd: &str, root: &Path, source: &Path) -> Result<discover::Scan> {
    let mut scan = discover::scan_root(cwd)?;
    scan.entries.retain_mut(|item| {
        item.source != "JetBrains" || relocate(&mut item.service, source, root).is_some()
    });
    Ok(scan)
}

pub fn services(cwd: &str, mut saved: Vec<Service>) -> Result<Vec<Detected>> {
    let root = expand(cwd).canonicalize().map_err(|e| e.to_string())?;
    let binding = project(&root, "")
        .ok_or_else(|| tr!("工作树已移除", "The worktree was removed."))?
        .binding();
    let source = main_checkout(&root);
    let scan = inspect_local(cwd, &root, source.as_deref().unwrap_or(&root))?;
    // Stale configurations remain manageable by ID, but never suppress
    // suggestions in a new checkout occupying the same path.
    // A verified original checkout can itself be in the Orca workspace.
    let original = source
        .as_ref()
        .and_then(|dir| project(dir, ""))
        .map(|p| p.binding());
    saved.retain(|s| {
        s.worktree
            .as_ref()
            .is_none_or(|tree| tree == &binding || Some(tree) == original.as_ref())
    });
    // Compare the same working directories that Service::plan uses, without
    // changing the user's saved spelling of the path.
    for service in &mut saved {
        service.cwd = working_directory(&service.cwd)
            .to_string_lossy()
            .into_owned();
    }
    let mut result = Vec::<Detected>::new();
    let inherited = source
        .as_ref()
        .map(|dir| original_ide(&scan, dir, &root))
        .unwrap_or_default();
    let mut variants = ide_variants(&root, &scan.entries);
    variants.extend(ide_variants(&root, &inherited));
    let mut seen = HashSet::new();
    let mut legacy: HashSet<_> = saved.iter().map(|s| s.id.as_str()).collect();
    let mut add = |mut service: Service, origin: &str, from: &Path, file: &str| {
        let inferred = !matches!(origin, "JetBrains" | "Code Launcher");
        if from != root && relocate(&mut service, from, &root).is_none() {
            return;
        }
        // An edited suggestion keeps its ID. Older versions used only the
        // display name in each module, so let an old override claim one slot.
        let old_id = service_id((
            &service.cwd,
            &service.module_dir,
            &service.kind,
            &service.name,
        ));
        let previous_id = match origin {
            "Code Launcher" => service_id((&root, origin, &service.id)),
            "JetBrains" => {
                let key = ide_key(&root, file, &service);
                if variants.contains(&key) {
                    ide_variant_id(&key, &service)
                } else {
                    service_id((key, 1usize))
                }
            }
            _ => service_id((&root, origin, &service.kind, &service.target)),
        };
        service.id = service_id((&binding.identity, &previous_id));
        service.worktree = Some(binding.clone());
        if !seen.insert(service.id.clone())
            || legacy.remove(old_id.as_str())
            || legacy.contains(previous_id.as_str())
        {
            return;
        }
        let matches = |s: &Service| {
            if inferred {
                covers(s, &service)
            } else {
                same_entry(s, &service)
            }
        };
        if saved.iter().any(matches) || result.iter().any(|item| matches(&item.service)) {
            return;
        }
        result.push(Detected {
            service,
            source: origin.into(),
            inherited: from != root,
        });
    };
    for item in scan
        .entries
        .iter()
        .filter(|item| item.source == "JetBrains")
    {
        add(item.service.clone(), &item.source, &root, &item.origin);
    }
    if let Some(source) = source {
        for service in saved.iter().filter(|s| expand(&s.cwd).starts_with(&source)) {
            add(service.clone(), "Code Launcher", &source, "");
        }
        for item in inherited {
            add(item.service, "JetBrains", &source, &item.origin);
        }
    }
    for item in scan
        .entries
        .into_iter()
        .filter(|item| item.source != "JetBrains")
    {
        let s = item.service;
        if s.kind == "npm"
            && !matches!(
                s.target.split(':').next(),
                Some("dev" | "start" | "serve" | "app" | "preview")
            )
        {
            continue;
        }
        add(s, &item.source, &root, &item.origin);
    }
    binding.check()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::Runner;
    use tempfile::tempdir;

    #[test]
    fn refresh_finds_new_and_removed_worktrees_without_descending_into_projects() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let refresh = || projects(root.to_str().unwrap()).unwrap();
        for dir in [
            ".orca-preparing/task/.git",
            "empty group",
            "repo/.draft/.git",
            "node_modules/dependency/.git",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        assert!(refresh().is_empty());

        let task = root.join("repo/task");
        let other = root.join("Other repo/task");
        fs::create_dir_all(task.join("nested/.git")).unwrap();
        fs::write(task.join(".git"), "gitdir: /repo/.git/worktrees/task").unwrap();
        fs::create_dir_all(other.join(".git")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&task, root.join("alias")).unwrap();
        let first = refresh();
        assert_eq!(first.len(), 2);
        assert_eq!(first[0].group, "Other repo");
        assert_eq!(first[0].path, other);
        assert_eq!(first[1].group, "repo");
        assert_eq!(first[1].path, task);
        fs::write(task.join("build.log"), "").unwrap();
        assert_eq!(first, refresh());

        // Simulate replacing the branch before the next 5-second poll.
        fs::rename(&task, root.join(".old")).unwrap();
        fs::create_dir(&task).unwrap();
        fs::write(task.join(".git"), "gitdir: /repo/.git/worktrees/task").unwrap();
        let replacement = refresh();
        assert_eq!(first[0], replacement[0]);
        assert_ne!(first[1].identity, replacement[1].identity);
        fs::remove_dir_all(&task).unwrap();
        assert_eq!(refresh(), first[..1]);
    }

    #[test]
    fn discovered_projects_can_run_root_services_without_scanning_subprojects() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("flat/.git")).unwrap();
        fs::create_dir_all(root.join("flat/api")).unwrap();
        fs::write(root.join("flat/main.py"), "print('orca-ready')").unwrap();
        fs::write(root.join("flat/api/main.py"), "print('nested')").unwrap();
        fs::create_dir(root.join("web")).unwrap();
        fs::write(root.join("web/package.json"), "{}").unwrap();
        let list = projects(root.to_str().unwrap()).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].group.is_empty());
        let items = services(list[0].path.to_str().unwrap(), vec![]).unwrap();
        assert_eq!(items.len(), 1);
        let service = &items[0].service;
        assert_eq!(Path::new(&service.cwd), list[0].path);
        let runner = Runner::load(root.join("services.json")).unwrap();
        runner.save(vec![service.clone()]).unwrap();
        runner.start(&service.id).unwrap();
        runner.wait_stopped(&service.id).unwrap();
        assert!(runner
            .lines(&service.id, 0)
            .iter()
            .any(|l| l.text == "orca-ready"));
    }

    fn linked(root: &Path) -> (PathBuf, PathBuf) {
        let source = root.join("main checkout");
        let git = source.join(".git/worktrees/demo");
        let task = root.join("Orca Workspace/project/feature abc");
        fs::create_dir_all(&git).unwrap();
        fs::create_dir_all(&task).unwrap();
        fs::write(task.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
        fs::write(git.join("commondir"), "../..\n").unwrap();
        fs::write(git.join("gitdir"), format!("{}/.git\n", task.display())).unwrap();
        (source, task)
    }

    #[test]
    fn replacement_does_not_reuse_a_saved_service_or_its_process() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let (_, task) = linked(&root);
        let cwd = task.to_str().unwrap();
        let file = root.join("services.json");
        let write_config = |version: &str| {
            fs::create_dir_all(task.join(".run")).unwrap();
            fs::write(
                task.join(".run/web.run.xml"),
                format!(
                    r#"<component name="ProjectRunConfigurationManager">
                <configuration name="Web" type="ShConfigurationType">
                  <option name="SCRIPT_TEXT" value="echo {version}"/>
                </configuration></component>"#
                ),
            )
            .unwrap();
        };
        write_config("first");
        let mut old = services(cwd, vec![]).unwrap().remove(0).service;
        old.target = "exec sleep 15".into();
        old.env = "VERSION=first".into();
        Runner::load(file.clone())
            .unwrap()
            .save(vec![old.clone()])
            .unwrap();
        let runner = Runner::load(file).unwrap();
        assert!(services(cwd, runner.list()).unwrap().is_empty());
        runner
            .check_control(&old.id, old.worktree.as_ref())
            .unwrap();
        runner.start(&old.id).unwrap();
        let ready = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(25));
            runner.statuses()[&old.id].pid.is_some()
        });
        let result = std::panic::catch_unwind(|| {
            assert!(ready);
            fs::rename(&task, root.join("previous")).unwrap();
            fs::create_dir_all(task.join(".git")).unwrap();
            write_config("second");
            let found = services(cwd, runner.list()).unwrap();
            assert_eq!(found.len(), 1);
            let new = &found[0].service;
            assert_ne!(new.id, old.id);
            assert_eq!(new.target, "echo second");
            assert!(new.env.is_empty());
            runner.save(vec![old.clone(), new.clone()]).unwrap();
            assert!(runner
                .check_control(&old.id, new.worktree.as_ref())
                .is_err());
            assert!(runner
                .check_control(&old.id, old.worktree.as_ref())
                .is_err());
            assert!(runner.check_control(&old.id, None).is_err());
            runner
                .check_control(&new.id, new.worktree.as_ref())
                .unwrap();
            runner.stop(&new.id);
            assert_eq!(runner.statuses()[&old.id].phase, "running");
            runner.start(&new.id).unwrap();
            runner.wait_stopped(&new.id).unwrap();
            assert!(runner
                .lines(&new.id, 0)
                .iter()
                .any(|line| line.text == "second"));
            assert_eq!(runner.running(), [old.id.clone()]);
            runner.stop(&old.id);
            runner.wait_stopped(&old.id).unwrap();
            assert!(runner.start(&old.id).is_err());
        });
        runner.shutdown();
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn nested_workspace_poll_binds_the_deepest_tree_and_rejects_its_replacement() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let outer = root.join("A");
        let inner = outer.join("B");
        fs::create_dir_all(outer.join(".git")).unwrap();
        fs::create_dir_all(inner.join(".git")).unwrap();
        let parent = project(&outer, "").unwrap().binding();
        let child = project(&inner, "").unwrap().binding();
        let legacy = Service::new("shell", "legacy", &inner.join("src/../api"), "true");
        let sibling = Service::new("shell", "sibling", &outer.join("B-old"), "true");
        let mut explicit = Service::new("shell", "parent task", &inner, "true");
        explicit.worktree = Some(parent.clone());
        let poll = |runner: &Runner, roots: &[&Path]| {
            let roots = roots
                .iter()
                .map(|p| p.to_str().unwrap().to_owned())
                .collect();
            tauri::async_runtime::block_on(crate::orca_projects(runner.clone(), roots))
        };
        let runners = [
            Runner::load(root.join("parent-first.json")).unwrap(),
            Runner::load(root.join("child-first.json")).unwrap(),
            Runner::load(root.join("later.json")).unwrap(),
        ];
        for runner in &runners {
            runner
                .save(vec![legacy.clone(), sibling.clone(), explicit.clone()])
                .unwrap();
        }
        // A folder added after the first poll can refine an unsaved observation.
        assert_eq!(poll(&runners[2], &[&root]).bindings[&legacy.id], parent);
        for (i, runner) in runners.iter().enumerate() {
            let mut roots = [&root, &outer];
            if i == 1 {
                roots.reverse();
            }
            let result = poll(runner, &[roots[0], roots[1], &root.join("unavailable")]);
            assert!(result.folders[2].error.is_some());
            assert_eq!(result.bindings[&legacy.id], child);
            assert_eq!(result.bindings[&sibling.id], parent);
            assert!(!result.bindings.contains_key(&explicit.id));
            runner.check_control(&explicit.id, Some(&parent)).unwrap();
            runner.check_control(&legacy.id, Some(&child)).unwrap();
            assert!(runner.check_control(&legacy.id, Some(&parent)).is_err());
        }
        fs::rename(&inner, outer.join(".previous")).unwrap();
        fs::create_dir_all(inner.join(".git")).unwrap();
        for runner in &runners {
            assert_eq!(poll(runner, &[&root, &outer]).bindings[&legacy.id], child);
            assert!(runner.check_control(&legacy.id, None).is_err());
            assert_eq!(poll(runner, &[&root]).bindings[&legacy.id], child);
        }
    }

    #[test]
    fn clearing_folders_invalidates_a_pending_worktree_poll() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let inner = root.join("B");
        fs::create_dir_all(inner.join(".git")).unwrap();
        let runner = Runner::load(root.join("services.json")).unwrap();
        runner
            .save(vec![Service::new("shell", "legacy", &inner, "true")])
            .unwrap();
        let pending = runner.begin_worktree_poll();
        let projects = projects(root.to_str().unwrap()).unwrap();
        tauri::async_runtime::block_on(crate::orca_projects(runner.clone(), vec![]));
        assert!(runner.observe_worktrees(pending, &projects).is_empty());
        assert!(runner.list()[0].worktree.is_none());
    }

    #[test]
    fn legacy_bindings_survive_polls_and_persist_only_on_save() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let (source, task) = linked(&root);
        let cwd = task.to_str().unwrap();
        let file = root.join("services.json");
        let runner = Runner::load(file.clone()).unwrap();
        let mut old = Service::new("npm", "Dev", &task, "dev");
        old.id = service_id((&task, "package.json", &old.kind, &old.target));
        old.target = "edited".into();
        old.tool = "npm".into();
        let manual = Service::new("shell", "Manual", &task.join("api/.."), "true");
        let template = Service::new("shell", "Template", &source, "echo template");
        let legacy = vec![old.clone(), manual.clone(), template];
        runner.save(legacy.clone()).unwrap();
        let original = fs::read(&file).unwrap();
        let package = task.join("package.json");
        let scripts = r#"{"scripts":{"dev":"vite"}}"#;
        fs::write(&package, scripts).unwrap();
        let current = project(&task, "").unwrap();
        let observe =
            |projects: &[Project]| runner.observe_worktrees(runner.begin_worktree_poll(), projects);
        let bindings = observe(&[project(&source, "").unwrap(), current]);
        assert_eq!(bindings[&old.id], bindings[&manual.id]);
        assert_eq!(observe(&[]), bindings);
        assert_eq!(fs::read(&file).unwrap(), original);
        let found = services(cwd, runner.list()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].service.target, "echo template");

        fs::rename(&task, root.join("previous")).unwrap();
        fs::create_dir_all(&task).unwrap();
        fs::write(&package, scripts).unwrap();
        assert_eq!(observe(&[project(&task, "").unwrap()]), bindings);
        // A save started before observation must not erase the bindings.
        runner.save(legacy).unwrap();
        let restored = Runner::load(file).unwrap();
        assert!(restored.start(&manual.id).is_err());
        let found = services(cwd, restored.list()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].service.target, "dev");
        assert_ne!(found[0].service.id, old.id);
    }

    #[test]
    fn copied_ide_configs_relocate_absolute_paths_before_deduplication() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let cwd = task.to_str().unwrap();
        for dir in [&source, &task] {
            fs::create_dir_all(dir.join(".run")).unwrap();
            fs::create_dir_all(dir.join("api")).unwrap();
            fs::write(dir.join("api/server.js"), "").unwrap();
            fs::write(dir.join(".run/web.run.xml"), format!(r#"<component name="ProjectRunConfigurationManager">
              <configuration name="Web" type="NodeJSConfigurationType" path-to-js-file="{0}/api/server.js"
                 application-parameters="--root=$PROJECT_DIR$ --external=&quot;{0}-other/file&quot;"/>
              <configuration name="API" type="NodeJSConfigurationType" working-dir="{0}/api"
                 path-to-js-file="$PROJECT_DIR$/api/server.js" application-parameters="{1}"/>
            </component>"#, source.display(), if dir == &task {"local"} else {"original"})).unwrap();
        }
        let items = services(cwd, vec![]).unwrap();
        assert_eq!(items.len(), 2);
        let scan = inspect(cwd).unwrap();
        for service in items
            .iter()
            .map(|d| &d.service)
            .chain(scan.entries.iter().map(|c| &c.service))
        {
            let plan = service.plan(false).unwrap();
            assert_eq!(plan.argv[1], format!("{cwd}/api/server.js"));
            if service.name == "Web" {
                assert_eq!(plan.cwd, task);
                assert_eq!(plan.argv[2], format!("--root={cwd}"));
                assert_eq!(
                    plan.argv[3],
                    format!("--external={}-other/file", source.display())
                );
            } else {
                assert_eq!(plan.cwd, task.join("api"));
                assert_eq!(plan.argv[2], "local");
            }
        }
        assert_eq!(scan.entries.len(), 2);
        assert!(scan
            .entries
            .iter()
            .all(|item| item.hint.text.contains(cwd) && item.service.worktree.is_some()));
        assert!(items.iter().all(|item| !item.inherited));
    }

    #[test]
    fn normalize_before_counting_legacy_services_even_if_directories_are_gone() {
        let home = expand("~");
        let roots = [home.join("First"), home.join("Orca")];
        assert!(is_service("uuid", "~/Orca/Repo/A/../B", &roots));
        assert!(!is_service("uuid", "~/Orca/../Other", &roots));
        assert!(is_service("uuid", "~/Elsewhere/../Orca/Repo/A", &roots));
        assert!(is_service("uuid", "~/First/task", &roots));
        assert!(!is_service("uuid", "~/First", &roots));
    }

    #[test]
    fn external_scripts_and_quoted_sibling_paths_are_not_under_the_main_checkout() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let external = format!("{} backup/app.js", source.display());
        let mut s = Service::new("node", "External", &task, &external);
        s.args = format!("--config=\"{external}\"");
        relocate(&mut s, &source, &task).unwrap();
        let plan = s.plan(false).unwrap();
        assert_eq!(plan.argv[1], external);
        assert_eq!(plan.argv[2], format!("--config={external}"));
    }

    #[test]
    fn relocated_macros_keep_argument_boundaries_and_environment_values() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        fs::create_dir_all(source.join(".run")).unwrap();
        fs::write(source.join(".run/app.run.xml"), r#"<component name="ProjectRunConfigurationManager">
          <configuration type="NodeJSConfigurationType" name="API"
            path-to-js-file="$PROJECT_DIR$/app.js"
            node-parameters="--require $PROJECT_DIR$/init.js"
            application-parameters="--root=$PROJECT_DIR$ --input=$PROJECT_DIR$/input --label 'a b' &quot;$PROJECT_DIR$/two words&quot;">
            <envs>
              <env name="APP_ROOT" value="$PROJECT_DIR$"/>
              <env name="LOOKUP" value="$PROJECT_DIR$:$PROJECT_DIR$/data"/>
              <env name="SIBLING" value="$PROJECT_DIR$-extra"/>
            </envs>
          </configuration>
        </component>"#).unwrap();
        let cwd = task.to_str().unwrap();
        let items = services(cwd, vec![]).unwrap();
        let plan = items[0].service.plan(false).unwrap();
        assert_eq!(
            plan.argv,
            [
                "node".to_string(),
                "--require".into(),
                format!("{cwd}/init.js"),
                format!("{cwd}/app.js"),
                format!("--root={cwd}"),
                format!("--input={cwd}/input"),
                "--label".into(),
                "a b".into(),
                format!("{cwd}/two words")
            ]
        );
        assert_eq!(plan.vars["APP_ROOT"], cwd);
        assert_eq!(plan.vars["LOOKUP"], format!("{cwd}:{cwd}/data"));
        assert_eq!(plan.vars["SIBLING"], format!("{}-extra", source.display()));
    }

    #[test]
    fn remapping_preserves_shell_quoting_and_unrelated_paths() {
        let root = "/work/branch 'two' $demo";
        let args = remap_paths(
            r#"--root=/main '/main/a' "/main/b" /other/main/file /main-2"#,
            "/main",
            root,
            Syntax::Shell,
        );
        assert_eq!(
            shlex::split(&args).unwrap(),
            [
                format!("--root={root}"),
                format!("{root}/a"),
                format!("{root}/b"),
                "/other/main/file".into(),
                "/main-2".into()
            ]
        );
        let command = remap_paths("cd /main && ./start", "/main", root, Syntax::Shell);
        assert_eq!(
            command,
            format!("cd {} && ./start", shlex::try_quote(root).unwrap())
        );
        let args = remap_paths(
            r"--input=/my\ project/input --root=/my project",
            "/my project",
            root,
            Syntax::Shell,
        );
        assert_eq!(
            shlex::split(&args).unwrap(),
            [format!("--input={root}/input"), format!("--root={root}")]
        );
    }

    #[test]
    fn home_relative_scripts_and_escaped_shell_commands_run_in_the_worktree() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let source = expand("~/Projects/Code Launcher");
        let task = root.join("branch 'two' $demo");
        fs::create_dir(&task).unwrap();
        fs::write(task.join("server.js"), "").unwrap();
        assert_eq!(
            home_path(&source).unwrap(),
            Path::new("~/Projects/Code Launcher")
        );
        let mut server = Service::new("node", "Web", &source, "~/Projects/Code Launcher/server.js");
        relocate(&mut server, &source, &task).unwrap();
        assert_eq!(
            Path::new(&server.plan(false).unwrap().argv[1]),
            task.join("server.js")
        );

        for path in [
            source.to_string_lossy().replace(' ', "\\ "),
            r"~/Projects/Code\ Launcher".into(),
        ] {
            let mut shell = Service::new("shell", "Run", &source, &format!("cd {path} && pwd"));
            relocate(&mut shell, &source, &task).unwrap();
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &shell.target])
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(out.status.success());
            assert_eq!(
                Path::new(String::from_utf8(out.stdout).unwrap().trim()),
                task
            );
        }
    }

    #[test]
    fn npm_node_options_load_the_worktree_module_with_spaces() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        fs::write(task.join("init.js"), "process.stdout.write('worktree')").unwrap();
        let mut npm = Service::new("npm", "Web", &source, "dev");
        npm.tool = "npm".into();
        for options in [
            format!("--require {}/init.js", source.display()),
            format!("--require \"{}/init.js\"", source.display()),
        ] {
            npm.options = options;
            let items = services(task.to_str().unwrap(), vec![npm.clone()]).unwrap();
            let plan = items[0].service.plan(false).unwrap();
            let output = std::process::Command::new("node")
                .args(["-e", ""])
                .env("NODE_OPTIONS", &plan.vars["NODE_OPTIONS"])
                .current_dir(&task)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(output.stdout, b"worktree");
        }
    }

    #[test]
    fn root_ide_can_build_a_declared_module_without_importing_nested_projects() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let cwd = task.to_str().unwrap();
        let module = task.join("services/api");
        fs::create_dir_all(&module).unwrap();
        fs::write(task.join("pom.xml"), "<project><packaging>pom</packaging><modules><module>services/api</module></modules></project>").unwrap();
        fs::write(module.join("pom.xml"), "<project/>").unwrap();
        fs::write(module.join("main.py"), "").unwrap();
        let xml = r#"<component name="ProjectRunConfigurationManager">
            <configuration name="API" type="SpringBootApplicationConfigurationType">
              <module name="api"/>
              <option name="SPRING_BOOT_MAIN_CLASS" value="demo.App"/>
              <option name="VM_PARAMETERS" value="-Ddir=$MODULE_DIR$"/>
            </configuration></component>"#;
        for dir in [&source, &task] {
            fs::create_dir_all(dir.join(".run")).unwrap();
            fs::write(dir.join(".run/api.run.xml"), xml).unwrap();
            let items = services(cwd, vec![]).unwrap();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].inherited, dir == &source);
            let api = &items[0].service;
            assert_eq!(api.cwd, cwd);
            assert_eq!(Path::new(&api.module_dir), module);
            assert_eq!(
                api.plan(false).unwrap().argv[1],
                format!("-Ddir={}", module.display())
            );
        }
        assert_eq!(
            Path::new(&inspect(cwd).unwrap().entries[0].service.module_dir),
            module
        );
    }

    #[test]
    fn orca_import_and_detection_skip_the_same_missing_environment_files() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        fs::create_dir_all(task.join(".run")).unwrap();
        fs::write(source.join("private.env"), "SECRET=main").unwrap();
        fs::write(task.join("local.env"), "BRANCH=local").unwrap();
        fs::write(task.join(".run/web.run.xml"), r#"<component name="ProjectRunConfigurationManager">
          <configuration name="Web" type="NodeJSConfigurationType" path-to-js-file="$PROJECT_DIR$/server.js">
            <option name="ENV_FILES" value="$PROJECT_DIR$/private.env;$PROJECT_DIR$/local.env"/>
          </configuration></component>"#).unwrap();
        let cwd = task.to_str().unwrap();
        let import = inspect(cwd).unwrap();
        let detected = services(cwd, vec![]).unwrap();
        for service in [&import.entries[0].service, &detected[0].service] {
            assert_eq!(Path::new(&service.env_file), task.join("local.env"));
            let plan = service.plan(true).unwrap();
            assert_eq!(plan.vars["BRANCH"], "local");
            assert!(!plan.vars.contains_key("SECRET"));
        }
        assert!(!task.join("private.env").exists());
        assert!(discover::scan(cwd).unwrap().entries[0]
            .service
            .env_file
            .contains("private.env"));
    }

    #[test]
    fn variant_keys_match_pre_binding_service_files() {
        let mut service = Service::new("node", "API", Path::new("/orc/dev"), "app.js");
        service.args = "--port 123".into();
        // Captured with the original Service schema before adding worktree.
        assert_eq!(ide_variant_id("key", &service), "orca-2fe39e9345880505");
    }

    #[test]
    fn reordering_ide_siblings_does_not_move_an_override() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let cwd = task.to_str().unwrap();
        fs::create_dir_all(source.join(".idea")).unwrap();
        let write = |ports: [u16; 2]| {
            let entries = ports
                .map(|port| {
                    format!(
                        r#"<configuration name="API" type="PythonConfigurationType">
                <option name="SCRIPT_NAME" value="$PROJECT_DIR$/api.py"/>
                <option name="PARAMETERS" value="--port={port}"/></configuration>"#
                    )
                })
                .join("");
            fs::write(
                source.join(".idea/workspace.xml"),
                format!(r#"<project><component name="RunManager">{entries}</component></project>"#),
            )
            .unwrap();
        };
        write([1000, 2000]);
        let initial = services(cwd, vec![]).unwrap();
        let mut edited = initial[0].service.clone();
        edited.args = "--port=3000".into();
        write([2000, 1000]);
        let remaining = services(cwd, vec![edited]).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].service.args, "--port=2000");
        assert_eq!(remaining[0].service.id, initial[1].service.id);
    }

    #[test]
    fn python_multiword_targets_run_once_with_the_worktree_script() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        fs::write(task.join("manage.py"), "").unwrap();
        let mut template = Service::new("python", "Django", &source, "manage.py runserver");
        template.target = format!(
            "{} runserver",
            shlex::try_quote(source.join("manage.py").to_str().unwrap()).unwrap()
        );
        let cwd = task.to_str().unwrap();
        let items = services(cwd, vec![template]).unwrap();
        assert_eq!(items.len(), 1);
        let plan = items[0].service.plan(false).unwrap();
        assert_eq!(
            plan.argv[2..],
            [format!("{cwd}/manage.py"), "runserver".into()]
        );
    }

    #[test]
    fn saved_variants_have_distinct_stable_ids_and_can_be_overridden_independently() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let cwd = task.to_str().unwrap();
        let mut node18 = Service::new("node", "Node18", &source, "app.js");
        node18.runtime = "/opt/node18".into();
        let mut node22 = Service::new("node", "Node22", &source, "app.js");
        node22.runtime = "/opt/node22".into();
        let mut templates = vec![
            Service::new("shell", "Run", &source, "echo one"),
            Service::new("shell", "Run", &source, "echo two"),
            node18,
            node22,
        ];
        let items = services(cwd, templates.clone()).unwrap();
        let ids = |items: &[Detected]| {
            items
                .iter()
                .map(|i| i.service.id.clone())
                .collect::<HashSet<_>>()
        };
        assert_eq!(ids(&items).len(), 4);
        templates.reverse();
        templates[3].name = "Renamed in main".into();
        assert_eq!(ids(&items), ids(&services(cwd, templates.clone()).unwrap()));
        let mut edited = items[0].service.clone();
        edited.name = "Edited on branch".into();
        edited.target = "echo local".into();
        templates.push(edited);
        let remaining = services(cwd, templates).unwrap();
        assert_eq!(ids(&remaining), ids(&items[1..]));
    }

    #[test]
    fn an_older_edited_suggestion_only_replaces_one_same_name_template() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let cwd = task.to_str().unwrap();
        let mut edited = Service::new("shell", "Local override", &task, "echo edited");
        edited.id = service_id((cwd, "", "shell", "Run"));
        let items = services(
            cwd,
            vec![
                Service::new("shell", "Run", &source, "echo one"),
                Service::new("shell", "Run", &source, "echo two"),
                edited,
            ],
        )
        .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].service.target, "echo two");
    }

    #[test]
    fn python_templates_cover_only_the_matching_root_fallback() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let cwd = task.to_str().unwrap();
        fs::create_dir_all(source.join(".run")).unwrap();
        fs::write(
            source.join(".run/main.run.xml"),
            r#"<component name="ProjectRunConfigurationManager">
          <configuration type="PythonConfigurationType" name="Run">
            <option name="SCRIPT_NAME" value="$PROJECT_DIR$/main.py"/>
          </configuration>
          <configuration type="PythonConfigurationType" name="Run">
            <option name="SCRIPT_NAME" value="$PROJECT_DIR$/main.py"/>
            <option name="PARAMETERS" value="--debug"/>
          </configuration>
        </component>"#,
        )
        .unwrap();
        fs::write(task.join("main.py"), "").unwrap();
        fs::write(task.join("server.py"), "").unwrap();
        let items = services(cwd, vec![]).unwrap();
        assert_eq!(items.len(), 3);
        assert!(items[0].inherited && items[1].inherited);
        assert_ne!(items[0].service.id, items[1].service.id);
        assert_eq!(items[2].service.target, "server.py");
        let remaining = services(cwd, vec![items[0].service.clone()]).unwrap();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[0].service.id, items[1].service.id);
    }

    #[test]
    fn orca_combines_original_config_and_root_script_without_samples_or_nested_ide_projects() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let app = r#"<component name="ProjectRunConfigurationManager">
            <configuration name="app" type="js.build_tools.npm">
              <package-json value="$PROJECT_DIR$/package.json"/><scripts><script value="app"/></scripts>
            </configuration></component>"#;
        fs::create_dir_all(source.join(".run")).unwrap();
        fs::write(source.join(".run/app.run.xml"), app).unwrap();
        fs::write(
            task.join("package.json"),
            r#"{"scripts":{"app":"tauri dev","dev":"vite"}}"#,
        )
        .unwrap();
        for dir in [&source, &task] {
            fs::create_dir_all(dir.join("samples/demo/.run")).unwrap();
            fs::write(dir.join("samples/demo/.run/example.run.xml"), app).unwrap();
        }
        fs::write(task.join("samples/demo/pom.xml"), "<project/>").unwrap();
        fs::write(task.join("samples/demo/main.go"), "package main").unwrap();
        fs::create_dir_all(task.join("src-tauri/src")).unwrap();
        fs::write(task.join("src-tauri/Cargo.toml"), "[package]").unwrap();
        fs::write(task.join("src-tauri/src/main.rs"), "fn main() {}").unwrap();

        let cwd = task.to_str().unwrap();
        let items = services(cwd, vec![]).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].inherited);
        assert_eq!(items[0].service.target, "app");
        assert_eq!(items[1].service.target, "dev");
        assert!(items.iter().all(|item| item.service.cwd == cwd));
        let normal = discover::scan(cwd).unwrap();
        assert!(normal
            .entries
            .iter()
            .any(|item| item.service.kind == "cargo"));
        assert!(normal.entries.iter().any(|item| item.service.kind == "go"));
    }

    #[test]
    fn goland_templates_use_worktree_paths_and_ignore_missing_environment_files() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        fs::create_dir_all(source.join(".idea")).unwrap();
        fs::write(source.join("local.env"), "ONLY_IN_MAIN=1").unwrap();
        fs::write(
            source.join(".idea/workspace.xml"),
            r#"<project><component name="RunManager">
            <configuration name="Run" type="GoApplicationRunConfiguration">
              <working_directory value="$PROJECT_DIR$"/>
              <kind value="DIRECTORY"/><directory value="$PROJECT_DIR$/cmd/api"/>
              <ENTRY IS_ENABLED="true" PARSER="env" PATH="local.env"/>
              <ENTRY IS_ENABLED="true" PARSER="env" PATH="dev.env"/>
            </configuration>
            <configuration name="Worker" type="GoApplicationRunConfiguration">
              <kind value="PACKAGE"/><package value="example.org/demo/cmd/worker"/>
            </configuration>
            <configuration name="Other branch" type="GoApplicationRunConfiguration">
              <working_directory value="$PROJECT_DIR$/other-branch"/>
            </configuration>
        </component></project>"#,
        )
        .unwrap();
        fs::write(task.join("dev.env"), "BRANCH=1").unwrap();
        for cmd in ["api", "worker"] {
            let dir = task.join("cmd").join(cmd);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("main.go"), "package main\nfunc main() {}").unwrap();
        }
        let cwd = task.to_str().unwrap();
        let items = services(cwd, vec![]).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|s| s.inherited && s.source == "JetBrains"));
        let run = &items[0].service;
        assert_eq!(run.cwd, cwd);
        assert_eq!(run.target, task.join("cmd/api").to_str().unwrap());
        assert_eq!(run.env_file, task.join("dev.env").to_str().unwrap());
        assert_eq!(run.plan(true).unwrap().vars["BRANCH"], "1");
        assert!(!task.join("local.env").exists());
        assert!(!task.join(".idea").exists());
        let mut edited = run.clone();
        edited.name = "Local API".into();
        edited.args = "--port=8888".into();
        let remaining = services(cwd, vec![edited]).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].service.name, "Worker");
    }

    #[test]
    fn only_verified_worktrees_inherit_saved_configurations() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        let mut template = Service::new("shell", "Local service", &source, "echo ok");
        template.env_file = "missing.env".into();
        template.args = format!("--input={}/input", source.display());
        let cwd = task.to_str().unwrap();
        let items = services(cwd, vec![template.clone()]).unwrap();
        assert_eq!(items.len(), 1);
        let branch = &items[0].service;
        assert_ne!(branch.id, template.id);
        assert_eq!(branch.cwd, cwd);
        assert_eq!(
            branch.plan(false).unwrap().argv.last().unwrap(),
            &format!("--input={cwd}/input")
        );
        assert!(branch.env_file.is_empty());
        fs::write(
            source.join(".git/worktrees/demo/gitdir"),
            "/other/task/.git",
        )
        .unwrap();
        assert!(services(cwd, vec![template]).unwrap().is_empty());
    }

    #[test]
    fn branch_configurations_override_templates_and_only_launch_scripts_are_suggested() {
        let tmp = tempdir().unwrap();
        let (source, task) = linked(&tmp.path().canonicalize().unwrap());
        for dir in [&task, &source] {
            fs::create_dir_all(dir.join(".run")).unwrap();
            fs::write(dir.join(".run/web.run.xml"), format!(r#"<component name="ProjectRunConfigurationManager">
              <configuration name="Web" type="js.build_tools.npm">
                <package-json value="$PROJECT_DIR$/package.json"/><scripts><script value="dev"/></scripts>
                <arguments value="{}"/>
              </configuration></component>"#, if dir == &task {"--local"} else {"--main"})).unwrap();
        }
        fs::write(task.join("package.json"), r#"{"scripts":{"dev":"vite","dev:api":"serve","build":"compile","lint":"check","test":"test"}}"#).unwrap();
        let items = services(task.to_str().unwrap(), vec![]).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| !item.inherited));
        assert_eq!(items[0].service.args, "--local");
        assert_eq!(items[1].service.target, "dev:api");
    }

    #[test]
    fn invalid_workspace_is_reported_instead_of_returning_an_empty_list() {
        let tmp = tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(projects(file.to_str().unwrap()).is_err());
        assert!(projects(".").is_err());
        assert!(projects(tmp.path().join("missing").to_str().unwrap()).is_err());
    }
}
