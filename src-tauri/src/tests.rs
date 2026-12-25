use super::*;
use std::{net::TcpStream, time::Instant};
use tempfile::tempdir;

#[test]
fn import_idea_and_nested_scripts() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    fs::create_dir_all(dir.join(".idea")).unwrap();
    fs::create_dir_all(dir.join("front end")).unwrap();
    fs::write(
        dir.join("front end/package.json"),
        r#"{"scripts":{"dev":"vite","start":"node index.js"}}"#,
    )
    .unwrap();
    fs::write(dir.join("front end/pnpm-lock.yaml"), "").unwrap();
    fs::write(dir.join(".idea/workspace.xml"),r#"<project><component name="RunManager">
    <configuration name="Portal" type="SpringBootApplicationConfigurationType">
    <option name="SPRING_BOOT_MAIN_CLASS" value="com.demo.App"/>
    <option name="ACTIVE_PROFILES" value="local"/>
    <envs><env name="A" value="x&amp;y"/><env name="NO_COLOR" value="1"/></envs></configuration>
    <configuration name="web" type="js.build_tools.npm"><package-json value="$PROJECT_DIR$/front end/package.json"/>
    <command value="run"/><scripts><script value="dev"/></scripts></configuration>
    </component></project>"#).unwrap();
    let scan = discover::scan(dir.to_str().unwrap()).unwrap();
    // IDEA's dev script replaces the matching inferred entry. The unrelated
    // package.json script must still be available under All Entries.
    assert_eq!(scan.entries.len(), 3);
    assert_eq!(scan.entries[1].service.tool, "pnpm");
    assert_eq!(scan.entries[2].service.target, "start");
    let mut spec = scan.entries[0].service.clone();
    assert_eq!(spec.plan(true).unwrap().vars["NO_COLOR"], "1");
    assert_eq!(
        spec.plan(true).unwrap().argv,
        [
            "java",
            "-Dspring.profiles.active=local",
            "-cp",
            "<运行时类路径>",
            "com.demo.App"
        ]
    );
    spec.mode = "plugin".into();
    let spring = spec.plan(true).unwrap();
    assert_eq!(spring.vars["A"], "x&y");
    assert!(spring
        .argv
        .contains(&"-Dspring-boot.run.main-class=com.demo.App".to_string()));
    assert!(spring
        .argv
        .contains(&"-Dspring-boot.run.profiles=local".to_string()));
    assert_eq!(scan.entries[1].service.target, "dev");
    assert_eq!(scan.entries[2].service.tool, "pnpm");
}

#[test]
fn spring_console_color_respects_launch_overrides() {
    // Exercise the real inherited environment without modifying other parallel tests.
    if std::env::var_os("CODE_LAUNCHER_TEST_COLOR").is_none() {
        for no_color in [false, true] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args([
                    "--exact",
                    "tests::spring_console_color_respects_launch_overrides",
                ])
                .env("CODE_LAUNCHER_TEST_COLOR", "1")
                .env_remove("NO_COLOR")
                .env_remove("SPRING_OUTPUT_ANSI_ENABLED")
                .env_remove("JAVA_TOOL_OPTIONS")
                .env_remove("JDK_JAVA_OPTIONS")
                .env_remove("_JAVA_OPTIONS");
            if no_color {
                child.env("NO_COLOR", "1");
            }
            assert!(child.status().unwrap().success());
        }
        return;
    }
    let temp = tempdir().unwrap();
    let mut s = Service::new("spring", "demo", temp.path(), "demo.App");
    let flag = "-Dspring.output.ansi.enabled=always";
    let color = std::env::var_os("NO_COLOR").is_none();
    assert_eq!(s.plan(true).unwrap().argv.iter().any(|v| v == flag), color);
    assert_eq!(s.preview().unwrap().text.contains(flag), color);
    s.options = "-Dspring.output.ansi.enabled=never".into();
    let argv = s.plan(true).unwrap().argv;
    assert!(argv.contains(&s.options));
    assert!(!argv.iter().any(|v| v == flag));
    s.options.clear();
    s.args = "--spring.output.ansi.enabled=detect".into();
    assert!(!s.plan(true).unwrap().argv.iter().any(|v| v == flag));
    s.args.clear();
    s.mode = "plugin".into();
    for tool in ["gradle", "maven"] {
        s.tool = tool.into();
        assert_eq!(
            s.plan(true)
                .unwrap()
                .vars
                .get("SPRING_OUTPUT_ANSI_ENABLED")
                .map(String::as_str),
            color.then_some("always")
        );
    }
    fs::write(temp.path().join(".env"), "SPRING_OUTPUT_ANSI_ENABLED=never").unwrap();
    s.env_file = ".env".into();
    assert_eq!(
        s.plan(true).unwrap().vars["SPRING_OUTPUT_ANSI_ENABLED"],
        "never"
    );
    s.mode = "direct".into();
    for contents in [
        "SPRING_OUTPUT_ANSI_ENABLED=never",
        "NO_COLOR=1",
        "JAVA_TOOL_OPTIONS=-Dspring.output.ansi.enabled=detect",
    ] {
        fs::write(temp.path().join(".env"), contents).unwrap();
        let preview = s.preview().unwrap();
        assert_eq!(preview.text, s.plan(true).unwrap().display());
        assert!(!preview.text.contains(flag));
        assert!(!preview.get(true).contains(flag));
    }
    fs::write(temp.path().join(".env"), "PRIVATE=not-for-display").unwrap();
    let preview = s.preview().unwrap();
    assert_eq!(preview.text.contains(flag), color);
    assert!(!preview.text.contains("not-for-display"));
    s.env_file = "missing.env".into();
    assert!(s.preview().is_ok());
    assert!(s.plan(true).is_err());
    s.env_file.clear();
    s.kind = "java".into();
    assert!(!s.plan(true).unwrap().argv.iter().any(|v| v == flag));
}

#[test]
fn wrapper_quotes_and_env_file() {
    let temp = tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("mvnw"), "").unwrap();
    fs::write(
        dir.join(".env"),
        "# comment\nexport NAME='foo bar'\nPORT=111\n",
    )
    .unwrap();
    let mut service = Service::new("spring", "demo", dir, "demo.Main");
    service.mode = "plugin".into();
    service.env_file = ".env".into();
    service.env = "PORT=123".into();
    let plan = service.plan(true).unwrap();
    assert_eq!(plan.argv[1], "./mvnw");
    assert_eq!(plan.vars["NAME"], "foo bar");
    assert_eq!(plan.vars["PORT"], "123");
    service.kind = "npm".into();
    service.tool = "npm".into();
    service.target = "dev".into();
    service.args = r#"--name "two words" '$(echo oops)'"#.into();
    assert_eq!(
        service.plan(false).unwrap().argv,
        [
            "npm",
            "run",
            "dev",
            "--",
            "--name",
            "two words",
            "$(echo oops)"
        ]
    );
    service.env = "missing-equals".into();
    assert!(service.plan(true).is_err());
}

#[test]
fn persist_and_capture_exit() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("services.json");
    let run = Runner::load(file.clone()).unwrap();
    let s = Service::new(
        "shell",
        "demo",
        temp.path(),
        "printf '中文'; printf 'failed' >&2; exit 7",
    );
    run.save(vec![s.clone()]).unwrap();
    assert_eq!(Runner::load(file).unwrap().list()[0], s);
    run.start(&s.id).unwrap();
    run.wait_stopped(&s.id).unwrap();
    assert_eq!(run.statuses()[&s.id].phase, "failed");
    let logs = run.lines(&s.id, 0);
    assert!(logs.iter().any(|l| l.text == "中文" && l.en.is_none()));
    assert!(logs.iter().any(|l| l.text == "failed" && l.en.is_none()));
    let pid = logs[1].text.strip_prefix("demo 已启动  ·  PID ").unwrap();
    assert_eq!(
        logs[1].en.as_ref().unwrap(),
        &format!("Started demo  ·  PID {pid}")
    );
    assert!(logs.last().unwrap().text.contains('7'));
    let seq = run.clear(&s.id);
    assert!(run.lines(&s.id, 0).is_empty());
    run.start(&s.id).unwrap();
    run.wait_stopped(&s.id).unwrap();
    assert_eq!(run.lines(&s.id, seq).len(), logs.len());
}

#[test]
fn localized_previews_preserve_user_arguments_and_validation_details() {
    let mut spring = Service::new(
        "spring",
        "TeaMenuApplication",
        std::path::Path::new("/tmp"),
        "",
    );
    spring.args = "--literal=<运行时类路径>".into();
    let preview = spring.preview().unwrap();
    assert!(preview.text.contains("<自动识别主类>"));
    assert!(preview.get(true).contains("<runtime classpath>"));
    assert!(preview.get(true).contains("<auto-detected main class>"));
    assert!(preview.get(true).contains("--literal=<运行时类路径>"));
    spring.env = "VALID=yes\ninvalid".into();
    let error = spring.preview().unwrap_err();
    assert!(error.text.contains("第 2 行"));
    assert_eq!(
        error.get(true),
        "Invalid environment variable on line 2. Use KEY=value."
    );

    let go = Service::new("go", "weather", std::path::Path::new("/tmp"), ".");
    let preview = go.preview().unwrap();
    assert_eq!(preview.text.matches("<可执行文件>").count(), 2);
    assert_eq!(preview.get(true).matches("<executable>").count(), 2);
}

#[test]
fn build_log_translates_only_launcher_messages() {
    let temp = tempdir().unwrap();
    let run = Runner::load(temp.path().join("services.json")).unwrap();
    fs::write(
        temp.path().join("mvnw"),
        "echo '正在构建 TeaMenuApplication  ·  PID 24856'; exit 1",
    )
    .unwrap();
    let service = Service::new(
        "spring",
        "TeaMenuApplication",
        temp.path(),
        "demo.TeaMenuApplication",
    );
    run.save(vec![service.clone()]).unwrap();
    run.start(&service.id).unwrap();
    run.wait_stopped(&service.id).unwrap();
    let lines = serde_json::to_value(run.lines(&service.id, 0)).unwrap();
    assert_eq!(lines[1]["stream"], "system");
    let pid = lines[1]["text"]
        .as_str()
        .unwrap()
        .strip_prefix("正在构建 TeaMenuApplication  ·  PID ")
        .unwrap();
    assert!(pid.parse::<u32>().is_ok());
    assert_eq!(
        lines[1]["en"],
        format!("Building TeaMenuApplication  ·  PID {pid}")
    );
    assert_eq!(lines[2]["stream"], "out");
    assert_eq!(
        lines[2]["text"],
        "正在构建 TeaMenuApplication  ·  PID 24856"
    );
    assert!(lines[2].get("en").is_none());
    assert_eq!(
        lines[3]["en"],
        "Build failed. Process finished with exit code 1"
    );
    assert_eq!(lines[3]["text"], "构建失败。进程已结束，退出码 1");
}

#[test]
fn group_stop_releases_child_port() {
    let temp = tempdir().unwrap();
    let run = Runner::load(temp.path().join("services.json")).unwrap();
    let s = Service::new(
        "shell",
        "child",
        temp.path(),
        "/usr/bin/python3 -u -m http.server 0 --bind 127.0.0.1 & wait",
    );
    run.save(vec![s.clone()]).unwrap();
    run.start(&s.id).unwrap();
    assert!(run.start(&s.id).is_err());
    assert!(run.save(vec![]).is_err());
    let port = wait_port(&run, &s, 8);
    run.stop(&s.id);
    run.wait_stopped(&s.id).unwrap();
    assert_eq!(run.statuses()[&s.id].phase, "stopped");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    run.save(vec![]).unwrap();
}

fn wait_port(run: &Runner, s: &Service, seconds: u64) -> u16 {
    let start = Instant::now();
    loop {
        run.refresh_ports();
        let status = &run.statuses()[&s.id];
        if let Some(port) = status.ports.first() {
            return *port;
        }
        if start.elapsed().as_secs() >= seconds || !status.active {
            run.shutdown();
            for line in run.lines(&s.id, 0).iter().rev().take(20) {
                eprintln!("{}", line.text);
            }
            panic!("no listening port for {}", s.name)
        }
        thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn bundled_samples_match_discovered_entries() {
    let temp = tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let services = install_samples(&dir).unwrap();
    let scan = discover::scan(dir.to_str().unwrap()).unwrap();
    assert_eq!(services.len(), 5);
    assert_eq!(scan.entries.len(), services.len());
    for service in services {
        assert!(
            scan.entries.iter().any(|entry| {
                entry.service.kind == service.kind
                    && entry.service.cwd == service.cwd
                    && entry.service.target == service.target
            }),
            "Missing entry for {}",
            service.name
        );
    }
}

#[test]
#[ignore = "requires the local toolchains and Maven dependencies"]
fn sample_services() {
    let temp = tempdir().unwrap();
    let run = Runner::load(temp.path().join("services.json")).unwrap();
    let scan = discover::scan(concat!(env!("CARGO_MANIFEST_DIR"), "/../samples")).unwrap();
    let mut services: Vec<_> = scan.entries.into_iter().map(|c| c.service).collect();
    let spring = services.iter_mut().find(|s| s.kind == "spring").unwrap();
    spring.profile = "dev".into();
    // This integration test needs colored application output even on NO_COLOR hosts.
    if std::env::var_os("NO_COLOR").is_some() {
        spring.options = "-Dspring.output.ansi.enabled=always".into();
    }
    spring.args = "--server.port=0".into();
    assert_eq!(services.len(), 5);
    run.save(services.clone()).unwrap();
    for s in &services {
        run.start(&s.id).unwrap();
    }
    for s in &services {
        if s.kind == "python" {
            continue;
        }
        let port = wait_port(&run, s, 90);
        eprintln!("{} listens on {port}", s.name);
        assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    }
    let java = services.iter().find(|s| s.kind == "spring").unwrap();
    let logs = run.lines(&java.id, 0);
    for prefix in [
        "Building TeaMenuApplication  ·  PID ",
        "Started TeaMenuApplication  ·  PID ",
    ] {
        assert!(logs
            .iter()
            .any(|l| l.en.as_ref().is_some_and(|s| s.starts_with(prefix))));
    }
    assert!(logs
        .iter()
        .any(|l| l.text.starts_with("java ") && l.text.contains(" -cp ")));
    assert!(logs
        .iter()
        .any(|l| l.text.contains("profile is active: \"dev\"") && l.text.contains("\x1b[")));
    let port = run.statuses()[&java.id].ports[0];
    assert!(logs
        .iter()
        .any(|l| l.text.contains(&format!("TCP 端口 {port}"))));
    let go = services.iter().find(|s| s.kind == "go").unwrap();
    assert!(run
        .lines(&go.id, 0)
        .iter()
        .any(|l| l.text.contains("go build -o ")));
    run.stop(&java.id);
    run.wait_stopped(&java.id).unwrap();
    run.start(&java.id).unwrap();
    wait_port(&run, java, 30);
    assert!(run
        .lines(&java.id, 0)
        .iter()
        .any(|l| l.text.contains("复用已编译")
            && l.en
                .as_ref()
                .is_some_and(|en| en.contains("Reusing compiled classes"))));
    let web = services.iter().find(|s| s.kind == "npm").unwrap();
    run.stop(&web.id);
    run.wait_stopped(&web.id).unwrap();
    run.start(&web.id).unwrap();
    wait_port(&run, web, 8);
    run.shutdown();
    assert!(run.running().is_empty());
}

#[test]
fn match_shared_idea_config_to_maven_module() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let module = root.join("services/portal");
    fs::create_dir_all(module.join("src/main/java/demo")).unwrap();
    fs::create_dir_all(root.join(".run")).unwrap();
    fs::write(
        root.join("pom.xml"),
        "<project><packaging>pom</packaging></project>",
    )
    .unwrap();
    fs::write(root.join(".run/portal.run.xml"),r#"<component><configuration name="Portal" type="SpringBootApplicationConfigurationType"><option name="SPRING_BOOT_MAIN_CLASS" value="demo.Portal"/></configuration></component>"#).unwrap();
    fs::write(module.join("pom.xml"), "<project/>").unwrap();
    fs::write(
        module.join("src/main/java/demo/Portal.java"),
        "package demo;\n@SpringBootApplication\nclass Portal {}",
    )
    .unwrap();
    let scan = discover::scan(root.to_str().unwrap()).unwrap();
    assert_eq!(
        scan.entries[0].service.cwd,
        module.canonicalize().unwrap().to_str().unwrap()
    );
    assert_eq!(scan.entries[0].source, "JetBrains");
}

#[test]
fn python_script_may_contain_spaces() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("hello world.py");
    fs::write(&file, "print('ok')").unwrap();
    let s = Service::new("python", "hello", temp.path(), file.to_str().unwrap());
    assert_eq!(s.plan(false).unwrap().argv[2], file.to_str().unwrap());
}

#[test]
fn custom_name_multiline_and_all_ports() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("services.json");
    let run = Runner::load(file.clone()).unwrap();
    let cmd = r#"echo "$TEST_VALUE"
/usr/bin/python3 -u -c 'import socket, time
a,b,c=socket.socket(),socket.socket(),socket.socket(type=socket.SOCK_DGRAM)
for s in [a,b,c]: s.bind(("127.0.0.1",0))
a.listen()
b.listen()
time.sleep(15)' &
wait"#;
    let mut s = Service::new("shell", "多端口", std::path::Path::new(""), cmd);
    s.env = "TEST_VALUE=custom-ok".into();
    assert_eq!(s.plan(true).unwrap().cwd, config::expand("~"));
    run.save(vec![s.clone()]).unwrap();
    assert_eq!(Runner::load(file).unwrap().list()[0].target, cmd);
    run.start(&s.id).unwrap();
    wait_port(&run, &s, 8);
    let state = run.statuses()[&s.id].clone();
    run.stop(&s.id);
    run.wait_stopped(&s.id).unwrap();
    assert!(run.lines(&s.id, 0).iter().any(|l| l.text == "custom-ok"));
    assert_eq!(state.ports.len(), 2);
    assert!(state.ports[0] < state.ports[1]);
    assert_eq!(state.udp.len(), 1);
    assert!(state.rss > 0 && state.listen_ms >= state.launch_ms);
    let off = &run.statuses()[&s.id];
    assert!(off.ports.is_empty() && off.udp.is_empty());
    for port in state.ports {
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }
}

#[test]
fn cancel_build_does_not_launch_service() {
    let temp = tempdir().unwrap();
    let run = Runner::load(temp.path().join("services.json")).unwrap();
    fs::write(temp.path().join("mvnw"), "echo compiling; sleep 12").unwrap();
    let s = Service::new("spring", "build", temp.path(), "demo.App");
    run.save(vec![s.clone()]).unwrap();
    run.start(&s.id).unwrap();
    let start = Instant::now();
    while run.statuses()[&s.id].phase != "building" {
        assert!(start.elapsed().as_secs() < 8);
        thread::sleep(Duration::from_millis(40));
    }
    run.stop(&s.id);
    run.wait_stopped(&s.id).unwrap();
    assert_eq!(run.statuses()[&s.id].phase, "stopped");
    assert!(run.statuses()[&s.id].launch_ms.is_none());
}

#[test]
fn sdk_priority_and_persistence() {
    let temp = tempdir().unwrap();
    let file = temp.path().join("services.json");
    Runner::load(file.clone())
        .unwrap()
        .set_defaults(sdk::Defaults {
            python: "/test/python".into(),
            ..Default::default()
        })
        .unwrap();
    let defaults = Runner::load(file).unwrap().defaults();
    let mut s = Service::new("python", "py", temp.path(), "main.py");
    defaults.apply(&mut s);
    assert_eq!(s.runtime, "/test/python");
    s.runtime = "/service/python".into();
    defaults.apply(&mut s);
    assert_eq!(s.runtime, "/service/python");
    fs::create_dir_all(temp.path().join(".venv/bin")).unwrap();
    fs::write(temp.path().join(".venv/bin/python"), "").unwrap();
    s.runtime.clear();
    defaults.apply(&mut s);
    assert!(s.plan(true).unwrap().argv[0].ends_with("/.venv/bin/python"));
}

#[test]
#[ignore = "requires Gradle and JDK"]
fn gradle_direct() {
    let temp = tempdir().unwrap();
    let dir = temp.path().join("gradle test");
    let src = dir.join("src/main/java/demo");
    fs::create_dir_all(&src).unwrap();
    fs::write(dir.join("settings.gradle"), "rootProject.name='demo'").unwrap();
    fs::write(dir.join("build.gradle"), "plugins { id 'java' }").unwrap();
    fs::write(src.join("Main.java"),r#"package demo;
public class Main { public static void main(String[] args) throws Exception {
java.net.ServerSocket socket = new java.net.ServerSocket(0, 1, java.net.InetAddress.getLoopbackAddress());
Thread.sleep(20000);
} }"#).unwrap();
    let run = Runner::load(temp.path().join("services.json")).unwrap();
    let mut s = Service::new("spring", "gradle demo", &dir, "demo.Main");
    s.tool = "gradle".into();
    if let Ok(home) = std::env::var("CODE_LAUNCHER_TEST_GRADLE_HOME") {
        run.set_defaults(sdk::Defaults {
            gradle: format!("{home}/bin/gradle"),
            ..Default::default()
        })
        .unwrap();
    }
    run.save(vec![s.clone()]).unwrap();
    run.start(&s.id).unwrap();
    wait_port(&run, &s, 60);
    run.shutdown();
}

#[test]
fn idea_module_macros_and_distinct_working_directory() {
    let root = tempdir().unwrap();
    let dir = root.path();
    fs::create_dir_all(dir.join(".idea/runConfigurations")).unwrap();
    fs::create_dir_all(dir.join("app/src/main/java/dev")).unwrap();
    fs::write(dir.join("app/pom.xml"), "<project/>").unwrap();
    fs::write(
        dir.join("app/src/main/java/dev/Main.java"),
        "package dev; class Main {}",
    )
    .unwrap();
    fs::write(dir.join("base.env"), "TEAM=A").unwrap();
    fs::write(dir.join("local.env"), "TEAM=B").unwrap();
    fs::write(dir.join(".idea/runConfigurations/Main.xml"),r#"<component name="ProjectRunConfigurationManager"><configuration name="入口" type="Application">
    <option name="WORKING_DIRECTORY" value="file://$PROJECT_DIR$" />
    <option name="envFilePaths"><list><option value="$PROJECT_DIR$/base.env"/><option value="$PROJECT_DIR$/local.env"/></list></option>
    <module name="app.main"/><option name="MAIN_CLASS_NAME" value="dev.Main"/>
    <option name="VM_PARAMETERS" value="-Ddir=$MODULE_DIR$"/><option name="PROGRAM_PARAMETERS" value="--flag blue"/>
    <envs><env name="HOME_PATH" value="$USER_HOME$"/></envs></configuration></component>"#).unwrap();
    let scan = discover::scan(dir.join(".idea").to_str().unwrap()).unwrap();
    let c = &scan.entries[0];
    let s = &c.service;
    assert_eq!(s.kind, "java");
    assert_eq!(s.mode, "direct");
    assert_eq!(
        config::expand(&s.module_dir),
        dir.canonicalize().unwrap().join("app")
    );
    let p = s.plan(true).unwrap();
    assert_eq!(p.vars["TEAM"], "B");
    assert_eq!(p.vars["HOME_PATH"], config::expand("~").to_str().unwrap());
    assert!(p.argv[1].ends_with("/app"));
    assert_eq!(p.argv.last().unwrap(), "blue");
    assert!(!c.hint.text.contains("--flag"));
}

#[test]
fn import_shared_configs_respects_scripts_tasks_and_go_kind() {
    let root = tempdir().unwrap();
    let dir = root.path();
    fs::create_dir_all(dir.join(".run")).unwrap();
    fs::write(dir.join(".run/services.run.xml"),r#"<component name="ProjectRunConfigurationManager">
    <configuration name="api" type="GoApplicationRunConfiguration"><kind value="PACKAGE"/><package value="acme/cmd/api"/><directory value="$PROJECT_DIR$"/><filePath value="main.go"/></configuration>
    <configuration name="web" type="js.build_tools.npm"><node-interpreter value="$USER_HOME$/node/bin/node"/><package-manager value="pnpm"/><package-json value="$PROJECT_DIR$/package.json"/><scripts><script value="dev"/></scripts><arguments value="--port 3010"/></configuration>
    <configuration name="worker" type="PythonConfigurationType"><option name="MODULE_MODE" value="true"/><option name="SCRIPT_NAME" value="uvicorn"/><option name="PARAMETERS" value="demo:app"/></configuration>
    <configuration name="run" type="GradleRunConfiguration"><ExternalSystemSettings><option name="externalProjectPath" value="$PROJECT_DIR$"/><option name="taskNames"><list><option value=":api:bootRun"/></list></option><option name="scriptParameters" value="--info"/></ExternalSystemSettings></configuration>
    <configuration name="unused" type="JUnit"/>
    <configuration name="multi" type="js.build_tools.npm"><scripts><script value="dev"/><script value="test"/></scripts></configuration>
    <configuration name="unused" type="Application" default="true"/>
    </component>"#).unwrap();
    let scan = discover::scan(dir.to_str().unwrap()).unwrap();
    assert_eq!(scan.entries.len(), 4);
    assert_eq!(scan.skipped.len(), 2);
    assert_eq!(scan.skipped[0].get(true), "JUnit");
    assert_eq!(scan.skipped[1].text, "js.build_tools.npm（多个脚本）");
    assert_eq!(
        scan.skipped[1].get(true),
        "js.build_tools.npm (multiple scripts)"
    );
    assert_eq!(scan.entries[0].service.target, "acme/cmd/api");
    let web = &scan.entries[1].service;
    assert!(web.runtime.ends_with("/node/bin/node"));
    assert_eq!(
        web.plan(false).unwrap().argv,
        ["pnpm", "run", "dev", "--port", "3010"]
    );
    assert_eq!(scan.entries[2].service.target, "-m uvicorn");
    assert_eq!(
        scan.entries[3].service.plan(false).unwrap().argv,
        ["gradle", ":api:bootRun", "--info"]
    );
}

#[test]
#[ignore = "read-only verification against explicitly supplied project paths"]
fn verify_project_layouts() {
    let Ok(paths) = std::env::var("CODE_LAUNCHER_VERIFY_PROJECTS") else {
        return;
    };
    let mut counts = std::collections::BTreeMap::new();
    let mut skipped = std::collections::BTreeMap::new();
    for path in std::env::split_paths(&paths) {
        let scan = discover::scan(path.to_str().unwrap()).unwrap();
        for row in scan.entries.iter().filter(|r| r.source == "JetBrains") {
            assert!(row.service.plan(false).is_ok());
            *counts.entry(row.service.kind.clone()).or_insert(0) += 1;
        }
        for t in scan.skipped {
            *skipped.entry(t.text).or_insert(0) += 1;
        }
    }
    eprintln!("IDEA run configurations {counts:?}, skipped {skipped:?}");
    assert!(!counts.is_empty());
}

#[test]
fn stop_signal_exit_code_and_force() {
    let temp = tempdir().unwrap();
    let run = Runner::load(temp.path().join("services.json")).unwrap();
    for (cmd, code, signal) in [
        ("exec /bin/sleep 60", 130, Some(2)),
        (
            "trap 'echo shutdown; exit 0' INT; while true; do sleep 1; done",
            0,
            None,
        ),
        ("trap '' INT; exec /bin/sleep 60", 137, Some(9)),
        ("exit 130", 130, None),
    ] {
        let s = Service::new("shell", "test", temp.path(), cmd);
        run.save(vec![s.clone()]).unwrap();
        run.start(&s.id).unwrap();
        if cmd != "exit 130" {
            let begin = Instant::now();
            while run.statuses()[&s.id].pid.is_none() {
                assert!(begin.elapsed().as_secs() < 8);
                thread::sleep(Duration::from_millis(30));
            }
            thread::sleep(Duration::from_millis(120));
            run.stop(&s.id);
            if code == 137 {
                thread::sleep(Duration::from_millis(80));
                run.stop(&s.id);
            }
        }
        run.wait_stopped(&s.id).unwrap();
        let status = &run.statuses()[&s.id];
        let lines = run.lines(&s.id, 0);
        assert_eq!(
            (status.exit_code, status.signal),
            (Some(code), signal),
            "{}",
            lines.last().unwrap().text
        );
        if signal == Some(2) {
            assert_eq!(
                lines.last().unwrap().en.as_deref(),
                Some("Process finished with exit code 130 (interrupted by signal 2:SIGINT)")
            );
        }
    }
}

#[test]
fn npm_script_argument_separator() {
    let mut s = Service::new("npm", "frontend", std::path::Path::new("/tmp"), "dev");
    s.tool = "npm".into();
    for args in ["-- --port 3000", "--port 3000"] {
        s.args = args.into();
        assert_eq!(
            s.plan(false).unwrap().argv,
            ["npm", "run", "dev", "--", "--port", "3000"]
        );
    }
}

#[test]
fn nested_idea_workspaces_prefer_parent_and_preserve_variants() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let server = root.join("backend");
    let module = server.join("api");
    for dir in [&root, &server] {
        fs::create_dir_all(dir.join(".idea")).unwrap();
    }
    fs::create_dir_all(module.join("src/main/java/demo")).unwrap();
    fs::create_dir_all(server.join("library")).unwrap();
    fs::write(
        server.join("pom.xml"),
        r#"<project xmlns="http://maven.apache.org/POM/4.0.0"><packaging>pom</packaging><modules>
    <module>api</module><module>library</module></modules></project>"#,
    )
    .unwrap();
    fs::write(server.join("library/pom.xml"), "<project><dependencies><dependency><artifactId>spring-boot-starter-web</artifactId></dependency></dependencies></project>").unwrap();
    fs::write(module.join("pom.xml"), "<project/>").unwrap();
    fs::write(
        module.join("src/main/java/demo/App.java"),
        "package demo; @SpringBootApplication class App {}",
    )
    .unwrap();
    fs::write(server.join("local.env"), "CHECK=ok").unwrap();
    let app = |fields: &str| {
        format!(
            r#"<configuration name="App" type="SpringBootApplicationConfigurationType"><module name="api"/><option name="SPRING_BOOT_MAIN_CLASS" value="demo.App"/>{fields}</configuration>"#
        )
    };
    let dev = app(
        r#"<option name="ACTIVE_PROFILES" value="dev"/><option name="envFilePaths"><list><option value="$PROJECT_DIR$/backend/local.env"/></list></option>"#,
    );
    let workspace = |configs: String| {
        format!(r#"<project><component name="RunManager">{configs}</component></project>"#)
    };
    fs::write(root.join(".idea/workspace.xml"), workspace(dev.repeat(2))).unwrap();
    let path = server.join(".idea/workspace.xml");
    fs::write(&path, workspace(app(""))).unwrap();
    let scan = discover::scan(root.to_str().unwrap()).unwrap();
    assert_eq!(scan.entries.len(), 1);
    assert_eq!(scan.merged, 2);
    let entry = &scan.entries[0];
    assert_eq!(entry.origin, ".idea/workspace.xml");
    let s = &entry.service;
    assert_eq!(s.profile, "dev");
    assert_eq!(config::expand(&s.cwd), server);
    assert_eq!(config::expand(&s.module_dir), module);
    let mut plan = s.plan(true).unwrap();
    assert_eq!(plan.vars["CHECK"], "ok");
    // Check the actual compilation and execution directories without starting Maven.
    launch::prepare(
        s,
        &mut plan,
        &root.join("cache"),
        false,
        |build| {
            assert_eq!(build.cwd, module);
            let output = build
                .argv
                .iter()
                .find_map(|a| a.strip_prefix("-Dmdep.outputFile="))
                .unwrap();
            fs::write(output, "").unwrap();
            Ok(())
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(plan.cwd, server);
    assert!(plan.argv.iter().any(|a| a.ends_with("api/target/classes")));
    let mut plugin = s.clone();
    plugin.mode = "plugin".into();
    let argv = plugin.plan(false).unwrap().argv;
    assert!(argv
        .windows(2)
        .any(|v| v[0] == "-f" && v[1].ends_with("/api/pom.xml")));
    assert!(argv.contains(&format!(
        "-Dspring-boot.run.workingDirectory={}",
        server.display()
    )));
    let variants = [
        r#"<option name="ACTIVE_PROFILES" value="test"/>"#,
        r#"<option name="PROGRAM_PARAMETERS" value="--server.port=9080"/>"#,
        r#"<option name="VM_PARAMETERS" value="-Xmx128m"/>"#,
        r#"<option name="WORKING_DIRECTORY" value="$MODULE_DIR$"/>"#,
        r#"<envs><env name="ZONE" value="local"/></envs>"#,
        r#"<option name="ENV_FILE" value="$PROJECT_DIR$/other.env"/>"#,
    ];
    fs::write(&path, workspace(variants.into_iter().map(app).collect())).unwrap();
    let scan = discover::scan(root.to_str().unwrap()).unwrap();
    assert_eq!(scan.entries.len(), 1 + variants.len());
    assert_eq!(scan.entries[1].origin, "backend/.idea/workspace.xml");
    assert_eq!(scan.entries[1].service.profile, "test");
    assert_eq!(config::expand(&scan.entries[4].service.cwd), module);
}

#[test]
fn npm_package_metadata_precedes_workspace_defaults() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join(".idea")).unwrap();
    fs::write(
        dir.path().join("package.json"),
        r#"{"packageManager":"pnpm@9.15.9","scripts":{"dev":"vite"}}"#,
    )
    .unwrap();
    fs::write(dir.path().join("yarn.lock"), "").unwrap();
    fs::write(dir.path().join(".idea/workspace.xml"),r#"<project>
    <component name="PropertiesComponent">{"keyToString":{"nodejs_package_manager_path":"npm"}}</component>
    <component name="RunManager">
    <configuration name="dev" type="js.build_tools.npm"><scripts><script value="dev"/></scripts></configuration>
    <configuration name="explicit" type="js.build_tools.npm"><package-manager value="yarn"/><scripts><script value="dev"/></scripts></configuration>
    </component></project>"#).unwrap();
    let scan = discover::scan(dir.path().to_str().unwrap()).unwrap();
    assert_eq!(scan.entries.len(), 2);
    assert_eq!(
        scan.entries[0].service.plan(false).unwrap().argv,
        ["pnpm", "run", "dev"]
    );
    assert_eq!(scan.entries[1].service.tool, "yarn");
}
