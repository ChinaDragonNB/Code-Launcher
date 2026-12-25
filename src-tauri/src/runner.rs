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
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_PENDING: usize = 512 * 1024;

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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    partial: bool,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub en: Option<String>,
}

#[derive(Default, Serialize)]
pub struct LogBatch {
    lines: Vec<Line>,
    first: u64,
    seq: u64,
    reset: bool,
}

impl Line {
    fn bytes(&self) -> usize {
        self.text.len() + self.en.as_ref().map_or(0, String::len)
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Escape {
    #[default]
    Text,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

impl Escape {
    fn next(self, ch: char) -> Self {
        match (self, ch) {
            (Self::Osc | Self::OscEsc, '\x07') | (Self::OscEsc, '\\') => Self::Text,
            (Self::Osc | Self::OscEsc, '\x1b') => Self::OscEsc,
            (Self::Osc | Self::OscEsc, _) => Self::Osc,
            (_, '\x1b') => Self::Esc,
            (Self::Esc, '[') => Self::Csi,
            (Self::Esc, ']') => Self::Osc,
            (Self::Csi, ' '..='?') => Self::Csi,
            _ => Self::Text,
        }
    }
}

#[derive(Default)]
struct Pending {
    text: String,
    utf8_tail: Vec<u8>,
    escape: Escape,
    control_start: usize,
    discarding: bool,
    redraw: Option<usize>,
    sgr_prefix: usize,
    seq: u64,
    time: u64,
}

impl Pending {
    // Decode once so the byte budget includes the UTF-8 cost of replacement
    // characters. Only an unfinished code point can span two reads.
    fn read(&mut self, bytes: &[u8], eof: bool, mut emit: impl FnMut(Message)) {
        let mut joined = std::mem::take(&mut self.utf8_tail);
        let bytes = if joined.is_empty() {
            bytes
        } else {
            joined.extend_from_slice(bytes);
            &joined
        };
        let mut chunks = bytes.utf8_chunks().peekable();
        while let Some(chunk) = chunks.next() {
            for ch in chunk.valid().chars() {
                self.push(ch, &mut emit);
            }
            let invalid = chunk.invalid();
            if invalid.is_empty() {
                continue;
            }
            if !eof
                && chunks.peek().is_none()
                && std::str::from_utf8(invalid).is_err_and(|e| e.error_len().is_none())
            {
                self.utf8_tail.extend_from_slice(invalid);
            } else {
                self.push(char::REPLACEMENT_CHARACTER, &mut emit);
            }
        }
    }

    fn push(&mut self, ch: char, emit: &mut impl FnMut(Message)) {
        if ch == '\n' {
            emit(self.take_line());
            return;
        }
        if ch == '\r' && self.escape == Escape::Text {
            self.redraw.get_or_insert(self.text.len());
            return;
        }
        if self.discarding {
            self.escape = self.escape.next(ch);
            self.discarding = self.escape != Escape::Text;
            return;
        }
        if self.escape == Escape::Text {
            // A bare CR or CRLF preserves the last progress frame.
            if ch == '\t' || !ch.is_ascii_control() {
                if let Some(end) = self.redraw.take() {
                    self.overwrite(end);
                }
            }
            self.control_start = self.text.len();
        }
        if self.text.len() + ch.len_utf8() > MAX_PENDING {
            // Move an unfinished CSI/OSC to the next segment intact. A single
            // oversized control must be consumed through its terminator, so
            // its payload can never turn into visible text.
            if self.control_start == 0 {
                self.text.clear();
                self.escape = self.escape.next(ch);
                self.discarding = self.escape != Escape::Text;
                return;
            }
            let tail = self.text.split_off(self.control_start);
            let escape = self.escape;
            emit(self.take_line());
            self.text = tail;
            self.escape = escape;
        }
        self.escape = self.escape.next(ch);
        self.text.push(ch);
    }

    fn overwrite(&mut self, end: usize) {
        // Redrawing erases glyphs, but SGR changes (including resets) still
        // affect the new frame and subsequent lines. Only scan the latest frame.
        static SGR: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new(r"\x1b\[[0-9;]*m").unwrap());
        if !self.text[self.sgr_prefix..end].contains('\x1b') {
            self.text.drain(self.sgr_prefix..end);
            return;
        }
        let frame = self.text.split_off(self.sgr_prefix);
        let (old, after_cr) = frame.split_at(end - self.sgr_prefix);
        for code in SGR.find_iter(old).map(|m| m.as_str()) {
            if matches!(code, "\x1b[m" | "\x1b[0m") {
                self.text.clear();
            }
            if !self.text.ends_with(code) {
                self.text.push_str(code);
            }
        }
        self.sgr_prefix = self.text.len();
        self.text.push_str(after_cr);
    }

    fn take_line(&mut self) -> Message {
        let mut text = std::mem::take(self).text;
        // A short final progress frame can still own a 512 KiB allocation.
        if text.capacity() > text.len() * 2 {
            text.shrink_to_fit();
        }
        text.into()
    }

    fn snapshot(&self, stream: &'static str) -> Line {
        Line {
            seq: self.seq,
            time: self.time,
            stream,
            partial: true,
            text: self.text.clone(),
            en: None,
        }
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
    pending: HashMap<&'static str, Pending>,
    evicted_through: u64,
}

impl Session {
    fn log(&mut self, stream: &'static str, message: Message) {
        self.status.seq += 1;
        let line = Line {
            seq: self.status.seq,
            time: millis(),
            stream,
            partial: false,
            text: message.text,
            en: message.en,
        };
        self.bytes += line.bytes();
        self.lines.push_back(line);
        self.trim();
    }

    fn trim(&mut self) {
        let pending_bytes: usize = self
            .pending
            .values()
            .map(|p| p.text.len() + p.utf8_tail.len())
            .sum();
        while self.lines.len() + self.pending.len() > MAX_LINES
            || self.bytes + pending_bytes > MAX_BYTES
        {
            let removed = self.lines.pop_front().unwrap();
            self.bytes -= removed.bytes();
            self.evicted_through = removed.seq;
        }
    }

    fn output(&mut self, stream: &'static str, bytes: &[u8], eof: bool) {
        let mut pending = self.pending.remove(stream).unwrap_or_default();
        pending.read(bytes, eof, |line| self.log(stream, line));
        // An oversized control may leave an empty frame. Keep its parser
        // state and replace any snapshot the webview has already received.
        if pending.text.is_empty()
            && pending.utf8_tail.is_empty()
            && !pending.discarding
            && pending.seq == 0
        {
            return;
        }
        if eof {
            self.log(stream, pending.take_line());
        } else {
            self.status.seq += 1;
            pending.seq = self.status.seq;
            pending.time = millis();
            self.pending.insert(stream, pending);
            self.trim();
        }
    }

    fn lines_after(&self, after: u64) -> LogBatch {
        // Gaps in seq can also be replaced progress snapshots. Only a missed
        // committed line requires reloading both streams, including older partials.
        let reset = after < self.evicted_through;
        let after = if reset { 0 } else { after };
        let skip = self.lines.partition_point(|line| line.seq <= after);
        let mut lines: Vec<_> = self.lines.range(skip..).cloned().collect();
        // Only materialize the current partial lines when a client polls.
        for (&stream, pending) in &self.pending {
            if pending.seq > after {
                let index = lines.partition_point(|line| line.seq < pending.seq);
                lines.insert(index, pending.snapshot(stream));
            }
        }
        // The webview must evict the same committed lines as the byte-limited buffer.
        let first = self
            .lines
            .front()
            .map_or(self.status.seq + 1, |line| line.seq);
        LogBatch {
            lines,
            first,
            seq: self.status.seq,
            reset,
        }
    }
}

#[derive(Default)]
struct Inner {
    configs: Vec<Service>,
    // Bind pre-integration imports on first sight, without writing the
    // configuration file in the background. Persist on the next user save.
    observed: HashMap<String, Worktree>,
    worktree_poll: u64,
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

    pub fn begin_worktree_poll(&self) -> u64 {
        let mut db = self.lock();
        db.worktree_poll += 1;
        db.worktree_poll
    }

    pub fn observe_worktrees<'a>(
        &self,
        poll: u64,
        projects: impl IntoIterator<Item = &'a crate::orca::Project>,
    ) -> HashMap<String, Worktree> {
        // Match the sidebar's preference for the direct parent when two
        // workspace folders discover the same checkout.
        let mut by_path = HashMap::new();
        for project in projects {
            let owner = by_path.entry(project.path.as_path()).or_insert(project);
            if !owner.group.is_empty() && project.group.is_empty() {
                *owner = project;
            }
        }
        let mut db = self.lock();
        // The user may have changed folders while filesystem reads were pending.
        if poll != db.worktree_poll {
            return HashMap::new();
        }
        let Inner {
            configs, observed, ..
        } = &mut *db;
        for service in configs {
            if service.worktree.is_some() {
                continue;
            }
            let cwd = crate::orca::working_directory(&service.cwd);
            let Some(tree) = cwd.ancestors().find_map(|path| by_path.get(path)) else {
                continue;
            };
            if let Some(old) = observed.get(&service.id) {
                // A newly added folder can reveal a more specific checkout.
                // Never fall back to a parent or adopt a replacement identity.
                if tree.path == old.path
                    || !tree.path.starts_with(&old.path)
                    || by_path
                        .get(old.path.as_path())
                        .is_none_or(|p| p.identity != old.identity)
                {
                    continue;
                }
            }
            observed.insert(service.id.clone(), tree.binding());
        }
        observed.clone()
    }

    pub fn service_counts(&self, orca_roots: &[PathBuf]) -> (usize, usize, bool) {
        let db = self.lock();
        let mut total = 0;
        let mut running = 0;
        for service in &db.configs {
            if crate::orca::is_service(&service.id, &service.cwd, orca_roots) {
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

    #[cfg(test)]
    pub fn lines(&self, id: &str, after: u64) -> Vec<Line> {
        self.logs(id, after).lines
    }

    pub fn logs(&self, id: &str, after: u64) -> LogBatch {
        let db = self.lock();
        let Some(session) = db.sessions.get(id) else {
            return LogBatch::default();
        };
        session.lines_after(after)
    }

    pub fn clear(&self, id: &str) -> u64 {
        if let Some(s) = self.lock().sessions.get_mut(id) {
            s.lines.clear();
            s.pending.clear();
            s.bytes = 0;
            s.evicted_through = s.status.seq;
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
        // A descendant can keep a pipe open past the drain timeout.
        for stream in ["out", "err"] {
            session.output(stream, &[], true);
        }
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
            loop {
                let n = match source.read(&mut buf) {
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => 0,
                };
                let mut db = runner.lock();
                let Some(s) = db.sessions.get_mut(&id) else {
                    break;
                };
                if s.status.pid != Some(pid) {
                    break;
                }
                s.output(stream, &buf[..n], n == 0);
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
                if !u.tcp.is_empty() && u.tcp != s.status.ports {
                    let ports = u
                        .tcp
                        .iter()
                        .map(u16::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    s.log(
                        "system",
                        tr!("正在监听 TCP 端口 {ports}", "Listening on TCP {ports}"),
                    );
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_partial_output_are_isolated_by_pipe() {
        let mut s = Session::default();
        s.output("out", b"10%\r", false);
        let first = s.lines_after(0).lines;
        assert_eq!(first[0].text, "10%");
        assert!(first[0].partial);
        s.output("err", b"warning", false);
        s.output("out", b"40%\r100%\r", false);
        let next = s.lines_after(first[0].seq).lines;
        assert_eq!(next[0].text, "warning");
        assert_eq!(next[1].text, "100%");
        s.output("out", b"\n\n\tat example.Main\n", false);
        s.output("err", b"!", true);
        let lines = s.lines_after(next[1].seq).lines;
        assert_eq!(
            lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(),
            ["100%", "", "\tat example.Main", "warning!"]
        );
        assert!(lines.iter().all(|l| !l.partial));
        assert_eq!(s.lines_after(0).lines.len(), 4);
    }

    #[test]
    fn carriage_return_waits_for_visible_output_across_reads() {
        let mut s = Session::default();
        s.output("out", b"100%\r\x1b[", false);
        assert_eq!(s.lines_after(0).lines[0].text, "100%\x1b[");
        s.output("out", b"0m\nold\r\x1b[3", false);
        s.output("out", b"2mnew\r\x1b]8;;url\x1b", false);
        s.output("out", b"\\\x1b[0m", true);
        let lines = s.lines_after(0).lines;
        assert_eq!(lines[0].text, "100%\x1b[0m");
        assert_eq!(lines[1].text, "\x1b[32mnew\x1b]8;;url\x1b\\\x1b[0m");
        assert!(lines.iter().all(|line| !line.partial));
    }

    #[test]
    fn redraw_preserves_sgr_and_resets_without_replaying_old_frames() {
        let mut s = Session::default();
        s.output("out", b"\x1b[31mred\n\x1b[0m10%\r", false);
        let first = s.lines_after(0);
        assert_eq!(first.lines[1].text, "\x1b[0m10%");
        s.output("out", b"100%\nnormal\n\x1b[32m10%\r\x1b[", false);
        s.output("out", b"1m20%\r30%\r40%\n", true);
        let next = s.lines_after(first.seq);
        assert_eq!(next.lines[0].text, "\x1b[0m100%");
        assert_eq!(next.lines[1].text, "normal");
        assert_eq!(next.lines[2].text, "\x1b[32m\x1b[1m40%");

        for _ in 0..1000 {
            s.output("err", b"\x1b[31mwork\x1b[0m\r", false);
        }
        s.output("err", b"done\n", true);
        assert_eq!(s.lines_after(next.seq).lines[0].text, "\x1b[0mdone");
    }

    #[test]
    fn long_lines_never_split_control_sequences() {
        for control in [
            "\x1b[38;5;196m",
            "\x1b]8;;https://example.com/目标\x1b\\",
            "\x1b]title\x07",
        ] {
            let mut s = Session::default();
            let prefix = "x".repeat(MAX_PENDING - 2);
            s.output("out", prefix.as_bytes(), false);
            for byte in control.bytes() {
                s.output("out", &[byte], false);
            }
            s.output("out", b"label\n", true);
            let batch = s.lines_after(0);
            assert_eq!(batch.lines.len(), 2);
            assert_eq!(batch.lines[0].text, prefix);
            assert_eq!(batch.lines[1].text, format!("{control}label"));
        }
    }

    #[test]
    fn oversized_control_is_discarded_until_the_terminator() {
        let mut s = Session::default();
        s.output("out", b"before\x1b]8;;", false);
        s.output("out", &vec![b'x'; MAX_PENDING + 100], false);
        s.output("out", b"hidden\x1b", false);
        s.output("out", b"\\after\n", true);
        let batch = s.lines_after(0);
        assert_eq!(batch.lines[0].text, "before");
        assert_eq!(batch.lines[1].text, "after");
        assert!(batch
            .lines
            .iter()
            .all(|line| !line.text.contains("hidden") && !line.text.contains('x')));
    }

    #[test]
    fn invalid_utf8_is_charged_at_its_displayed_size_on_both_pipes() {
        let mut s = Session::default();
        s.output("out", b"\xff\xe4\xb8", false);
        assert_eq!(s.lines_after(0).lines[0].text, "\u{fffd}");
        s.output("out", b"\xad\n", false);
        assert_eq!(s.lines_after(0).lines[0].text, "\u{fffd}中");
        let bytes = vec![0xff; MAX_PENDING];
        for stream in ["out", "err"] {
            for chunk in bytes.chunks(8192) {
                s.output(stream, chunk, false);
            }
        }
        let batch = s.lines_after(0);
        assert!(batch.reset);
        assert_eq!(batch.lines.iter().filter(|l| l.partial).count(), 2);
        assert!(batch.lines.iter().all(|l| l.bytes() <= MAX_PENDING));
        assert!(batch.lines.iter().map(Line::bytes).sum::<usize>() <= MAX_BYTES);
        s.output("err", b"\xe4\xb8", true);
        let last = s.lines_after(batch.seq);
        assert!(last.lines[0].text.ends_with('\u{fffd}'));
        assert!(!last.lines[0].partial);
    }

    #[test]
    fn resync_only_when_a_committed_line_was_missed() {
        let mut s = Session::default();
        s.output("out", b"10%", false);
        let cursor = s.lines_after(0).seq;
        s.output("out", b"\r20%", false);
        s.output("out", b"\r30%", false);
        assert!(!s.lines_after(cursor).reset);
        s.output("out", b"\r100%\n", false);
        let completed = s.status.seq;
        s.output("err", &vec![b'\n'; MAX_LINES], false);
        assert!(!s.lines_after(completed).reset);
        let batch = s.lines_after(cursor);
        assert!(batch.reset);
        assert_eq!(batch.lines.len(), MAX_LINES);
        assert!(batch.lines.iter().all(|l| l.stream == "err"));
        assert_eq!(batch.seq, completed + MAX_LINES as u64);
    }

    #[test]
    fn byte_eviction_resends_an_unchanged_partial_on_the_other_pipe() {
        let mut s = Session::default();
        s.output("err", b"pending", false);
        s.output("out", b"\x1b[31mred\n", false);
        let cursor = s.status.seq;
        s.output("out", b"\x1b[0m\n", false);
        for _ in 0..4 {
            s.output("out", &vec![b'x'; MAX_PENDING], true);
        }
        let batch = s.lines_after(cursor);
        assert!(batch.reset);
        assert_eq!(batch.lines[0].text, "pending");
        assert!(batch.lines[0].partial);
        assert!(batch.lines[0].seq < batch.first);
        assert!(!s.lines_after(batch.seq).reset);
        assert!(s.lines_after(batch.seq).lines.is_empty());
    }

    #[test]
    fn split_utf8_long_lines_and_eviction() {
        let mut s = Session::default();
        s.output("out", b"\x1b[36m\xe4\xb8", false);
        assert_eq!(s.lines_after(0).lines[0].text, "\x1b[36m");
        s.output("out", b"\xad\x1b[0m\n", false);
        assert_eq!(s.lines_after(0).lines[0].text, "\x1b[36m中\x1b[0m");
        let text = format!("{}中文", "a".repeat(MAX_PENDING - 1));
        s.output("out", text.as_bytes(), true);
        let lines = s.lines_after(0).lines;
        assert_eq!(lines[1].text.clone() + &lines[2].text, text);
        let start = s.status.seq;
        s.output("out", &vec![b'\n'; MAX_LINES + 10], false);
        let batch = s.lines_after(start);
        assert_eq!(batch.lines.len(), MAX_LINES);
        assert_eq!(batch.first, start + 11);
        for _ in 0..5 {
            s.output("err", &vec![b'a'; MAX_PENDING], true);
        }
        assert_eq!(s.bytes, MAX_BYTES);
        assert_eq!(s.lines.len(), 4);
    }
}
