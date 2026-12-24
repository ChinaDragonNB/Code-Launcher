// macOS integration stays here: Finder environment, process groups and listening sockets.
use crate::config::{Env, Result};
use std::{
    collections::HashMap,
    env,
    io::Read,
    os::unix::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

static LOGIN: OnceLock<Env> = OnceLock::new();

pub fn login_env() -> &'static Env {
    LOGIN.get_or_init(|| {
        let shell = env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let Ok(mut child) = Command::new(shell)
            .args(["-ilc", "/usr/bin/env -0"])
            .current_dir(env::var("HOME").unwrap_or("/".into()))
            .process_group(0)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
        else {
            return Env::new();
        };
        let mut output = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = output.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
        let Ok(buf) = rx.recv_timeout(Duration::from_secs(5)) else {
            signal(child.id(), true);
            let _ = child.wait();
            return Env::new();
        };
        let _ = child.wait();
        let mut vars = Env::new();
        for item in String::from_utf8_lossy(&buf).split('\0') {
            if let Some((key, value)) = item.split_once('=') {
                if matches!(
                    key,
                    "PATH"
                        | "JAVA_HOME"
                        | "GRADLE_HOME"
                        | "GRADLE_USER_HOME"
                        | "MAVEN_HOME"
                        | "M2_HOME"
                        | "GOPATH"
                        | "GOROOT"
                        | "NVM_DIR"
                        | "LANG"
                        | "LC_ALL"
                        | "PYENV_ROOT"
                        | "PNPM_HOME"
                        | "CARGO_HOME"
                        | "RUSTUP_HOME"
                ) {
                    vars.insert(key.into(), value.into());
                }
            }
        }
        vars
    })
}

pub fn spawn(cmd: &mut Command) -> std::io::Result<Child> {
    cmd.process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

// Only group leaders returned by spawn() are used, never a PID supplied by the webview.
pub fn signal(pid: u32, force: bool) {
    if pid > 1 {
        unsafe {
            libc::killpg(pid as i32, if force { libc::SIGKILL } else { libc::SIGINT });
        }
    }
}

pub fn cleanup(pid: u32, deadline: Instant, interrupted: bool) {
    if !interrupted {
        signal(pid, false);
    }
    while unsafe { libc::killpg(pid as i32, 0) } == 0 {
        if Instant::now() >= deadline {
            signal(pid, true);
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Default)]
pub struct Usage {
    pub tcp: Vec<u16>,
    pub udp: Vec<u16>,
    pub cpu: f32,
    pub rss: u64,
}

pub fn usage(pids: &[u32]) -> HashMap<u32, Usage> {
    let mut stats: HashMap<_, _> = pids.iter().map(|&pid| (pid, Usage::default())).collect();
    if pids.is_empty() {
        return stats;
    }
    let ids = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    if let Ok(output) = Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-a",
            "-g",
            &ids,
            "-iTCP",
            "-iUDP",
            "-sTCP:LISTEN",
            "-FgPn",
        ])
        .output()
    {
        let mut group = 0;
        let mut udp = false;
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            if let Some(g) = line.strip_prefix('g') {
                group = g.parse().unwrap_or(0);
            } else if let Some(proto) = line.strip_prefix('P') {
                udp = proto == "UDP";
            } else if let Some(addr) = line.strip_prefix('n') {
                if addr.contains("->") {
                    continue;
                }
                let Some(u) = stats.get_mut(&group) else {
                    continue;
                };
                if let Some(port) = addr
                    .rsplit_once(':')
                    .and_then(|(_, p)| p.parse::<u16>().ok())
                    .filter(|p| *p != 0)
                {
                    let ports = if udp { &mut u.udp } else { &mut u.tcp };
                    if let Err(i) = ports.binary_search(&port) {
                        ports.insert(i, port);
                    }
                }
            }
        }
    }
    if let Ok(output) = Command::new("/bin/ps")
        .env("LC_ALL", "C")
        .args(["-axo", "pgid=,%cpu=,rss="])
        .output()
    {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let mut parts = line.split_whitespace();
            let Some(group) = parts.next().and_then(|v| v.parse::<u32>().ok()) else {
                continue;
            };
            if let Some(u) = stats.get_mut(&group) {
                u.cpu += parts
                    .next()
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or_default();
                u.rss += parts
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or_default();
            }
        }
    }
    stats
}

pub fn open(path: &str) -> Result<()> {
    Command::new("/usr/bin/open")
        .arg(path)
        .status()
        .map_err(|e| e.to_string())?
        .success()
        .then_some(())
        .ok_or_else(|| tr!("无法打开", "Unable to open the requested file or URL."))
}

pub fn java_homes() -> Vec<String> {
    let Ok(output) = Command::new("/usr/libexec/java_home").arg("-V").output() else {
        return vec![];
    };
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|line| line.split_once(" /").map(|(_, path)| format!("/{path}")))
        .filter(|path| path.ends_with("/Contents/Home"))
        .collect()
}

pub fn font_families() -> Vec<String> {
    use core_foundation::{
        array::{CFArray, CFArrayRef},
        base::TCFType,
        string::CFString,
    };
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        fn CTFontManagerCopyAvailableFontFamilyNames() -> CFArrayRef;
    }
    // CoreText returns an owned array of CFString family names.
    let raw = unsafe { CTFontManagerCopyAvailableFontFamilyNames() };
    if raw.is_null() {
        return vec![];
    }
    let names = unsafe { CFArray::<CFString>::wrap_under_create_rule(raw) };
    let mut fonts: Vec<_> = names
        .iter()
        .map(|name| name.to_string())
        .filter(|n| !n.starts_with('.'))
        .collect();
    fonts.sort();
    fonts.dedup();
    fonts
}

// JVM shutdown hooks may translate the signal to an ordinary exit(128 + signal).
// A self-issued exit(130) alone does not prove the process was interrupted.
pub fn exit_info(
    status: std::process::ExitStatus,
    requested: Option<i32>,
) -> (i32, Option<i32>, crate::locale::Message) {
    use std::os::unix::process::ExitStatusExt;
    let signal = status
        .signal()
        .or_else(|| requested.filter(|v| status.code() == Some(128 + v)));
    let code = status
        .code()
        .unwrap_or_else(|| 128 + signal.unwrap_or_default());
    let message = if let Some(sig) = signal {
        let name = match sig {
            libc::SIGINT => "SIGINT",
            libc::SIGTERM => "SIGTERM",
            libc::SIGKILL => "SIGKILL",
            libc::SIGABRT => "SIGABRT",
            libc::SIGSEGV => "SIGSEGV",
            libc::SIGHUP => "SIGHUP",
            libc::SIGPIPE => "SIGPIPE",
            libc::SIGQUIT => "SIGQUIT",
            libc::SIGBUS => "SIGBUS",
            libc::SIGILL => "SIGILL",
            libc::SIGTRAP => "SIGTRAP",
            _ => "unknown",
        };
        tr!(
            "进程已结束，退出码 {code}（被信号 {sig}:{name} 中断）",
            "Process finished with exit code {code} (interrupted by signal {sig}:{name})"
        )
    } else {
        tr!(
            "进程已结束，退出码 {code}",
            "Process finished with exit code {code}"
        )
    };
    (code, signal, message)
}
