// Build steps use the same process group, output readers and stop handling as service runs.
// They finish before the service process starts, so compiler ports never reach the service tree.
use crate::{
    config::{Plan, Preparation, Result, Service},
    discover,
};
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io,
    path::{Path, PathBuf},
};

fn stage(plan: &Plan, argv: Vec<String>) -> Plan {
    Plan {
        cwd: plan.cwd.clone(),
        vars: plan.vars.clone(),
        argv,
        preparation: Preparation::None,
    }
}

pub fn prepare(
    service: &Service,
    plan: &mut Plan,
    cache: &Path,
    rebuild: bool,
    mut build: impl FnMut(&Plan) -> Result<()>,
    mut log: impl FnMut(crate::locale::Message),
) -> Result<()> {
    let step = std::mem::replace(&mut plan.preparation, Preparation::None);
    if matches!(step, Preparation::None) {
        return Ok(());
    }
    let mut key = DefaultHasher::new();
    service.id.hash(&mut key);
    let cache = cache.join(format!("{:016x}", key.finish()));
    fs::create_dir_all(&cache).map_err(|e| {
        tr!(
            "无法创建构建缓存 ({e})",
            "Could not create the build cache ({e})"
        )
    })?;
    match step {
        Preparation::Go(mut argv) => {
            let binary = cache.join("service").to_string_lossy().to_string();
            argv[3] = binary.clone();
            build(&stage(plan, argv))?;
            plan.argv[0] = binary;
        }
        Preparation::Java(index) => {
            let runtime_dir = plan.cwd.clone();
            if !service.module_dir.trim().is_empty() {
                plan.cwd = runtime_dir.join(crate::config::expand(&service.module_dir));
            }
            if service.target.trim().is_empty() {
                let mut classes = vec![];
                discover::spring_classes(&plan.cwd.join("src/main"), 18, &mut 2500, &mut classes);
                if classes.len() != 1 {
                    return Err(tr!(
                        "无法确定唯一的 Spring Boot 主类，请填写主类全名或使用插件启动",
                        "Could not identify a single Spring Boot main class. Enter the fully qualified class name or use the plugin."
                    ));
                }
                plan.argv[index + 1] = classes.remove(0);
            }
            if rebuild && cache.join("signature").is_file() {
                fs::remove_file(cache.join("signature")).map_err(|e| e.to_string())?;
            }
            let main = plan.argv[index + 1].clone();
            plan.argv[index] = classpath(plan, service, &main, &cache, &mut build, &mut log)?;
            plan.cwd = runtime_dir;
        }
        Preparation::None => {}
    }
    Ok(())
}

fn fingerprint(path: &Path, hash: &mut DefaultHasher) -> io::Result<()> {
    path.hash(hash);
    let meta = fs::symlink_metadata(path)?;
    meta.len().hash(hash);
    meta.modified()?.hash(hash);
    if meta.is_symlink() {
        return Err(io::Error::other("symlink"));
    }
    if meta.is_dir() {
        let mut paths = fs::read_dir(path)?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<io::Result<Vec<_>>>()?;
        paths.sort();
        for child in paths {
            fingerprint(&child, hash)?;
        }
    }
    Ok(())
}

// Cache only single-module projects with a conventional source layout.
// Let Gradle handle incremental work for multi-project builds.
fn signature(plan: &Plan, gradle: bool, main: &str) -> Option<String> {
    let mut hash = DefaultHasher::new();
    plan.cwd.hash(&mut hash);
    plan.vars.hash(&mut hash);
    for key in ["JAVA_HOME", "PATH"] {
        crate::platform::login_env().get(key).hash(&mut hash);
    }
    gradle.hash(&mut hash);
    main.hash(&mut hash);
    let files: &[&str] = if gradle {
        &[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
            "gradle.properties",
            "gradle",
            "gradlew",
            "buildSrc",
        ]
    } else {
        &["pom.xml", ".mvn", "mvnw"]
    };
    for dir in plan.cwd.ancestors() {
        for file in files {
            let path = dir.join(file);
            if !path.exists() {
                continue;
            }
            if dir != plan.cwd || *file == "buildSrc" {
                return None;
            }
            if file.starts_with("settings.gradle")
                && fs::read_to_string(&path).ok()?.contains("include")
            {
                return None;
            }
            fingerprint(&path, &mut hash).ok()?;
        }
    }
    fingerprint(&plan.cwd.join("src/main"), &mut hash).ok()?;
    Some(format!("{:016x}", hash.finish()))
}

const GRADLE_INIT: &str = r#"
allprojects { project ->
    if (project.projectDir.canonicalFile != gradle.startParameter.currentDir.canonicalFile) return
    project.plugins.withId('java') {
        project.tasks.register('codeLauncherClasspath') {
            dependsOn project.tasks.named('classes'), project.sourceSets.main.runtimeClasspath
            doLast {
                def main = project.sourceSets.main
                new File(System.getenv('CODE_LAUNCHER_CP')).text = main.runtimeClasspath.asPath
            }
        }
    }
}
"#;

fn read_cp(cwd: &Path, file: &Path, gradle: bool) -> Result<Vec<PathBuf>> {
    let raw = fs::read_to_string(file).map_err(|e| {
        tr!(
            "无法读取运行时类路径 ({e})",
            "Could not read the runtime classpath ({e})"
        )
    })?;
    let mut paths = vec![];
    if !gradle {
        paths.push(cwd.join("target/classes"));
    }
    paths.extend(std::env::split_paths(raw.trim()).filter(|p| !p.as_os_str().is_empty()));
    Ok(paths)
}

fn classpath(
    plan: &Plan,
    service: &Service,
    main: &str,
    cache: &Path,
    build: &mut impl FnMut(&Plan) -> Result<()>,
    log: &mut impl FnMut(crate::locale::Message),
) -> Result<String> {
    let dir = &plan.cwd;
    let gradle = service.tool == "gradle";
    let cp = cache.join("classpath.txt");
    let stamp = cache.join("signature");
    let key = signature(plan, gradle, main).map(|key| format!("{key}:{}", service.build_bin));
    let cached = key.is_some()
        && fs::read_to_string(&stamp).ok() == key
        && read_cp(dir, &cp, gradle).is_ok_and(|paths| {
            let class = format!("{}.class", main.replace('.', "/"));
            paths.iter().any(|p| p.join(&class).is_file())
                && paths.iter().all(|p| {
                    p.exists()
                        || (gradle && p.starts_with(dir.join("build")) && p.extension().is_none())
                })
        });
    if cached {
        log(tr!(
            "源码和构建配置未变化，复用已编译的类和运行时类路径",
            "Source and build settings are unchanged. Reusing compiled classes and the runtime classpath."
        ));
    } else {
        for p in [&stamp, &cp] {
            if let Err(e) = fs::remove_file(p) {
                if e.kind() != io::ErrorKind::NotFound {
                    return Err(e.to_string().into());
                }
            }
        }
        let mut step = stage(plan, service.build_tool(dir));
        if gradle {
            let init = cache.join("launcher.init.gradle");
            fs::write(&init, GRADLE_INIT).map_err(|e| e.to_string())?;
            step.vars
                .insert("CODE_LAUNCHER_CP".into(), cp.to_string_lossy().into());
            step.argv.extend(
                [
                    "--no-daemon",
                    "--console=plain",
                    "--no-configuration-cache",
                    "-I",
                    &init.to_string_lossy(),
                    "codeLauncherClasspath",
                ]
                .map(String::from),
            );
        } else {
            step.argv.extend(
                [
                    "-B",
                    "-ntp",
                    "compile",
                    "dependency:build-classpath",
                    "-DincludeScope=runtime",
                ]
                .map(String::from),
            );
            step.argv
                .push(format!("-Dmdep.outputFile={}", cp.display()));
        }
        build(&step)?;
    }
    let paths = read_cp(dir, &cp, gradle)?;
    if !cached {
        if let Some(key) = key {
            fs::write(stamp, key).map_err(|e| e.to_string())?;
        }
    }
    std::env::join_paths(paths)
        .map(|v| v.to_string_lossy().into_owned())
        .map_err(|e| e.to_string().into())
}
