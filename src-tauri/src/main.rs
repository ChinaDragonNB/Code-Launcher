#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod locale;
mod config;
mod discover;
mod idea;
mod launch;
mod orca;
mod platform;
mod runner;
mod sdk;
mod subscription;
#[cfg(test)]
mod tests;
mod workspaces;

use config::{Result, Service};
use runner::{LogBatch, Runner, Status};
use std::{collections::HashMap, fs, path::PathBuf, thread, time::Duration};
use subscription::Subscription;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use workspaces::{Destination, Registry, Workspaces};

#[tauri::command]
fn subscription_status(subscription: State<Subscription>) -> subscription::Status {
    subscription.status()
}

#[tauri::command]
fn activate(subscription: State<Subscription>, code: String) -> Result<bool> {
    subscription.activate(&code)
}

#[tauri::command]
fn deactivate(subscription: State<Subscription>, spaces: State<Registry>) -> Result<bool> {
    subscription.deactivate(|| {
        let registry = spaces.lock().unwrap();
        registry.window_count() == 1 && registry.running().is_empty()
    })
}

#[tauri::command]
fn font_families() -> Vec<String> {
    platform::font_families()
}

#[tauri::command]
fn list(runner: Runner) -> Vec<Service> {
    runner.list()
}

#[tauri::command]
fn save(runner: Runner, configs: Vec<Service>) -> Result<Vec<Service>> {
    runner.save(configs)?;
    Ok(runner.list())
}

#[tauri::command]
async fn preview(runner: Runner, mut service: Service) -> Result<locale::Message> {
    tauri::async_runtime::spawn_blocking(move || {
        runner.defaults().apply(&mut service);
        service.preview()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn inspect(cwd: String, root_only: Option<bool>) -> Result<discover::Scan> {
    tauri::async_runtime::spawn_blocking(move || {
        if root_only == Some(true) {
            orca::inspect(&cwd)
        } else {
            discover::scan(&cwd)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize)]
struct OrcaFolder {
    root: String,
    projects: Vec<orca::Project>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<locale::Message>,
}

#[derive(serde::Serialize)]
struct OrcaProjects {
    folders: Vec<OrcaFolder>,
    bindings: HashMap<String, config::Worktree>,
}

#[tauri::command]
async fn orca_projects(runner: Runner, roots: Vec<String>) -> OrcaProjects {
    let poll = runner.begin_worktree_poll();
    if roots.is_empty() {
        return OrcaProjects {
            folders: Vec::new(),
            bindings: HashMap::new(),
        };
    }
    // Discover folders concurrently, but bind legacy services only once the
    // complete set of possible owners is known, regardless of completion order.
    let scans: Vec<_> = roots
        .into_iter()
        .map(|root| {
            let cwd = root.clone();
            let scan = tauri::async_runtime::spawn_blocking(move || orca::projects(&cwd));
            (root, scan)
        })
        .collect();
    let mut folders = Vec::with_capacity(scans.len());
    for (root, scan) in scans {
        let result = scan.await.unwrap_or_else(|e| Err(e.to_string().into()));
        let (projects, error) = match result {
            Ok(projects) => (projects, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        folders.push(OrcaFolder {
            root,
            projects,
            error,
        });
    }
    let bindings = runner.observe_worktrees(poll, folders.iter().flat_map(|f| &f.projects));
    OrcaProjects { folders, bindings }
}

#[tauri::command]
async fn orca_services(runner: Runner, cwd: String) -> Result<Vec<orca::Detected>> {
    tauri::async_runtime::spawn_blocking(move || orca::services(&cwd, runner.list()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn scripts(cwd: String) -> Vec<(String, String)> {
    discover::scripts(&config::expand(&cwd))
}

#[tauri::command]
fn sdk_defaults(runner: Runner) -> sdk::Defaults {
    runner.defaults()
}

#[tauri::command]
fn save_defaults(app: AppHandle, runner: Runner, defaults: sdk::Defaults) -> Result<()> {
    runner.set_defaults(defaults)?;
    let _ = app.emit("sdk-changed", runner.defaults());
    Ok(())
}

#[tauri::command]
async fn installed(cwd: String) -> Result<sdk::Installed> {
    tauri::async_runtime::spawn_blocking(move || sdk::installed(&cwd))
        .await
        .map_err(|e| e.to_string().into())
}

#[tauri::command]
fn statuses(runner: Runner) -> HashMap<String, Status> {
    runner.statuses()
}

#[tauri::command]
fn logs(runner: Runner, id: String, after: u64) -> LogBatch {
    runner.logs(&id, after)
}

#[tauri::command]
fn clear(runner: Runner, id: String) -> u64 {
    runner.clear(&id)
}

#[tauri::command]
async fn control(
    app: AppHandle,
    runner: Runner,
    id: String,
    action: String,
    worktree: Option<config::Worktree>,
) -> Result<()> {
    let r = runner;
    tauri::async_runtime::spawn_blocking(move || {
        // A project-scoped action can arrive after replacement but before
        // the next poll. Explicit Stop in Running Services stays available.
        if worktree.is_some() || action == "restart" {
            r.check_control(&id, worktree.as_ref())?;
        }
        match action.as_str() {
            "start" | "rebuild" => app
                .state::<Subscription>()
                .while_active(|| r.launch(&id, action == "rebuild")),
            "stop" => {
                r.stop(&id);
                Ok(())
            }
            "restart" => {
                r.stop(&id);
                r.wait_stopped(&id)?;
                app.state::<Subscription>().while_active(|| r.start(&id))
            }
            _ => Err(tr!("未知操作", "Unknown action.")),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reveal(runner: Runner, id: String, port: Option<u16>) -> Result<()> {
    let c = runner
        .list()
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| tr!("找不到服务", "Service not found."))?;
    if let Some(port) = port {
        if runner
            .statuses()
            .get(&id)
            .is_some_and(|s| s.ports.contains(&port))
        {
            return platform::open(&format!("http://127.0.0.1:{port}"));
        }
        return Err(tr!("该端口已关闭", "This port is closed."));
    }
    let path = config::expand(&c.cwd);
    if !path.is_dir() {
        return Err(tr!(
            "工作目录不存在",
            "The working directory does not exist."
        ));
    }
    platform::open(&path.to_string_lossy())
}

fn data_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path().app_data_dir().map_err(|e| e.to_string().into())
}

#[tauri::command]
fn samples(app: AppHandle) -> Result<Vec<Service>> {
    install_samples(&data_dir(&app)?.join("samples"))
}

fn install_samples(dir: &std::path::Path) -> Result<Vec<Service>> {
    macro_rules! copy_samples {
        ($($path:literal),+) => { $( {
            let file=dir.join($path);
            if !file.exists(){
                fs::create_dir_all(file.parent().unwrap()).map_err(|e|e.to_string())?;
                fs::write(&file,include_bytes!(concat!("../../samples/",$path))).map_err(|e|e.to_string())?;
            }
        } )+ };
    }
    copy_samples!(
        "tea-menu/pom.xml",
        "tea-menu/src/main/java/demo/TeaMenuApplication.java",
        "picnic-web/package.json",
        "picnic-web/server.cjs",
        "squirrel-log/main.py",
        "park-weather/go.mod",
        "park-weather/main.go"
    );
    let mut spring = Service::new(
        "spring",
        "TeaMenuApplication",
        &dir.join("tea-menu"),
        "demo.TeaMenuApplication",
    );
    spring.tool = "maven".into();
    spring.profile = "local".into();
    let mut web = Service::new("npm", "picnic-web", &dir.join("picnic-web"), "dev");
    web.tool = "npm".into();
    let mut snacks = Service::new("npm", "snack-api", &dir.join("picnic-web"), "mock");
    snacks.tool = "npm".into();
    let weather = Service::new("go", "park-weather", &dir.join("park-weather"), ".");
    let squirrel = Service::new(
        "python",
        "squirrel-log",
        &dir.join("squirrel-log"),
        "main.py",
    );
    Ok(vec![spring, web, snacks, weather, squirrel])
}

fn launcher_window(label: &str) -> bool {
    label == "main" || label.starts_with("workspace-")
}

fn active_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    app.webview_windows()
        .into_values()
        .filter(|w| launcher_window(w.label()))
        .max_by_key(|w| w.is_focused().unwrap_or(false))
}

fn focus(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.unminimize()?;
    window.show()?;
    window.set_focus()
}

#[tauri::command]
fn workspace_list(
    window: tauri::WebviewWindow,
    spaces: State<Registry>,
    orca_roots: Option<HashMap<String, Vec<PathBuf>>>,
) -> Result<Vec<workspaces::WorkspaceInfo>> {
    let info = spaces
        .lock()
        .unwrap()
        .list(window.label(), orca_roots.as_ref())?;
    if let Some(current) = info.iter().find(|entry| entry.current) {
        let _ = window.set_title(&format!("{} — Code Launcher", current.name));
    }
    Ok(info)
}

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum WorkspaceAction {
    Create { name: String },
    Open { id: String },
    Rename { name: String },
    Delete,
}

#[tauri::command]
async fn change_workspace(
    app: AppHandle,
    window: tauri::WebviewWindow,
    workspace_id: String,
    action: WorkspaceAction,
    new_window: bool,
) -> Result<()> {
    let spaces = app.state::<Registry>();
    let label = window.label();
    let deleting = matches!(action, WorkspaceAction::Delete);
    let destination = {
        let mut registry = spaces.lock().unwrap();
        registry.check_current(label, &workspace_id)?;
        match action {
            WorkspaceAction::Create { name } => {
                let id = registry.create(&name)?;
                registry.select(label, &id, new_window)?
            }
            WorkspaceAction::Open { id } => registry.select(label, &id, new_window)?,
            WorkspaceAction::Rename { name } => return registry.rename(label, &name),
            WorkspaceAction::Delete => registry.delete(label, &workspace_id)?,
        }
    };
    // Tauri dispatches window creation and destruction to the UI thread. Never hold
    // the registry lock here, as window events need it too.
    match destination {
        Destination::Current => Ok(()),
        Destination::Focus(other) => {
            let target = app.get_webview_window(&other).ok_or_else(|| {
                tr!(
                    "工作空间窗口已关闭，请重试",
                    "The workspace window has closed. Try again."
                )
            })?;
            focus(&target).map_err(|e| e.to_string())?;
            if deleting {
                window.destroy().map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        Destination::New(new_label) => {
            let mut config = app.config().app.windows[0].clone();
            config.label = new_label.clone();
            config.url = tauri::WebviewUrl::App("index.html#workspace".into());
            config.maximized = false;
            let result = tauri::WebviewWindowBuilder::from_config(&app, &config)
                .and_then(|builder| builder.build());
            match result {
                Ok(created) => {
                    let _ = created.set_focus();
                    Ok(())
                }
                Err(error) => {
                    spaces.lock().unwrap().unbind(&new_label);
                    Err(error.to_string().into())
                }
            }
        }
    }
}

fn request_quit(app: &AppHandle) {
    let running = app.state::<Registry>().lock().unwrap().running();
    if running.is_empty() {
        app.exit(0);
    } else if let Some(window) = active_window(app) {
        let _ = focus(&window);
        let _ = app.emit_to(window.label(), "quit-requested", running);
    }
}

fn shutdown(app: &AppHandle) {
    let runners = app.state::<Registry>().lock().unwrap().runners();
    for runner in runners {
        runner.shutdown();
    }
}

#[tauri::command]
async fn confirm_quit(app: AppHandle) {
    thread::spawn(move || {
        shutdown(&app);
        app.exit(0);
    });
}

fn show_help(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("help") {
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }
    let page = if app.state::<Subscription>().status() == subscription::Status::Active {
        "index.html#help"
    } else {
        "index.html#help/activation"
    };
    tauri::WebviewWindowBuilder::new(app, "help", tauri::WebviewUrl::App(page.into()))
        .title("Code Launcher")
        .inner_size(820., 520.)
        .min_inner_size(660., 400.)
        .center()
        .build()?;
    Ok(())
}

fn native_menu(
    app: &AppHandle,
    english: bool,
    workspace: bool,
) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{
        AboutMetadata, Menu, MenuItem, SubmenuBuilder, HELP_SUBMENU_ID, WINDOW_SUBMENU_ID,
    };
    let label = |zh: &'static str, en: &'static str| if english { en } else { zh };
    let about = AboutMetadata {
        name: Some("Code Launcher".into()),
        version: Some(app.package_info().version.to_string()),
        short_version: app.config().bundle.macos.bundle_version.clone(),
        // The standard panel uses its regular text style for the footer.
        copyright: Some(format!(
            "{} BRUCE W\n{} chinadragonnb@gmail.com",
            label("作者", "Author"),
            label("邮箱", "Email")
        )),
        ..Default::default()
    };
    let settings = MenuItem::with_id(
        app,
        "settings",
        label("设置…", "Settings…"),
        workspace,
        Some("CmdOrCtrl+Comma"),
    )?;
    let quit = MenuItem::with_id(
        app,
        "quit",
        label("退出 Code Launcher", "Quit Code Launcher"),
        true,
        Some("CmdOrCtrl+Q"),
    )?;
    let launcher = SubmenuBuilder::new(app, "Code Launcher")
        .about_with_text(
            label("关于 Code Launcher", "About Code Launcher"),
            Some(about),
        )
        .separator()
        .item(&settings)
        .separator()
        .hide_with_text(label("隐藏 Code Launcher", "Hide Code Launcher"))
        .hide_others_with_text(label("隐藏其他应用", "Hide Others"))
        .show_all_with_text(label("显示全部", "Show All"))
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, label("编辑", "Edit"))
        .undo_with_text(label("撤销", "Undo"))
        .redo_with_text(label("重做", "Redo"))
        .separator()
        .cut_with_text(label("剪切", "Cut"))
        .copy_with_text(label("拷贝", "Copy"))
        .paste_with_text(label("粘贴", "Paste"))
        .select_all_with_text(label("全选", "Select All"))
        .build()?;
    let window = SubmenuBuilder::with_id(app, WINDOW_SUBMENU_ID, label("窗口", "Window"))
        .minimize_with_text(label("最小化", "Minimize"))
        .maximize_with_text(label("缩放", "Zoom"))
        .fullscreen_with_text(label("切换全屏", "Toggle Full Screen"))
        .separator()
        .close_window_with_text(label("关闭窗口", "Close Window"))
        .build()?;
    let help = SubmenuBuilder::with_id(app, HELP_SUBMENU_ID, label("帮助", "Help"))
        .text("help", label("帮助", "Help"))
        .separator()
        .text("subscription", label("订阅…", "Subscription…"))
        .build()?;
    Menu::with_items(app, &[&launcher, &edit, &window, &help])
}

// Native menus and fatal configuration dialogs can appear before the webview
// has loaded its preferences. Remember the last resolved UI language for them.
fn startup_english(app: &AppHandle) -> bool {
    data_dir(app)
        .and_then(|dir| config::load::<String>(&dir.join("language.json")))
        .is_ok_and(|language| language == "en-US")
}

#[tauri::command]
async fn menu_language(app: AppHandle, english: bool) -> Result<()> {
    let active = app.state::<Subscription>().status() == subscription::Status::Active;
    let menu = native_menu(&app, english, active).map_err(|e| e.to_string())?;
    app.set_menu(menu).map_err(|e| e.to_string())?;
    if startup_english(&app) != english {
        let language = if english { "en-US" } else { "zh-CN" };
        config::store(&data_dir(&app)?.join("language.json"), &language)?;
    }
    Ok(())
}

fn commands() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool {
    tauri::generate_handler![
        subscription_status,
        activate,
        deactivate,
        workspace_list,
        change_workspace,
        list,
        font_families,
        menu_language,
        save,
        preview,
        inspect,
        orca_projects,
        orca_services,
        scripts,
        sdk_defaults,
        save_defaults,
        installed,
        statuses,
        logs,
        clear,
        control,
        reveal,
        samples,
        confirm_quit
    ]
}

fn main() {
    let commands = commands();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .menu(|app| native_menu(app, startup_english(app), false))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "quit" => request_quit(app),
            "help" => {
                if let Err(error) = show_help(app) {
                    app.dialog()
                        .message(error.to_string())
                        .title("Code Launcher")
                        .show(|_| {});
                }
            }
            action @ ("settings" | "subscription") => {
                if let Some(window) = active_window(app) {
                    let _ = focus(&window);
                    let _ = app.emit_to(window.label(), "app-menu", action);
                }
            }
            _ => {}
        })
        .invoke_handler(move |invoke| {
            let message = &invoke.message;
            if !launcher_window(message.webview_ref().label())
                || !message
                    .webview_ref()
                    .state::<Subscription>()
                    .allows(message.command())
            {
                invoke.resolver.reject(tr!(
                    "请先激活 Code Launcher",
                    "Activate Code Launcher first."
                ));
                return true;
            }
            commands(invoke)
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            fs::create_dir_all(&dir)?;
            let english = startup_english(app.handle());
            let subscription = match Subscription::load(&dir) {
                Ok(subscription) => subscription,
                Err(msg) => {
                    app.dialog()
                        .message(msg.get(english))
                        .title(
                            tr!("无法读取激活配置", "Could not read activation settings")
                                .get(english),
                        )
                        .blocking_show();
                    std::process::exit(1);
                }
            };
            app.manage(subscription);
            let registry = match Workspaces::load(dir) {
                Ok(spaces) => Registry::new(spaces),
                Err(msg) => {
                    app.dialog()
                        .message(msg.get(english))
                        .title(
                            tr!("无法读取服务配置", "Could not read service settings").get(english),
                        )
                        .blocking_show();
                    std::process::exit(1);
                }
            };
            app.manage(registry);
            let handle = app.handle().clone();
            thread::spawn(|| {
                platform::login_env();
            });
            thread::spawn(move || loop {
                thread::sleep(Duration::from_millis(900));
                let runners = handle.state::<Registry>().lock().unwrap().runners();
                for runner in runners {
                    runner.refresh_ports();
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Code Launcher")
        .run(|app, event| match event {
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::CloseRequested { api, .. },
                ..
            } if launcher_window(&label) => {
                let spaces = app.state::<Registry>();
                let registry = spaces.lock().unwrap();
                let last = registry.window_count() == 1;
                let running = last && !registry.running().is_empty();
                drop(registry);
                if running {
                    api.prevent_close();
                    request_quit(app);
                } else if last {
                    if let Some(help) = app.get_webview_window("help") {
                        let _ = help.destroy();
                    }
                }
            }
            RunEvent::WindowEvent {
                label,
                event: WindowEvent::Destroyed,
                ..
            } if launcher_window(&label) => {
                app.state::<Registry>().lock().unwrap().unbind(&label);
            }
            RunEvent::ExitRequested {
                api, code: None, ..
            } => {
                if !app.state::<Registry>().lock().unwrap().running().is_empty() {
                    api.prevent_exit();
                    request_quit(app);
                }
            }
            RunEvent::Exit => shutdown(app),
            _ => {}
        });
}
