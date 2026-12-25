use crate::locale::Message;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, Message>;
pub type Env = BTreeMap<String, String>;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    pub identity: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Service {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<Worktree>,
    pub name: String,
    pub kind: String,
    pub cwd: String,
    pub module_dir: String,
    pub tool: String,
    pub mode: String,
    #[serde(skip)]
    pub build_bin: String,
    pub target: String,
    pub runtime: String,
    pub profile: String,
    pub args: String,
    pub options: String,
    pub env: String,
    pub env_file: String,
}

pub fn expand(path: &str) -> PathBuf {
    let home = env::var_os("HOME").unwrap_or_default();
    match path.trim() {
        "~" => home.into(),
        p if p.starts_with("~/") => PathBuf::from(home).join(&p[2..]),
        p => PathBuf::from(p),
    }
}

pub fn load<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
            tr!(
                "配置文件解析失败，请检查 {} ({e})",
                "Could not parse the configuration file. Check {} ({e})",
                path.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.to_string().into()),
    }
}

pub fn store(path: &Path, services: &impl Serialize) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let write = || -> std::io::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        serde_json::to_writer_pretty(&mut file, services)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = fs::remove_file(tmp);
        tr!("保存失败 ({e})", "Could not save the configuration ({e})")
    })
}

fn variables(input: &str) -> Result<Env> {
    let mut env = Env::new();
    for (i, line) in input.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || {
            tr!(
                "第 {} 行环境变量无效，请使用 KEY=value",
                "Invalid environment variable on line {}. Use KEY=value.",
                i + 1
            )
        };
        let (key, value) = line
            .strip_prefix("export ")
            .unwrap_or(line)
            .split_once('=')
            .ok_or_else(bad)?;
        let key = key.trim();
        if key.is_empty()
            || !key
                .bytes()
                .enumerate()
                .all(|(i, c)| c == b'_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
        {
            return Err(bad());
        }
        let v = value.trim();
        let v = if v.len() >= 2
            && ((v.starts_with('"') && v.ends_with('"'))
                || (v.starts_with('\'') && v.ends_with('\'')))
        {
            &v[1..v.len() - 1]
        } else {
            v
        };
        env.insert(key.to_string(), v.to_string());
    }
    Ok(env)
}

fn words(value: &str) -> Result<Vec<String>> {
    shlex::split(value).ok_or_else(|| tr!("参数中的引号没有配对", "Unmatched quote in arguments."))
}

// Python and Go targets may be a single path with spaces or a list of words.
pub(crate) fn entry_words(cwd: &Path, target: &str) -> Result<Vec<String>> {
    let entry = expand(target);
    if cwd.join(&entry).exists() {
        Ok(vec![entry.to_string_lossy().into()])
    } else {
        words(target)
    }
}

pub enum Preparation {
    None,
    Go(Vec<String>),
    Java(usize),
}

#[derive(PartialEq)]
enum EnvFiles {
    Skip,
    Preview,
    Required,
}

pub struct Plan {
    pub preparation: Preparation,
    pub cwd: PathBuf,
    pub argv: Vec<String>,
    pub vars: Env,
}

impl Plan {
    pub fn display(&self) -> String {
        let show = |args: &[String]| {
            shlex::try_join(args.iter().map(String::as_str)).unwrap_or_else(|_| args.join(" "))
        };
        match &self.preparation {
            Preparation::Go(build) => format!("{} && {}", show(build), show(&self.argv)),
            _ => show(&self.argv),
        }
    }

    pub fn command(&self, login: &Env) -> Result<Command> {
        if !self.cwd.is_dir() {
            return Err(tr!(
                "找不到工作目录 {}",
                "Working directory not found at {}",
                self.cwd.display()
            ));
        }
        let mut vars = login.clone();
        vars.extend(self.vars.clone());
        if self.vars.contains_key("JAVA_HOME")
            && self.argv[0] == "java"
            && !expand(&vars["JAVA_HOME"]).join("bin/java").is_file()
        {
            return Err(tr!(
                "找不到 JDK，请检查 JAVA_HOME 目录 {}",
                "JDK not found. Check the JAVA_HOME directory {}",
                vars["JAVA_HOME"]
            ));
        }
        let mut paths = Vec::new();
        if let Some(node) = vars.remove("CODE_LAUNCHER_NODE") {
            let path = expand(&node);
            if !path.is_file() {
                return Err(tr!(
                    "找不到 Node 可执行文件 {node}",
                    "Node executable not found at {node}"
                ));
            }
            if let Some(bin) = path.parent() {
                paths.push(bin.to_owned());
            }
        }
        if let Some(java) = vars.get("JAVA_HOME") {
            paths.push(expand(java).join("bin"));
        }
        let path = vars
            .get("PATH")
            .cloned()
            .or_else(|| env::var("PATH").ok())
            .unwrap_or_default();
        paths.extend(env::split_paths(&path));
        paths.extend(
            [
                "~/.cargo/bin",
                "/opt/homebrew/bin",
                "/usr/local/bin",
                "/usr/bin",
                "/bin",
                "/usr/sbin",
                "/sbin",
            ]
            .map(expand),
        );
        let mut cmd = Command::new(&self.argv[0]);
        if self.argv[0].ends_with("/go") && !self.vars.contains_key("GOROOT") {
            cmd.env_remove("GOROOT");
            vars.remove("GOROOT");
        }
        cmd.args(&self.argv[1..])
            .current_dir(&self.cwd)
            .envs(vars)
            .env("PATH", env::join_paths(paths).map_err(|e| e.to_string())?);
        Ok(cmd)
    }
}

impl Service {
    pub fn new(kind: &str, name: &str, cwd: &Path, target: &str) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            kind: kind.into(),
            mode: if kind == "spring" {
                "direct".into()
            } else {
                String::new()
            },
            cwd: cwd.to_string_lossy().into(),
            target: target.into(),
            ..Self::default()
        }
    }

    pub fn build_tool(&self, cwd: &Path) -> Vec<String> {
        let gradle = self.kind == "gradle"
            || (matches!(self.kind.as_str(), "java" | "spring") && self.tool == "gradle");
        let (wrapper, tool) = if gradle {
            ("gradlew", "gradle")
        } else {
            ("mvnw", "mvn")
        };
        if cwd.join(wrapper).is_file() {
            return vec!["/bin/sh".into(), format!("./{wrapper}")];
        }
        for parent in cwd.ancestors().skip(1) {
            let is_project = if gradle {
                [
                    "settings.gradle",
                    "settings.gradle.kts",
                    "build.gradle",
                    "build.gradle.kts",
                ]
                .iter()
                .any(|f| parent.join(f).is_file())
            } else {
                parent.join("pom.xml").is_file()
            };
            let file = parent.join(wrapper);
            if is_project && file.is_file() {
                return vec!["/bin/sh".into(), file.to_string_lossy().into()];
            }
        }
        vec![if self.build_bin.is_empty() {
            tool.into()
        } else {
            self.build_bin.clone()
        }]
    }

    pub fn preview(&self) -> Result<Message> {
        // Only direct Spring launches derive a command-line argument from .env.
        let files = if self.kind == "spring" && self.mode == "direct" {
            EnvFiles::Preview
        } else {
            EnvFiles::Skip
        };
        let mut plan = self.make_plan(files)?;
        let text = plan.display();
        // Translate only the slots that the build step will fill, never user arguments.
        match &mut plan.preparation {
            Preparation::Go(build) => {
                build[3] = "<executable>".into();
                plan.argv[0] = build[3].clone();
            }
            Preparation::Java(index) => {
                plan.argv[*index] = "<runtime classpath>".into();
                if self.target.trim().is_empty() {
                    plan.argv[*index + 1] = "<auto-detected main class>".into();
                }
            }
            Preparation::None => return Ok(text.into()),
        }
        Ok(Message::translated(text, plan.display()))
    }

    pub fn plan(&self, read_files: bool) -> Result<Plan> {
        self.make_plan(if read_files {
            EnvFiles::Required
        } else {
            EnvFiles::Skip
        })
    }

    fn make_plan(&self, files: EnvFiles) -> Result<Plan> {
        if self.name.trim().is_empty() {
            return Err(tr!("请填写服务名称", "Enter a service name."));
        }
        let cwd = if self.kind == "shell" && self.cwd.trim().is_empty() {
            expand("~")
        } else {
            expand(&self.cwd)
        };
        if !cwd.is_absolute() {
            return Err(tr!(
                "请选择工作目录或输入绝对路径",
                "Choose a working directory or enter an absolute path."
            ));
        }
        let mut vars = Env::new();
        if files != EnvFiles::Skip {
            for path in self
                .env_file
                .lines()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                let file = cwd.join(expand(path));
                // Preview also runs while editing and saving an unfinished path.
                // Keep missing files editable and never try to preview a pipe.
                if files == EnvFiles::Preview && !file.is_file() {
                    continue;
                }
                let values = fs::read_to_string(&file)
                    .map_err(|e| {
                        tr!(
                            "读取 {} 失败 ({e})",
                            "Could not read {} ({e})",
                            file.display()
                        )
                    })
                    .and_then(|contents| variables(&contents));
                match values {
                    Ok(values) => vars.extend(values),
                    Err(_) if files == EnvFiles::Preview => continue,
                    Err(error) => return Err(error),
                }
            }
        }
        vars.extend(variables(&self.env)?);
        let target = self.target.trim();
        let runtime = self.runtime.trim();
        let opts = self.options.trim();
        if target.is_empty() && !matches!(self.kind.as_str(), "spring" | "cargo") {
            return Err(tr!(
                "请填写启动入口或命令",
                "Enter an entry point or command."
            ));
        }
        let mut args = words(&self.args)?;
        let mut preparation = Preparation::None;
        let mut argv = vec![];
        let mut push = |s: &str| argv.push(s.to_owned());
        if !runtime.is_empty()
            && matches!(
                self.kind.as_str(),
                "spring" | "jar" | "java" | "maven" | "gradle"
            )
        {
            vars.insert("JAVA_HOME".into(), expand(runtime).to_string_lossy().into());
        }
        // Pipe capture disables Spring Boot's terminal detection. Match IDEA's
        // default while respecting explicit VM, application and environment settings.
        let spring_color = self.kind == "spring"
            && !vars.contains_key("NO_COLOR")
            && env::var_os("NO_COLOR").is_none()
            && !vars.contains_key("SPRING_OUTPUT_ANSI_ENABLED")
            && env::var_os("SPRING_OUTPUT_ANSI_ENABLED").is_none()
            && !opts.contains("-Dspring.output.ansi.enabled=")
            && !args
                .iter()
                .any(|arg| arg.starts_with("--spring.output.ansi.enabled="))
            && !["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"]
                .iter()
                .any(|key| {
                    vars.get(*key)
                        .cloned()
                        .or_else(|| env::var(key).ok())
                        .is_some_and(|value| value.contains("-Dspring.output.ansi.enabled="))
                });
        if spring_color && self.mode != "direct" {
            vars.insert("SPRING_OUTPUT_ANSI_ENABLED".into(), "always".into());
        }
        match self.kind.as_str() {
            "node" => {
                if runtime.is_empty() {
                    push("node")
                } else {
                    push(&expand(runtime).to_string_lossy())
                }
                argv.extend(words(opts)?);
                argv.push(expand(target).to_string_lossy().into());
            }
            "npm" => {
                if !matches!(self.tool.as_str(), "npm" | "pnpm" | "yarn" | "bun") {
                    return Err(tr!("请选择包管理器", "Choose a package manager."));
                }
                if !runtime.is_empty() {
                    vars.insert("CODE_LAUNCHER_NODE".into(), runtime.into());
                }
                if !opts.is_empty() {
                    vars.insert("NODE_OPTIONS".into(), opts.into());
                }
                push(&self.tool);
                push("run");
                push(target);
                if self.tool == "npm" && args.first().is_some_and(|a| a != "--") {
                    push("--");
                }
            }
            "spring" | "java" if self.mode == "direct" => {
                push("java");
                argv.extend(words(opts)?);
                if !self.profile.trim().is_empty() {
                    argv.push(format!("-Dspring.profiles.active={}", self.profile.trim()));
                }
                if spring_color {
                    argv.push("-Dspring.output.ansi.enabled=always".into());
                }
                argv.push("-cp".into());
                preparation = Preparation::Java(argv.len());
                argv.push("<运行时类路径>".into());
                argv.push(
                    if target.is_empty() {
                        "<自动识别主类>"
                    } else {
                        target
                    }
                    .into(),
                );
            }
            "spring" | "maven" | "gradle" => {
                let gradle = self.kind == "gradle"
                    || (matches!(self.kind.as_str(), "java" | "spring") && self.tool == "gradle");
                argv.extend(self.build_tool(&cwd));
                let mut push = |s: &str| argv.push(s.to_owned());
                if self.kind != "spring" {
                    if !opts.is_empty() {
                        vars.insert(
                            if gradle { "GRADLE_OPTS" } else { "MAVEN_OPTS" }.into(),
                            opts.into(),
                        );
                    }
                    argv.extend(words(target)?);
                } else if gradle {
                    push("bootRun");
                    if !self.profile.is_empty() {
                        vars.insert("SPRING_PROFILES_ACTIVE".into(), self.profile.clone());
                    }
                    if !opts.is_empty() {
                        vars.insert("JAVA_TOOL_OPTIONS".into(), opts.into());
                    }
                    if !self.args.trim().is_empty() {
                        push(&format!("--args={}", self.args));
                    }
                    args.clear();
                } else {
                    if !self.module_dir.trim().is_empty() {
                        let module = cwd.join(expand(&self.module_dir));
                        push("-f");
                        push(&module.join("pom.xml").to_string_lossy());
                        push(&format!(
                            "-Dspring-boot.run.workingDirectory={}",
                            cwd.display()
                        ));
                    }
                    push("spring-boot:run");
                    for (key, value) in [
                        ("main-class", target),
                        ("profiles", &self.profile),
                        ("jvmArguments", opts),
                        ("arguments", &self.args),
                    ] {
                        if !value.is_empty() {
                            push(&format!("-Dspring-boot.run.{key}={value}"));
                        }
                    }
                    args.clear();
                }
            }
            "java" | "jar" => {
                push("java");
                argv.extend(words(opts)?);
                if self.kind == "jar" {
                    argv.push("-jar".into());
                }
                argv.push(expand(target).to_string_lossy().into());
            }
            "python" => {
                let python = if !runtime.is_empty() {
                    expand(runtime)
                } else if cwd.join(".venv/bin/python").is_file() {
                    cwd.join(".venv/bin/python")
                } else {
                    "python3".into()
                };
                push(&python.to_string_lossy());
                push("-u");
                argv.extend(words(opts)?);
                argv.extend(entry_words(&cwd, target)?);
            }
            "go" => {
                let bin = if runtime.is_empty() {
                    "go".to_string()
                } else {
                    expand(runtime).to_string_lossy().into()
                };
                let mut build = vec![bin, "build".into(), "-o".into(), "<可执行文件>".into()];
                build.extend(words(opts)?);
                build.extend(entry_words(&cwd, target)?);
                preparation = Preparation::Go(build);
                push("<可执行文件>");
            }
            "cargo" => {
                push("cargo");
                push("run");
                if !target.is_empty() {
                    push("--bin");
                    push(target);
                }
                if !args.is_empty() {
                    push("--");
                }
            }
            "shell" => {
                push("/bin/zsh");
                push("-c");
                push(&self.target);
            }
            _ => {
                return Err(tr!(
                    "暂不支持此类配置",
                    "This configuration type is not supported."
                ))
            }
        }
        argv.extend(args);
        Ok(Plan {
            cwd,
            argv,
            vars,
            preparation,
        })
    }
}
