use crate::config::{self, Result};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

pub struct Subscription {
    code: String,
    record: PathBuf,
    active: Mutex<bool>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Locked,
    Active,
}

impl Subscription {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("config.json");
        if !path.try_exists().map_err(|e| e.to_string())? {
            config::store(&path, &serde_json::json!({ "activationCode": "123456" }))?;
        }
        let settings: serde_json::Value = config::load(&path)?;
        let code = settings["activationCode"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                tr!(
                    "请在 {} 中将 activationCode 设置为非空字符串。",
                    "Set activationCode to a nonempty string in {}.",
                    path.display()
                )
            })?;
        let record = dir.join("activation.json");
        let active = config::load::<serde_json::Value>(&record)
            .is_ok_and(|saved| saved["code"].as_str() == Some(code));
        Ok(Self {
            code: code.to_owned(),
            record,
            active: Mutex::new(active),
        })
    }

    pub fn status(&self) -> Status {
        if *self.active.lock().unwrap() {
            Status::Active
        } else {
            Status::Locked
        }
    }

    pub fn activate(&self, candidate: &str) -> Result<bool> {
        if candidate != self.code {
            return Ok(false);
        }
        let mut active = self.active.lock().unwrap();
        config::store(&self.record, &serde_json::json!({ "code": candidate }))?;
        *active = true;
        Ok(true)
    }

    // Keep the idle check and service starts mutually exclusive, including delayed restarts.
    pub fn deactivate(&self, idle: impl FnOnce() -> bool) -> Result<bool> {
        let mut active = self.active.lock().unwrap();
        if !idle() {
            return Ok(false);
        }
        if let Err(error) = fs::remove_file(&self.record) {
            if error.kind() != std::io::ErrorKind::NotFound {
                return Err(tr!(
                    "无法移除激活记录 ({error})",
                    "Could not remove the activation record ({error})"
                ));
            }
        }
        *active = false;
        Ok(true)
    }

    pub fn while_active<T>(
        &self,
        action: impl FnOnce() -> crate::config::Result<T>,
    ) -> crate::config::Result<T> {
        let active = self.active.lock().unwrap();
        if !*active {
            return Err(tr!(
                "请先激活 Code Launcher",
                "Activate Code Launcher first."
            ));
        }
        action()
    }

    pub fn allows(&self, command: &str) -> bool {
        matches!(
            command,
            "subscription_status" | "activate" | "menu_language" | "confirm_quit"
        ) || self.status() == Status::Active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn first_launch_creates_the_default_config() {
        let dir = tempdir().unwrap();
        let sub = Subscription::load(dir.path()).unwrap();
        let settings: serde_json::Value = config::load(&dir.path().join("config.json")).unwrap();
        assert_eq!(settings["activationCode"], "123456");
        assert_eq!(sub.status(), Status::Locked);
        assert!(sub.allows("activate"));
        assert!(sub.allows("subscription_status"));
        for attempt in ["", "12345", "654321", " 123456", "123456 ", "123456\n"] {
            assert!(!sub.activate(attempt).unwrap());
            assert!(!sub.allows("list"));
            assert!(!dir.path().join("activation.json").exists());
        }
        assert!(sub.activate("123456").unwrap());
        assert_eq!(sub.status(), Status::Active);
    }

    #[test]
    fn an_edited_config_takes_effect_on_next_launch() {
        let dir = tempdir().unwrap();
        let first = Subscription::load(dir.path()).unwrap();
        let file = dir.path().join("config.json");
        let edited = r#"{"activationCode":"New-暗号","other":true}"#;
        fs::write(&file, edited).unwrap();
        assert!(first.activate("123456").unwrap());
        assert!(!first.activate("New-暗号").unwrap());
        let next = Subscription::load(dir.path()).unwrap();
        assert_eq!(next.status(), Status::Locked);
        assert!(!next.activate("123456").unwrap());
        assert!(next.activate("New-暗号").unwrap());
        assert!(Subscription::load(dir.path()).unwrap().allows("list"));
        assert_eq!(fs::read_to_string(&file).unwrap(), edited);
    }

    #[test]
    fn invalid_config_is_not_overwritten_or_replaced_with_the_default() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("config.json");
        for invalid in [
            "{",
            "{}",
            r#"{"activationCode":"  "}"#,
            r#"{"activationCode":123456}"#,
        ] {
            fs::write(&file, invalid).unwrap();
            assert!(Subscription::load(dir.path()).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), invalid);
        }
    }

    #[test]
    fn activation_survives_restart_until_deactivated() {
        let dir = tempdir().unwrap();
        let sub = Subscription::load(dir.path()).unwrap();
        assert!(sub.activate("123456").unwrap());
        let sub = Subscription::load(dir.path()).unwrap();
        assert_eq!(sub.status(), Status::Active);
        assert!(sub.allows("control"));
        assert!(!sub.deactivate(|| false).unwrap());
        assert!(sub.while_active(|| Ok(())).is_ok());
        assert!(Subscription::load(dir.path()).unwrap().allows("control"));
        assert!(sub.deactivate(|| true).unwrap());
        assert!(!dir.path().join("activation.json").exists());
        assert_eq!(
            Subscription::load(dir.path()).unwrap().status(),
            Status::Locked
        );
        assert!(sub.while_active(|| Ok(())).is_err());
        for command in [
            "list",
            "control",
            "logs",
            "save",
            "samples",
            "inspect",
            "workspace_list",
            "change_workspace",
        ] {
            assert!(!sub.allows(command));
        }
        assert!(sub.activate("123456").unwrap());
    }

    #[test]
    fn missing_or_invalid_record_prompts_again_without_changing_the_config() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("activation.json");
        let launch = || Subscription::load(dir.path()).unwrap();
        assert!(launch().activate("123456").unwrap());
        fs::remove_file(&file).unwrap();
        assert_eq!(launch().status(), Status::Locked);
        for invalid in ["{", "{}", r#"{"code":"wrong"}"#] {
            fs::write(&file, invalid).unwrap();
            let sub = launch();
            assert_eq!(sub.status(), Status::Locked);
            assert!(sub.activate("123456").unwrap());
            assert_eq!(launch().status(), Status::Active);
        }
    }
}
