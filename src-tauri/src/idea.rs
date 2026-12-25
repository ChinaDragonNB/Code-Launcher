// JetBrains run configurations are data. Import never invokes a project or a toolchain.
use crate::{
    config::{expand, Result, Service},
    discover::{build_tool, files, manager, read, xml, Candidate, Scan},
    locale::Message,
};
use roxmltree::Node;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

fn value(n: Node<'_, '_>) -> String {
    n.attribute("value")
        .or_else(|| n.attribute("path"))
        .or_else(|| n.text())
        .unwrap_or("")
        .trim()
        .to_string()
}
fn child(n: Node<'_, '_>, tag: &str) -> String {
    n.children()
        .find(|x| x.has_tag_name(tag))
        .map(value)
        .unwrap_or_default()
}
fn option(n: Node<'_, '_>, name: &str) -> String {
    n.children()
        .find(|x| x.has_tag_name("option") && x.attribute("name") == Some(name))
        .map(value)
        .unwrap_or_default()
}
fn first(values: &[String]) -> String {
    values
        .iter()
        .find(|v| !v.is_empty())
        .cloned()
        .unwrap_or_default()
}
fn join(args: &[String]) -> String {
    shlex::try_join(args.iter().map(String::as_str)).unwrap_or_default()
}
fn absolute(root: &Path, s: &str) -> PathBuf {
    let path = root.join(expand(s.trim_start_matches("file://")));
    path.canonicalize().unwrap_or(path)
}
fn macros(text: &str, dir: &Path, module: &Path) -> String {
    text.replace("$PROJECT_DIR$", &dir.to_string_lossy())
        .replace("$MODULE_DIR$", &module.to_string_lossy())
        .replace("$MODULE_WORKING_DIR$", &module.to_string_lossy())
        .replace("$USER_HOME$", &expand("~").to_string_lossy())
}

type Sdks = HashMap<(String, String), String>;
fn local_sdks() -> Sdks {
    let mut map = Sdks::new();
    for ide in files(&expand("~/Library/Application Support/JetBrains")) {
        let name = ide.file_name().unwrap_or_default().to_string_lossy();
        if !["IntelliJIdea", "IdeaIC", "PyCharm", "GoLand"]
            .iter()
            .any(|p| name.starts_with(p))
            || name.contains("backup")
        {
            continue;
        }
        let Some(text) = read(&ide.join("options/jdk.table.xml")) else {
            continue;
        };
        let Some(doc) = xml(&text) else { continue };
        for sdk in doc.descendants().filter(|x| x.has_tag_name("jdk")) {
            let home =
                child(sdk, "homePath").replace("$USER_HOME$", &expand("~").to_string_lossy());
            let kind = child(sdk, "type");
            if home.is_empty() || !Path::new(&home).is_absolute() {
                continue;
            }
            if (kind == "JavaSDK" && Path::new(&home).join("bin/java").is_file())
                || (kind == "Python SDK" && Path::new(&home).is_file())
            {
                map.insert((kind, child(sdk, "name")), home);
            }
        }
    }
    map
}

struct Project<'a> {
    dir: &'a Path,
    builds: &'a [PathBuf],
    sdks: &'a Sdks,
    maven_roots: &'a HashMap<PathBuf, PathBuf>,
    sdk_name: String,
    sdk_type: String,
    modules: HashMap<String, PathBuf>,
    package_manager: String,
}

impl<'a> Project<'a> {
    fn load(
        dir: &'a Path,
        builds: &'a [PathBuf],
        maven_roots: &'a HashMap<PathBuf, PathBuf>,
        sdks: &'a Sdks,
    ) -> Self {
        let mut p = Self {
            dir,
            builds,
            maven_roots,
            sdks,
            sdk_name: String::new(),
            sdk_type: String::new(),
            modules: HashMap::new(),
            package_manager: String::new(),
        };
        if let Some(text) = read(&dir.join(".idea/misc.xml")) {
            if let Some(doc) = xml(&text) {
                if let Some(n) = doc
                    .descendants()
                    .find(|x| x.attribute("name") == Some("ProjectRootManager"))
                {
                    p.sdk_name = n.attribute("project-jdk-name").unwrap_or("").into();
                    p.sdk_type = n.attribute("project-jdk-type").unwrap_or("").into();
                }
            }
        }
        if let Some(text) = read(&dir.join(".idea/modules.xml")) {
            if let Some(doc) = xml(&text) {
                for n in doc.descendants().filter(|n| n.has_tag_name("module")) {
                    let Some(path) = n.attribute("filepath").or_else(|| n.attribute("fileurl"))
                    else {
                        continue;
                    };
                    let file = absolute(dir, &macros(path, dir, dir));
                    let Some(parent) = file.parent() else {
                        continue;
                    };
                    let mut module = if parent.ends_with(".idea") {
                        dir.to_owned()
                    } else {
                        parent.to_owned()
                    };
                    if let Some(data) = read(&file) {
                        if let Some(desc) = xml(&data) {
                            if let Some(url) = desc
                                .descendants()
                                .find(|n| n.has_tag_name("content"))
                                .and_then(|n| n.attribute("url"))
                            {
                                module = absolute(dir, &macros(url, dir, parent));
                            }
                        }
                    }
                    if let Some(name) = file.file_stem() {
                        p.modules.insert(name.to_string_lossy().into(), module);
                    }
                }
            }
        }
        p
    }

    fn module(&self, name: &str, main: &str) -> PathBuf {
        let candidates = || self.builds.iter().filter(|d| d.starts_with(self.dir));
        let name = name.strip_suffix(".main").unwrap_or(name);
        let by_name = |d: &PathBuf| {
            d.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s == name || name.ends_with(&format!(".{s}")))
        };
        if !main.is_empty() {
            let rel = main.replace('.', "/");
            let source = |d: &&PathBuf| {
                d.join(format!("src/main/java/{rel}.java")).is_file()
                    || d.join(format!("src/main/kotlin/{}.kt", rel.trim_end_matches("Kt")))
                        .is_file()
            };
            if let Some(found) = candidates().filter(source).max_by_key(|d| by_name(d)) {
                return found.clone();
            }
        }
        if let Some(found) = candidates().find(|d| by_name(d)) {
            return found.clone();
        }
        self.modules
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.dir.to_owned())
    }

    fn runtime(&self, kind: &str, requested: String, notes: &mut Vec<Message>) -> String {
        let name = if requested.is_empty() && self.sdk_type == kind {
            self.sdk_name.clone()
        } else {
            requested
        };
        if name.is_empty() || name == "project" || name == "Default" {
            return String::new();
        }
        if Path::new(&name).is_absolute() {
            return name;
        }
        if let Some(path) = self.sdks.get(&(kind.to_string(), name.clone())) {
            return path.clone();
        }
        notes.push(format!("SDK {name}").into());
        String::new()
    }

    fn parse(&self, n: Node<'_, '_>) -> Result<(Service, Vec<Message>)> {
        let ty = n.attribute("type").unwrap_or("");
        let name = n.attribute("name").unwrap_or("").trim();
        let kind = match ty {
            "SpringBootApplicationConfigurationType" => "spring",
            "Application" | "KotlinRunConfigurationType" => "java",
            "JarApplication" => "jar",
            "js.build_tools.npm" => "npm",
            "NodeJSConfigurationType" => "node",
            "PythonConfigurationType" => "python",
            "GoApplicationRunConfiguration" => "go",
            "GradleRunConfiguration" => "gradle",
            "MavenRunConfiguration" => "maven",
            "ShConfigurationType" | "FlutterRunConfigurationType" => "shell",
            _ => return Err(ty.into()),
        };
        let module_name = n
            .children()
            .find(|x| x.has_tag_name("module"))
            .and_then(|x| x.attribute("name"))
            .unwrap_or("");
        let main = first(&[
            option(n, "SPRING_BOOT_MAIN_CLASS"),
            option(n, "MAIN_CLASS_NAME"),
            option(n, "MAIN_CLASS"),
        ]);
        let module = self.module(module_name, &main);
        let resolve = |v: &str| macros(v, self.dir, &module);
        let opt = |k: &str| resolve(&option(n, k));
        let tag = |k: &str| resolve(&child(n, k));
        let attr = |k: &str| resolve(n.attribute(k).unwrap_or(""));
        let path = |v: &str| absolute(self.dir, v).to_string_lossy().to_string();
        let deep = |k: &str| {
            n.descendants()
                .find(|x| x.has_tag_name("option") && x.attribute("name") == Some(k))
        };
        let nested = |k: &str| deep(k).map(|x| resolve(&value(x))).unwrap_or_default();
        let list = |k: &str| {
            deep(k)
                .into_iter()
                .flat_map(|item| item.descendants().skip(1))
                .filter(|x| x.has_tag_name("option") && x.has_attribute("value"))
                .map(|x| resolve(&value(x)))
                .collect::<Vec<_>>()
        };
        let mut s = Service::new(kind, name, self.dir, "");
        let mut notes = Vec::new();
        let cwd = first(&[
            opt("WORKING_DIRECTORY"),
            tag("working_directory"),
            attr("working-dir"),
            opt("SCRIPT_WORKING_DIRECTORY"),
        ]);
        if !cwd.is_empty() {
            s.cwd = path(&cwd);
        }
        s.args = first(&[
            opt("PROGRAM_PARAMETERS"),
            opt("PARAMETERS"),
            tag("arguments"),
            tag("parameters"),
            tag("params"),
        ]);
        s.options = first(&[opt("VM_PARAMETERS"), opt("INTERPRETER_OPTIONS")]);
        let mut env_files = list("envFilePaths");
        for field in ["ENV_FILES", "envFilePaths", "ENV_FILE"] {
            env_files.extend(
                opt(field)
                    .split([';', '\n'])
                    .filter(|v| !v.is_empty())
                    .map(String::from),
            );
        }
        for e in n
            .descendants()
            .filter(|v| v.has_tag_name("env") || v.has_tag_name("entry"))
        {
            if e.ancestors().any(|x| x.has_tag_name("method")) {
                continue;
            }
            if e.has_tag_name("entry")
                && !e.ancestors().any(|x| {
                    matches!(
                        x.attribute("name"),
                        Some("envs" | "environmentVariables" | "environmentProperties")
                    )
                })
            {
                continue;
            }
            let Some(key) = e.attribute("name").or_else(|| e.attribute("key")) else {
                continue;
            };
            let val = resolve(e.attribute("value").unwrap_or(""));
            if val.contains(['\n', '\r']) {
                notes.push(tr!("环境变量 {key}", "environment variable {key}"));
                continue;
            }
            s.env.push_str(&format!("{key}={val}\n"));
        }
        for e in n.descendants().filter(|v| {
            v.has_tag_name("ENTRY")
                && v.attribute("IS_ENABLED") != Some("false")
                && v.attribute("PARSER") != Some("runconfig")
        }) {
            if let Some(v) = e.attribute("PATH").or_else(|| e.attribute("path")) {
                env_files.push(resolve(v));
            }
        }
        s.env_file = env_files
            .iter()
            .filter(|v| !v.is_empty())
            .map(|v| path(v))
            .collect::<Vec<_>>()
            .join("\n");
        if matches!(kind, "spring" | "java" | "jar" | "maven" | "gradle") {
            let jdk = if opt("ALTERNATIVE_JRE_PATH_ENABLED") != "false" {
                opt("ALTERNATIVE_JRE_PATH")
            } else {
                String::new()
            };
            s.runtime = self.runtime("JavaSDK", jdk, &mut notes);
        }
        match kind {
            "spring" | "java" => {
                s.target = main;
                s.profile = opt("ACTIVE_PROFILES");
                if cwd.is_empty() {
                    let work = self
                        .maven_roots
                        .get(&module)
                        .filter(|_| kind == "spring" && build_tool(&module) == "maven")
                        .unwrap_or(&module);
                    s.cwd = work.to_string_lossy().into();
                }
                let mut build = module.as_path();
                if build == self.dir && self.builds.iter().any(|d| d == Path::new(&s.cwd)) {
                    build = Path::new(&s.cwd);
                }
                if kind == "spring" || self.builds.iter().any(|d| d == build) {
                    s.mode = "direct".into();
                    s.tool = build_tool(build).into();
                    if build != Path::new(&s.cwd) {
                        s.module_dir = build.to_string_lossy().into();
                    }
                } else {
                    let out = self.dir.join("out/production").join(module_name);
                    if out.is_dir() {
                        s.options
                            .push_str(&format!(" -cp {}", join(&[out.to_string_lossy().into()])));
                    } else {
                        notes.push(tr!("类路径", "classpath"));
                    }
                }
            }
            "jar" => s.target = opt("JAR_PATH"),
            "npm" => {
                if let Some(parent) = absolute(self.dir, &tag("package-json"))
                    .parent()
                    .filter(|_| !tag("package-json").is_empty())
                {
                    s.cwd = parent.to_string_lossy().into();
                }
                let pm = tag("package-manager");
                let named_manager = |path: &str| {
                    ["pnpm", "yarn", "bun", "npm"]
                        .into_iter()
                        .find(|tool| path.split('/').any(|part| part == *tool))
                };
                // A per-configuration choice is explicit. The workspace preference
                // is only a default, often set to npm even in pnpm subprojects.
                s.tool = named_manager(&pm)
                    .or_else(|| manager(Path::new(&s.cwd)))
                    .or_else(|| named_manager(&self.package_manager))
                    .unwrap_or("npm")
                    .into();
                let scripts: Vec<_> = n
                    .children()
                    .filter(|x| x.has_tag_name("scripts"))
                    .flat_map(|x| x.children())
                    .filter(|x| x.has_tag_name("script"))
                    .map(|x| {
                        x.attribute("name")
                            .map(String::from)
                            .unwrap_or_else(|| value(x))
                    })
                    .collect();
                if scripts.len() > 1 {
                    return Err(tr!("{ty}（多个脚本）", "{ty} (multiple scripts)"));
                }
                s.target = scripts.first().cloned().unwrap_or_else(|| tag("command"));
                if matches!(s.target.as_str(), "run" | "run-script" | "install" | "ci") {
                    return Err(ty.into());
                }
                s.options = tag("node-options");
                let node = tag("node-interpreter");
                if Path::new(&node).is_absolute() {
                    s.runtime = node;
                }
            }
            "node" => {
                s.target = first(&[
                    attr("path-to-js-file"),
                    opt("JS_FILE_PATH"),
                    tag("filePath"),
                ]);
                s.options = first(&[attr("node-parameters"), tag("node-options")]);
                s.args = first(&[attr("application-parameters"), s.args]);
                let node = first(&[attr("node-interpreter"), tag("node-interpreter")]);
                if Path::new(&node).is_absolute() {
                    s.runtime = node;
                }
            }
            "python" => {
                s.target = opt("SCRIPT_NAME");
                if opt("MODULE_MODE") == "true" && !s.target.is_empty() {
                    s.target = format!("-m {}", s.target);
                }
                let sdk = first(&[opt("SDK_HOME"), opt("SDK_NAME")]);
                s.runtime = self.runtime("Python SDK", sdk, &mut notes);
                if s.runtime.is_empty() && self.dir.join(".venv/bin/python").is_file() {
                    s.runtime = self.dir.join(".venv/bin/python").to_string_lossy().into();
                }
            }
            "go" => {
                let directory = tag("directory");
                s.target = match tag("kind").as_str() {
                    "PACKAGE" => first(&[tag("package"), ".".into()]),
                    "FILE" | "FILES" => tag("filePath"),
                    _ if !directory.is_empty() => {
                        if Path::new(&directory) == Path::new(&s.cwd) {
                            ".".into()
                        } else {
                            directory
                        }
                    }
                    _ => first(&[tag("filePath"), tag("package"), ".".into()]),
                };
                s.options = first(&[tag("go_parameters"), tag("goParameters"), tag("go_options")]);
            }
            "gradle" | "maven" => {
                let gradle = kind == "gradle";
                let work = nested(if gradle {
                    "externalProjectPath"
                } else {
                    "workingDirPath"
                });
                if !work.is_empty() {
                    s.cwd = path(&work);
                }
                s.target = join(&list(if gradle { "taskNames" } else { "goals" }));
                s.options = nested("vmOptions");
                if gradle {
                    s.args = nested("scriptParameters");
                } else {
                    let pom = nested("pomFileName");
                    if !pom.is_empty() && pom != "pom.xml" {
                        s.args = join(&["-f".into(), pom]);
                    }
                }
            }
            "shell" if ty == "FlutterRunConfigurationType" => {
                let mut cmd = vec!["flutter".into(), "run".into()];
                if !opt("filePath").is_empty() {
                    cmd.extend(["-t".into(), opt("filePath")]);
                }
                cmd.extend(shlex::split(&opt("additionalArgs")).ok_or(ty)?);
                s.target = join(&cmd);
            }
            "shell" => {
                if opt("INDEPENDENT_SCRIPT_PATH") == "true" || opt("SCRIPT_PATH").is_empty() {
                    s.target = opt("SCRIPT_TEXT");
                } else {
                    let mut cmd = vec![first(&[opt("INTERPRETER_PATH"), "/bin/zsh".into()])];
                    cmd.extend(shlex::split(&opt("INTERPRETER_OPTIONS")).ok_or(ty)?);
                    cmd.push(opt("SCRIPT_PATH"));
                    cmd.extend(shlex::split(&opt("SCRIPT_OPTIONS")).ok_or(ty)?);
                    s.target = join(&cmd);
                }
                s.args.clear();
                s.options.clear();
            }
            _ => unreachable!(),
        }
        if !Path::new(&s.cwd).is_dir() {
            notes.push(tr!("工作目录", "working directory"));
        }
        if !s.runtime.is_empty() && !Path::new(&s.runtime).exists() {
            notes.push("SDK".into());
        }
        if s.env_file.lines().any(|f| !Path::new(f).is_file()) {
            notes.push(".env".into());
        }
        Ok((s, notes))
    }
}

// A child IDE workspace often contains a generated, unconfigured copy of the
// parent's launch. Never fold siblings, explicit variants, or different modules.
fn covered_default(parent: &Service, child: &Service) -> bool {
    child.kind == "spring"
        && parent.kind == child.kind
        && !child.target.is_empty()
        && parent.target == child.target
        && parent.name == child.name
        && parent.module_dir == child.module_dir
        && parent.cwd == child.cwd
        && parent.tool == child.tool
        && (child.runtime.is_empty() || parent.runtime == child.runtime)
        && child.profile.is_empty()
        && child.env.is_empty()
        && child.env_file.is_empty()
        && child.args.is_empty()
        && child.options.is_empty()
}

pub(crate) fn covers_inferred(idea: &Service, inferred: &Service) -> bool {
    if idea.kind != inferred.kind {
        return false;
    }
    fn module(s: &Service) -> &str {
        if s.module_dir.is_empty() {
            &s.cwd
        } else {
            &s.module_dir
        }
    }
    match inferred.kind.as_str() {
        "spring" => {
            (inferred.target.is_empty() || inferred.target == idea.target)
                && module(idea) == module(inferred)
        }
        "npm" => {
            idea.cwd == inferred.cwd && idea.target == inferred.target && idea.tool == inferred.tool
        }
        _ => false,
    }
}

pub(crate) fn import(scan: &mut Scan, root: &Path) {
    if scan.projects.is_empty() {
        return;
    }
    let sdks = local_sdks();
    let mut fallback = std::mem::take(&mut scan.entries);
    let mut seen = HashSet::new();
    let mut entries: Vec<(&Path, Candidate)> = Vec::new();
    for dir in &scan.projects {
        let mut project = Project::load(dir, &scan.builds, &scan.maven_roots, &sdks);
        let mut paths = vec![dir.join(".idea/workspace.xml")];
        for folder in [".idea/runConfigurations", ".run"] {
            paths.extend(
                files(&dir.join(folder))
                    .into_iter()
                    .filter(|p| p.extension().is_some_and(|e| e == "xml")),
            );
        }
        for file in paths {
            let Some(text) = read(&file) else { continue };
            let origin = file
                .strip_prefix(root)
                .unwrap_or(&file)
                .to_string_lossy()
                .to_string();
            let Some(doc) = xml(&text) else {
                scan.skipped.push(origin.into());
                continue;
            };
            if let Some(data) = doc
                .descendants()
                .find(|x| x.attribute("name") == Some("PropertiesComponent"))
                .and_then(|x| x.text())
                .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
            {
                project.package_manager = data["keyToString"]["nodejs_package_manager_path"]
                    .as_str()
                    .unwrap_or("")
                    .into();
            }
            for n in doc.descendants().filter(|x| {
                x.has_tag_name("configuration")
                    && x.has_attribute("type")
                    && x.has_attribute("name")
                    && x.attribute("default") != Some("true")
                    && x.parent().is_some_and(|p| {
                        p.has_tag_name("component")
                            && matches!(
                                p.attribute("name"),
                                Some("RunManager" | "ProjectRunConfigurationManager") | None
                            )
                    })
            }) {
                if entries.len() >= 500 {
                    scan.limited = true;
                    break;
                }
                let (s, notes) = match project.parse(n) {
                    Ok(row) => row,
                    Err(kind) => {
                        scan.skipped.push(kind);
                        continue;
                    }
                };
                let mut spec = s.clone();
                spec.id.clear();
                if !seen.insert(serde_json::to_string(&spec).unwrap_or_default())
                    || entries.iter().any(|(ancestor, row)| {
                        *ancestor != dir
                            && dir.starts_with(ancestor)
                            && covered_default(&row.service, &s)
                    })
                {
                    scan.merged += 1;
                    continue;
                }
                let Ok(_) = s.plan(false) else {
                    scan.skipped
                        .push(n.attribute("type").unwrap_or("IDEA").into());
                    continue;
                };
                // Keep program arguments, credentials and environment values out of the import preview.
                let hint = match s.kind.as_str() {
                    "shell" => s.cwd.clone(),
                    "npm" => format!("{} run {}  ·  {}", s.tool, s.target, s.cwd),
                    _ => format!("{}  ·  {}", s.target, s.cwd),
                };
                entries.push((
                    dir.as_path(),
                    Candidate {
                        service: s,
                        source: "JetBrains".into(),
                        hint: hint.into(),
                        origin: origin.clone(),
                        warnings: notes,
                    },
                ));
            }
        }
    }
    fallback.retain(|candidate| {
        !entries
            .iter()
            .any(|(_, row)| covers_inferred(&row.service, &candidate.service))
    });
    scan.entries.extend(entries.into_iter().map(|(_, row)| row));
    let left = 500 - scan.entries.len();
    if fallback.len() > left {
        scan.limited = true;
    }
    scan.entries.extend(fallback.into_iter().take(left));
}
