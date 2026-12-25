use crate::{
    config::{self, Result},
    runner::{GlobalSdk, Runner},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::Mutex,
};
use tauri::{
    ipc::{CommandArg, CommandItem, InvokeBody, InvokeError},
    Manager,
};
use uuid::Uuid;

const DEFAULT: &str = "default";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    id: String,
    name: String,
}

#[derive(Serialize)]
pub struct WorkspaceInfo {
    pub home: PathBuf,
    pub id: String,
    pub name: String,
    pub current: bool,
    pub open: bool,
    pub services: Option<usize>,
    pub running: usize,
    #[serde(rename = "hasRunning")]
    pub has_running: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ServiceLocation {
    id: String,
    cwd: String,
}

pub enum Destination {
    Current,
    New(String),
    Focus(String),
}

pub type Registry = Mutex<Workspaces>;

pub struct Workspaces {
    root: PathBuf,
    sdk: GlobalSdk,
    entries: Vec<Entry>,
    runners: HashMap<String, Runner>,
    windows: HashMap<String, String>,
}

// Resolve every service command from the calling window, never from a client-supplied path.
impl<'a> CommandArg<'a, tauri::Wry> for Runner {
    fn from_command(
        command: CommandItem<'a, tauri::Wry>,
    ) -> std::result::Result<Self, InvokeError> {
        let view = command.message.webview_ref();
        let registry = view.state::<Registry>();
        let workspaces = registry.lock().unwrap();
        // A delayed action from the previous view must never reach a service
        // with the same ID in the workspace that just replaced it.
        if let InvokeBody::Json(body) = command.message.payload() {
            if let Some(expected) = body.get("workspaceId").and_then(|id| id.as_str()) {
                workspaces.check_current(view.label(), expected)?;
            }
        }
        Ok(workspaces.runner(view.label())?)
    }
}

impl Workspaces {
    pub fn load(root: PathBuf) -> Result<Self> {
        let path = root.join("workspaces.json");
        let entries: Vec<Entry> = if path.exists() {
            config::load(&path)?
        } else {
            vec![Entry {
                id: DEFAULT.into(),
                name: "Default".into(),
            }]
        };
        let mut ids = HashSet::new();
        if entries.is_empty()
            || entries.iter().any(|entry| {
                !ids.insert(&entry.id)
                    || (entry.id != DEFAULT && Uuid::parse_str(&entry.id).is_err())
            })
        {
            return Err(tr!("工作空间索引无效", "Invalid workspace index."));
        }
        let first = entries[0].id.clone();
        let sdk = GlobalSdk::load(root.join("sdk.json"))?;
        let mut spaces = Self {
            root,
            sdk,
            entries,
            runners: HashMap::new(),
            windows: HashMap::new(),
        };
        spaces.load_runner(&first)?;
        spaces.windows.insert("main".into(), first);
        Ok(spaces)
    }

    fn directory(&self, id: &str) -> PathBuf {
        // Existing installations keep their service, SDK, sample and cache paths.
        if id == DEFAULT {
            self.root.clone()
        } else {
            self.root.join("workspaces").join(id)
        }
    }

    fn load_runner(&mut self, id: &str) -> Result<()> {
        if !self.entries.iter().any(|e| e.id == id) {
            return Err(tr!("工作空间不存在", "Workspace not found."));
        }
        if !self.runners.contains_key(id) {
            let dir = self.directory(id);
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            self.runners.insert(
                id.into(),
                Runner::with_sdk(dir.join("services.json"), self.sdk.clone())?,
            );
        }
        Ok(())
    }

    fn current(&self, label: &str) -> Result<&str> {
        self.windows.get(label).map(String::as_str).ok_or_else(|| {
            tr!(
                "窗口未绑定工作空间",
                "No workspace is assigned to this window."
            )
        })
    }

    pub fn check_current(&self, label: &str, expected: &str) -> Result<()> {
        if self.current(label)? != expected {
            return Err(tr!("工作空间已切换", "The workspace has changed."));
        }
        Ok(())
    }

    fn runner(&self, label: &str) -> Result<Runner> {
        self.runners
            .get(self.current(label)?)
            .cloned()
            .ok_or_else(|| tr!("工作空间未加载", "The workspace has not been loaded."))
    }

    pub fn list(
        &self,
        label: &str,
        orca_roots: Option<&HashMap<String, Vec<PathBuf>>>,
    ) -> Result<Vec<WorkspaceInfo>> {
        let current = self.current(label)?;
        Ok(self
            .entries
            .iter()
            .map(|e| {
                let roots = orca_roots
                    .and_then(|roots| roots.get(&e.id))
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let (services, running, has_running) = if let Some(runner) = self.runners.get(&e.id)
                {
                    let (total, running, active) = runner.service_counts(roots);
                    (Some(total), running, active)
                } else {
                    // Count unopened spaces without loading service details or creating runners.
                    let file = self.directory(&e.id).join("services.json");
                    let count = config::load::<Vec<ServiceLocation>>(&file)
                        .ok()
                        .map(|items| {
                            items
                                .iter()
                                .filter(|s| !crate::orca::is_service(&s.id, &s.cwd, roots))
                                .count()
                        });
                    (count, 0, false)
                };
                WorkspaceInfo {
                    home: config::expand("~"),
                    id: e.id.clone(),
                    name: e.name.clone(),
                    current: e.id == current,
                    open: self.windows.values().any(|id| id == &e.id),
                    services,
                    running,
                    has_running,
                }
            })
            .collect())
    }

    fn save_entries(&mut self, next: Vec<Entry>) -> Result<()> {
        let path = self.root.join("workspaces.json");
        if path.exists() && config::load::<Vec<Entry>>(&path)? != self.entries {
            return Err(tr!(
                "工作空间列表已由其他应用实例修改，请重新启动后再试",
                "Another instance of Code Launcher changed the workspace list. Restart the app and try again."
            ));
        }
        config::store(&path, &next)?;
        self.entries = next;
        Ok(())
    }

    fn validated_name(&self, name: &str, except: Option<&str>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err(tr!(
                "请输入 1 至 64 个字符的工作空间名称",
                "Enter a workspace name between 1 and 64 characters long."
            ));
        }
        if self
            .entries
            .iter()
            .any(|e| Some(e.id.as_str()) != except && e.name.to_lowercase() == name.to_lowercase())
        {
            return Err(tr!(
                "工作空间名称已存在",
                "A workspace with this name already exists."
            ));
        }
        Ok(name.into())
    }

    pub fn create(&mut self, name: &str) -> Result<String> {
        let name = self.validated_name(name, None)?;
        let id = Uuid::new_v4().to_string();
        let mut next = self.entries.clone();
        next.push(Entry {
            id: id.clone(),
            name,
        });
        self.save_entries(next)?;
        Ok(id)
    }

    pub fn rename(&mut self, label: &str, name: &str) -> Result<()> {
        let id = self.current(label)?;
        let name = self.validated_name(name, Some(id))?;
        let mut next = self.entries.clone();
        let entry = next
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| tr!("工作空间不存在", "Workspace not found."))?;
        entry.name = name;
        self.save_entries(next)
    }

    pub fn select(&mut self, label: &str, id: &str, new_window: bool) -> Result<Destination> {
        self.current(label)?;
        if let Some((existing, _)) = self.windows.iter().find(|(_, current)| *current == id) {
            return Ok(Destination::Focus(existing.clone()));
        }
        self.load_runner(id)?;
        if new_window {
            let new_label = format!("workspace-{}", Uuid::new_v4());
            self.windows.insert(new_label.clone(), id.into());
            Ok(Destination::New(new_label))
        } else {
            self.windows.insert(label.into(), id.into());
            Ok(Destination::Current)
        }
    }

    pub fn delete(&mut self, label: &str, expected: &str) -> Result<Destination> {
        self.check_current(label, expected)?;
        let id = expected.to_owned();
        if self.entries.len() == 1 {
            return Err(tr!(
                "至少需要保留一个工作空间",
                "You must keep at least one workspace."
            ));
        }
        let next: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.id != id)
            .cloned()
            .collect();
        let fallback = next
            .iter()
            .find(|e| !self.windows.values().any(|v| v == &e.id))
            .unwrap_or(&next[0])
            .id
            .clone();
        self.load_runner(&fallback)?;
        let runner = self.runner(label)?;
        let dir = self.directory(&id);
        // Block scheduled starts before committing the removal. Restore the
        // index if the service file can't be removed.
        runner.retire_if_idle(|| {
            let previous = self.entries.clone();
            self.save_entries(next)?;
            if let Err(error) = fs::remove_file(dir.join("services.json")) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    self.save_entries(previous)?;
                    return Err(tr!(
                        "无法移除服务配置 ({error})",
                        "Could not remove the service configuration ({error})"
                    ));
                }
            }
            Ok(())
        })?;
        self.runners.remove(&id);
        // Never recursively delete the legacy root or any project or sample sources.
        let _ = fs::remove_dir_all(dir.join("cache"));
        if id != DEFAULT {
            let _ = fs::remove_dir(dir);
        }
        let destination = self.select(label, &fallback, false)?;
        if matches!(destination, Destination::Focus(_)) {
            self.unbind(label);
        }
        Ok(destination)
    }

    pub fn unbind(&mut self, label: &str) {
        self.windows.remove(label);
    }

    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    pub fn runners(&self) -> Vec<Runner> {
        self.runners.values().cloned().collect()
    }

    pub fn running(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|e| {
                let count = self.runners.get(&e.id)?.running().len();
                (count != 0).then(|| format!("{} ({count})", e.name))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Service, sdk::Defaults};
    use tempfile::tempdir;

    #[test]
    fn legacy_data_and_shared_sdk_survive_changes() {
        let root = tempdir().unwrap();
        let file = root.path().join("services.json");
        let mut service = Service::new("shell", "web", root.path(), "echo dev");
        service.env = "STAGE=dev".into();
        config::store(&file, &vec![service.clone()]).unwrap();
        let mut ws = Workspaces::load(root.path().into()).unwrap();
        let first = ws.runner("main").unwrap();
        assert_eq!(ws.list("main", None).unwrap()[0].name, "Default");
        assert_eq!(first.list(), [service.clone()]);
        assert!(ws.create(" default ").is_err());
        assert!(ws.create("  ").is_err());
        assert!(ws.delete("main", DEFAULT).is_err());
        let qa = ws.create(" QA ").unwrap();
        assert_eq!(ws.list("main", None).unwrap()[1].services, Some(0));
        ws.select("main", &qa, false).unwrap();
        let second = ws.runner("main").unwrap();
        assert!(second.list().is_empty());
        service.env = "STAGE=qa".into();
        second.save(vec![service.clone()]).unwrap();
        second
            .set_defaults(Defaults {
                node: "/opt/node".into(),
                ..Defaults::default()
            })
            .unwrap();
        assert_eq!(first.defaults().node, "/opt/node");
        assert_eq!(first.list()[0].env, "STAGE=dev");
        assert!(ws.rename("main", "DEFAULT").is_err());
        ws.rename("main", "验收").unwrap();
        let mut reloaded = Workspaces::load(root.path().into()).unwrap();
        let entries = reloaded.list("main", None).unwrap();
        assert_eq!(entries[1].name, "验收");
        assert_eq!(entries[1].services, Some(1));
        assert!(!reloaded.runners.contains_key(&qa));
        reloaded.select("main", &qa, false).unwrap();
        assert_eq!(reloaded.runner("main").unwrap().list(), [service]);
        assert_eq!(
            reloaded.runner("main").unwrap().defaults().node,
            "/opt/node"
        );
        reloaded.delete("main", &qa).unwrap();
        assert_eq!(reloaded.current("main").unwrap(), DEFAULT);
        assert!(reloaded.select("main", &qa, false).is_err());
        assert!(file.exists());
        assert!(root.path().join("sdk.json").exists());
        assert_eq!(
            Workspaces::load(root.path().into())
                .unwrap()
                .list("main", None)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn workspace_totals_exclude_orca_without_hiding_running_processes_from_deletion_checks() {
        let root = tempdir().unwrap();
        let mut ws = Workspaces::load(root.path().into()).unwrap();
        let qa = ws.create("QA").unwrap();
        let orca = root.path().join("Orca");
        let mut marked = Service::new("shell", "branch", root.path(), "sleep 10");
        marked.id = "orca-previous-folder".into();
        let imported = Service::new("shell", "old import", &orca.join("repo/task"), "true");
        let other = root.path().join("Other");
        let second = Service::new("shell", "other import", &other.join("repo/task"), "true");
        let regular = Service::new("shell", "web", &root.path().join("Orca-old"), "true");
        let configs = vec![marked.clone(), imported, second, regular];
        ws.runner("main").unwrap().save(configs.clone()).unwrap();
        ws.select("main", &qa, false).unwrap();
        ws.runner("main").unwrap().save(configs).unwrap();
        let roots = HashMap::from([(qa.clone(), vec![orca, other])]);
        let mut reopened = Workspaces::load(root.path().into()).unwrap();
        let entries = reopened.list("main", Some(&roots)).unwrap();
        assert_eq!(entries[0].services, Some(3));
        assert_eq!(entries[1].services, Some(1));
        assert!(!reopened.runners.contains_key(&qa));
        reopened.select("main", &qa, false).unwrap();
        let runner = reopened.runner("main").unwrap();
        runner.start(&marked.id).unwrap();
        let entries = reopened.list("main", Some(&roots)).unwrap();
        assert_eq!((entries[1].services, entries[1].running), (Some(1), 0));
        assert!(entries[1].has_running);
        assert!(reopened.delete("main", &qa).is_err());
        runner.stop(&marked.id);
        runner.wait_stopped(&marked.id).unwrap();
    }

    #[test]
    fn independent_windows_and_processes_with_identical_service_ids() {
        let root = tempdir().unwrap();
        let mut ws = Workspaces::load(root.path().into()).unwrap();
        let mut s = Service::new("shell", "api", root.path(), "echo dev");
        let first = ws.runner("main").unwrap();
        first.save(vec![s.clone()]).unwrap();
        let other = ws.create("Production").unwrap();
        let Destination::New(window) = ws.select("main", &other, true).unwrap() else {
            panic!()
        };
        let second = ws.runner(&window).unwrap();
        assert!(
            matches!(ws.select("main", &other, false).unwrap(), Destination::Focus(label) if label == window)
        );
        assert_eq!(ws.current("main").unwrap(), DEFAULT);
        s.target = "echo production; sleep 12".into();
        second.save(vec![s.clone()]).unwrap();
        second.start(&s.id).unwrap();
        assert!(ws.delete(&window, &other).is_err());
        assert!(first.statuses().is_empty());
        assert_eq!(ws.running(), ["Production (1)"]);
        let entries = ws.list("main", None).unwrap();
        assert_eq!((entries[0].services, entries[0].running), (Some(1), 0));
        assert_eq!((entries[1].services, entries[1].running), (Some(1), 1));
        ws.unbind(&window);
        assert!(ws.runner(&window).is_err());
        ws.select("main", &other, false).unwrap();
        assert!(ws.check_current("main", DEFAULT).is_err());
        ws.check_current("main", &other).unwrap();
        assert!(ws.runner("main").unwrap().statuses()[&s.id].active);
        second.stop(&s.id);
        second.wait_stopped(&s.id).unwrap();
        assert!(first.lines(&s.id, 0).is_empty());
        assert!(!second.lines(&s.id, 0).is_empty());
        ws.delete("main", &other).unwrap();
        assert!(second.start(&s.id).is_err());
        assert!(second.save(vec![]).is_err());
        assert_eq!(ws.runner("main").unwrap().list()[0].target, "echo dev");
    }

    #[test]
    fn changed_on_disk_is_not_deleted_by_an_old_window() {
        let root = tempdir().unwrap();
        let mut ws = Workspaces::load(root.path().into()).unwrap();
        ws.create("QA").unwrap();
        let file = root.path().join("services.json");
        let service = Service::new("shell", "web", root.path(), "echo current");
        config::store(&file, &vec![service.clone()]).unwrap();
        assert!(ws.delete("main", DEFAULT).is_err());
        let restored = Workspaces::load(root.path().into()).unwrap();
        assert_eq!(restored.list("main", None).unwrap().len(), 2);
        assert_eq!(restored.runner("main").unwrap().list(), [service]);
    }

    #[test]
    fn deleting_original_workspace_does_not_delete_shared_files_or_other_windows() {
        let root = tempdir().unwrap();
        let mut ws = Workspaces::load(root.path().into()).unwrap();
        fs::create_dir(root.path().join("samples")).unwrap();
        let project = root.path().join("samples/example.py");
        fs::write(&project, "print(42)").unwrap();
        let first = ws.runner("main").unwrap();
        first.save(vec![]).unwrap();
        first
            .set_defaults(Defaults {
                java: "/shared".into(),
                ..Defaults::default()
            })
            .unwrap();
        let id = ws.create("Another").unwrap();
        let Destination::New(other) = ws.select("main", &id, true).unwrap() else {
            panic!()
        };
        assert!(ws.delete("main", &id).is_err());
        assert!(
            matches!(ws.delete("main", DEFAULT).unwrap(), Destination::Focus(label) if label == other)
        );
        assert!(ws.runner("main").is_err());
        assert_eq!(ws.current(&other).unwrap(), id);
        assert!(!root.path().join("services.json").exists());
        assert!(project.exists());
        let restored = Workspaces::load(root.path().into()).unwrap();
        assert_eq!(restored.runner("main").unwrap().defaults().java, "/shared");
        assert_eq!(restored.current("main").unwrap(), id);
    }
}
