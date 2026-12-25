use crate::config::{self, Result, Service, Worktree};
use crate::locale::Message;
use crate::{config::Plan, platform, sdk::Defaults};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const GRACE: Duration = Duration::from_secs(3);
const MAX_LINES: usize = 3000;

fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub active: bool,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub udp: Vec<u16>,
    pub cpu: f32,
    pub rss: u64,
    pub launch_ms: Option<u64>,
    pub listen_ms: Option<u64>,
    pub phase: &'static str,
    pub pid: Option<u32>,
    started: u64,
    ended: u64,
    pub ports: Vec<u16>,
    pub seq: u64,
}

#[derive(Clone, Serialize)]
pub struct Line {
    seq: u64,
    time: u64,
    stream: &'static str,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub en: Option<String>,
}

impl Line {
    fn bytes(&self) -> usize {
        self.text.len() + self.en.as_ref().map_or(0, String::len)
    }
}

#[derive(Default)]
struct Session {
    status: Status,
    stop_at: Option<Instant>,
    requested: Option<i32>,
    exit_message: Option<Message>,
    bytes: usize,
    lines: VecDeque<Line>,
}

impl Session {
    fn log(&mut self, stream: &'static str, message: Message) {
        self.status.seq += 1;
        let line = Line {
            seq: self.status.seq,
            time: millis(),
            stream,
            text: message.text,
            en: message.en,
        };
        self.bytes += line.bytes();
        self.lines.push_back(line);
        while self.lines.len() > MAX_LINES || self.bytes > 2 * 1024 * 1024 {
            self.bytes -= self.lines.pop_front().unwrap().bytes();
        }
    }
}

#[derive(Default)]
struct Inner {
    configs: Vec<Service>,
    // Bind pre-integration imports on first sight, without writing the
    // configuration file in the background. Persist on the next user save.
    observed: HashMap<String, Worktree>,
    sessions: HashMap<String, Session>,
    quitting: bool,
}

impl Inner {
    fn bound(&self, service: &Service) -> Service {
        let mut service = service.clone();
        if service.worktree.is_none() {
            service.worktree = self.observed.get(&service.id).cloned();
        }
        service
    }

    fn service(&self, id: &str) -> Result<Service> {
        self.configs
            .iter()
            .find(|s| s.id == id)
            .map(|s| self.bound(s))
            .ok_or_else(|| tr!("找不到服务", "Service not found."))
    }
}

#[derive(Clone)]
pub struct GlobalSdk {
    file: PathBuf,
    values: Arc<Mutex<Defaults>>,
}

impl GlobalSdk {
    pub fn load(file: PathBuf) -> Result<Self> {
        Ok(Self {
            values: Arc::new(Mutex::new(config::load(&file)?)),
            file,
        })
    }
}

#[derive(Clone)]
pub struct Runner {
    inner: Arc<Mutex<Inner>>,
    file: PathBuf,
    sdk: GlobalSdk,
}

impl Runner {
    #[cfg(test)]
    pub fn load(file: PathBuf) -> Result<Self> {
        let sdk = GlobalSdk::load(file.with_file_name("sdk.json"))?;
        Self::with_sdk(file, sdk)
    }

    pub fn with_sdk(file: PathBuf, sdk: GlobalSdk) -> Result<Self> {
        let inner = Inner {
            configs: config::load(&file)?,
            ..Inner::default()
        };
        Ok(Self {
            inner: Arc::new(Mutex::new(inner)),
            file,
            sdk,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    pub fn list(&self) -> Vec<Service> {
        let db = self.lock();
        db.configs.iter().map(|c| db.bound(c)).collect()
    }

    pub fn observe_worktrees(
        &self,
        projects: &[crate::orca::Project],
    ) -> HashMap<String, Worktree> {
        let mut db = self.lock();
        let Inner {
            configs, observed, ..
        } = &mut *db;
        for service in configs {
            if service.worktree.is_some() || observed.contains_key(&service.id) {
                continue;
            }
            let cwd = crate::orca::working_directory(&service.cwd);
            if let Some(tree) = projects.iter().find(|p| cwd.starts_with(&p.path)) {
                observed.insert(service.id.clone(), tree.binding());
            }
        }
        observed.clone()
    }

    pub fn service_counts(&self, orca_root: Option<&std::path::Path>) -> (usize, usize, bool) {
        let db = self.lock();
        let mut total = 0;
        let mut running = 0;
        for service in &db.configs {
            if crate::orca::is_service(&service.id, &service.cwd, orca_root) {
                continue;
            }
            total += 1;
            if db
                .sessions
                .get(&service.id)
                .is_some_and(|s| s.status.active)
            {
                running += 1;
            }
        }
        // Workspace deletion must still be blocked by active Orca processes.
        (
            total,
            running,
            db.sessions.values().any(|s| s.status.active),
        )
    }

    pub fn retire_if_idle(&self, commit: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut db = self.lock();
        if db.sessions.values().any(|s| s.status.active) {
            return Err(tr!(
                "请先停止该工作空间的所有服务",
                "Stop all services in this workspace first."
            ));
        }
        if config::load::<Vec<Service>>(&self.file)? != db.configs {
            return Err(tr!(
                "其他窗口已修改服务配置，请重新打开启动器后再删除",
                "Another window changed the service settings. Reopen Code Launcher before deleting."
            ));
        }
        commit()?;
        db.quitting = true;
        Ok(())
    }

    pub fn save(&self, mut configs: Vec<Service>) -> Result<()> {
        let mut state = self.lock();
        if state.quitting {
            return Err(tr!("工作空间已关闭", "This workspace is closed."));
        }
        let mut ids = HashSet::new();
        for c in &mut configs {
            if c.id.is_empty() || !ids.insert(c.id.clone()) {
                return Err(tr!(
                    "配置 ID 重复或为空",
                    "Configuration IDs must be unique and nonempty."
                ));
            }
            if let Some(previous) = state
                .configs
                .iter()
                .find(|old| old.id == c.id && old.cwd == c.cwd)
            {
                // A pending edit can predate the first project poll.
                let previous = state.bound(previous);
                if previous.worktree.is_some() {
                    c.worktree.clone_from(&previous.worktree);
                }
                if previous == *c {
                    continue;
                }
            }
            c.plan(false)?;
        }
        for current in &state.configs {
            if state
                .sessions
                .get(&current.id)
                .is_some_and(|s| s.status.active)
                && !configs.contains(&state.bound(current))
            {
                return Err(tr!("请先停止 {}", "Stop {} first.", current.name));
            }
        }
        if config::load::<Vec<Service>>(&self.file)? != state.configs {
            return Err(tr!(
                "其他窗口已修改服务配置，请重新打开启动器后再保存",
                "Another window changed the service settings. Reopen Code Launcher before saving."
            ));
        }
        config::store(&self.file, &configs)?;
        state.sessions.retain(|id, _| ids.contains(id.as_str()));
        state.observed.clear();
        state.configs = configs;
        Ok(())
    }

    pub fn statuses(&self) -> HashMap<String, Status> {
        self.lock()
            .sessions
            .iter()
            .map(|(id, s)| (id.clone(), s.status.clone()))
            .collect()
    }

    pub fn lines(&self, id: &str, after: u64) -> Vec<Line> {
        let db = self.lock();
        let Some(session) = db.sessions.get(id) else {
            return vec![];
        };
        let skip = after.saturating_sub(session.status.seq - session.lines.len() as u64) as usize;
        session.lines.iter().skip(skip).cloned().collect()
    }

    pub fn clear(&self, id: &str) -> u64 {
        if let Some(s) = self.lock().sessions.get_mut(id) {
            s.lines.clear();
            s.bytes = 0;
            return s.status.seq;
        }
        0
    }

    pub fn defaults(&self) -> Defaults {
        self.sdk.values.lock().unwrap().clone()
    }

    pub fn set_defaults(&self, defaults: Defaults) -> Result<()> {
        let mut values = self.sdk.values.lock().unwrap();
        config::store(&self.sdk.file, &defaults)?;
        *values = defaults;
        Ok(())
    }

    pub fn start(&self, id: &str) -> Result<()> {
        self.launch(id, false)
    }

    pub fn check_control(&self, id: &str, scope: Option<&Worktree>) -> Result<()> {
        let service = self.lock().service(id)?;
        if scope.is_some() && scope != service.worktree.as_ref() {
            return Err(tr!(
                "服务不属于当前工作树",
                "The service belongs to another worktree."
            ));
        }
        if let Some(tree) = service.worktree {
            tree.check()?;
        }
        Ok(())
    }

    pub fn launch(&self, id: &str, rebuild: bool) -> Result<()> {
        let mut db = self.lock();
        if db.quitting {
            return Err(tr!("正在退出", "Code Launcher is quitting."));
        }
        let mut service = db.service(id)?;
        if let Some(tree) = &service.worktree {
            tree.check()?;
        }
        let defaults = self.defaults();
        let session = db.sessions.entry(id.into()).or_default();
        if session.status.active {
            return Err(tr!("{} 已经在运行", "{} is already running.", service.name));
        }
        session.status = Status {
            active: true,
            phase: "starting",
            started: millis(),
            seq: session.status.seq,
            ..Default::default()
        };
        session.stop_at = None;
        session.requested = None;
        session.exit_message = None;
        drop(db);
        let runner = self.clone();
        thread::spawn(move || {
            let mut run = || -> Result<()> {
                defaults.apply(&mut service);
                let id = &service.id;
                let mut plan = service.plan(true)?;
                crate::launch::prepare(
                    &service,
                    &mut plan,
                    &runner.file.with_file_name("cache"),
                    rebuild,
                    |step| runner.stage(&service, step, true),
                    |msg| {
                        runner
                            .lock()
                            .sessions
                            .get_mut(id)
                            .unwrap()
                            .log("system", msg)
                    },
                )?;
                runner.stage(&service, &plan, false)
            };
            let result = run();
            let mut db = runner.lock();
            let s = db.sessions.get_mut(&service.id).unwrap();
            let stopped = s.stop_at.is_some();
            let (phase, stream, msg) = if stopped {
                (
                    "stopped",
                    "system",
                    s.exit_message
                        .take()
                        .unwrap_or_else(|| tr!("已取消启动", "Launch cancelled")),
                )
            } else if let Err(e) = result {
                ("failed", "error", e)
            } else {
                (
                    "finished",
                    "system",
                    s.exit_message.take().unwrap_or_else(|| {
                        tr!("进程已结束，退出码 0", "Process finished with exit code 0")
                    }),
                )
            };
            s.status.phase = phase;
            s.status.active = false;
            s.status.ended = millis();
            s.status.pid = None;
            s.status.ports.clear();
            s.status.udp.clear();
            s.status.cpu = 0.;
            s.status.rss = 0;
            s.log(stream, msg);
        });
        Ok(())
    }

    fn stage(&self, service: &Service, plan: &Plan, building: bool) -> Result<()> {
        let id = &service.id;
        let mut command = plan.command(platform::login_env())?;
        if let Some(tree) = &service.worktree {
            tree.check()?;
        }
        let mut db = self.lock();
        let session = db.sessions.get_mut(id).unwrap();
        if session.stop_at.is_some() {
            return Err(tr!("已取消", "Cancelled"));
        }
        session.log("command", plan.display().into());
        let mut child = platform::spawn(&mut command).map_err(|e| {
            tr!(
                "无法启动 {}，请检查安装位置和 PATH ({e})",
                "Could not start {}. Check the installation path and PATH ({e})",
                plan.argv[0]
            )
        })?;
        let pid = child.id();
        session.status.pid = Some(pid);
        if building {
            session.status.phase = "building";
            session.log(
                "system",
                tr!(
                    "正在构建 {}  ·  PID {pid}",
                    "Building {}  ·  PID {pid}",
                    service.name
                ),
            );
        } else {
            session.status.phase = "running";
            session.status.launch_ms = Some(millis().saturating_sub(session.status.started));
            session.log(
                "system",
                tr!(
                    "{} 已启动  ·  PID {pid}",
                    "Started {}  ·  PID {pid}",
                    service.name
                ),
            );
        }
        drop(db);
        let out = self.reader(id, pid, child.stdout.take().unwrap(), "out");
        let err = self.reader(id, pid, child.stderr.take().unwrap(), "err");
        let result = child.wait();
        let stop_at = self.lock().sessions[id].stop_at;
        platform::cleanup(
            pid,
            stop_at.unwrap_or_else(Instant::now) + GRACE,
            stop_at.is_some(),
        );
        for handle in [out, err] {
            for _ in 0..20 {
                if handle.is_finished() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
        let mut db = self.lock();
        let session = db.sessions.get_mut(id).unwrap();
        session.status.pid = None;
        let exit = result.map_err(|e| e.to_string())?;
        if !building || !exit.success() || session.stop_at.is_some() {
            let (code, signal, message) = platform::exit_info(exit, session.requested);
            session.status.exit_code = Some(code);
            session.status.signal = signal;
            session.exit_message = Some(message.clone());
            if !exit.success() || session.stop_at.is_some() {
                return Err(if building {
                    Message::translated(
                        format!("构建失败。{}", message.get(false)),
                        format!("Build failed. {}", message.get(true)),
                    )
                } else {
                    message
                });
            }
        }
        Ok(())
    }

    fn reader(
        &self,
        id: &str,
        pid: u32,
        mut source: impl Read + Send + 'static,
        stream: &'static str,
    ) -> thread::JoinHandle<()> {
        let (runner, id) = (self.clone(), id.to_owned());
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let mut line = Vec::new();
            let mut cr = false;
            loop {
                let n = match source.read(&mut buf) {
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => 0,
                };
                let mut lines = vec![];
                for b in &buf[..n] {
                    if *b == b'\n' && cr {
                        cr = false;
                        continue;
                    }
                    cr = *b == b'\r';
                    if cr || *b == b'\n' || line.len() >= 16384 {
                        lines.push(String::from_utf8_lossy(&line).into_owned());
                        line.clear();
                    }
                    if !cr && *b != b'\n' {
                        line.push(*b);
                    }
                }
                if n == 0 && !line.is_empty() {
                    lines.push(String::from_utf8_lossy(&line).into_owned());
                }
                if !lines.is_empty() {
                    let mut db = runner.lock();
                    let Some(s) = db.sessions.get_mut(&id) else {
                        break;
                    };
                    if s.status.pid != Some(pid) {
                        break;
                    }
                    for text in lines {
                        s.log(stream, text.into());
                    }
                }
                if n == 0 {
                    break;
                }
            }
        })
    }

    pub fn stop(&self, id: &str) {
        let mut db = self.lock();
        let Some(s) = db.sessions.get_mut(id) else {
            return;
        };
        if !s.status.active {
            return;
        }
        let force = s.stop_at.is_some();
        s.status.phase = "stopping";
        s.stop_at.get_or_insert_with(Instant::now);
        s.log(
            "system",
            if force {
                tr!("强制终止进程 (SIGKILL)", "Kill process (SIGKILL)")
            } else {
                tr!("中断进程 (SIGINT)", "Interrupt process (SIGINT)")
            },
        );
        let Some(pid) = s.status.pid else { return };
        s.requested = Some(if force { libc::SIGKILL } else { libc::SIGINT });
        platform::signal(pid, force);
    }

    pub fn wait_stopped(&self, id: &str) -> Result<()> {
        let start = Instant::now();
        let mut escalated = false;
        while self
            .lock()
            .sessions
            .get(id)
            .is_some_and(|s| s.status.active)
        {
            // Only restart and application shutdown wait synchronously. Normal Stop
            // allows the user to wait as long as needed or click again to force quit.
            if !escalated
                && start.elapsed() > GRACE
                && self
                    .lock()
                    .sessions
                    .get(id)
                    .is_some_and(|s| s.stop_at.is_some())
            {
                self.stop(id);
                escalated = true;
            }
            if start.elapsed() > GRACE + Duration::from_secs(2) {
                return Err(tr!(
                    "进程未退出，请稍后重试",
                    "The process is still running. Try again later."
                ));
            }
            thread::sleep(Duration::from_millis(40));
        }
        Ok(())
    }

    pub fn running(&self) -> Vec<String> {
        self.lock()
            .sessions
            .iter()
            .filter(|(_, s)| s.status.active)
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub fn shutdown(&self) {
        self.lock().quitting = true;
        let ids = self.running();
        for id in &ids {
            self.stop(id);
        }
        for id in ids {
            let _ = self.wait_stopped(&id);
        }
    }

    pub fn refresh_ports(&self) {
        let pids: Vec<_> = self
            .lock()
            .sessions
            .values()
            .filter_map(|s| s.status.pid)
            .collect();
        if pids.is_empty() {
            return;
        }
        let mut usage = platform::usage(&pids);
        for s in self.lock().sessions.values_mut() {
            let Some(u) = s.status.pid.and_then(|p| usage.remove(&p)) else {
                continue;
            };
            s.status.cpu = u.cpu;
            s.status.rss = u.rss;
            if s.status.phase == "running" {
                s.status.ports = u.tcp;
                s.status.udp = u.udp;
                if !s.status.ports.is_empty() || !s.status.udp.is_empty() {
                    s.status
                        .listen_ms
                        .get_or_insert_with(|| millis().saturating_sub(s.status.started));
                }
            }
        }
    }
}
