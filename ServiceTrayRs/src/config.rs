use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ServiceItem {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub stop: String,
    #[serde(default)]
    pub open: String,
    #[serde(default)]
    pub auto_open: bool,
    #[serde(default)]
    pub requires_docker: bool,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub check_port: u16,
    #[serde(default)]
    pub check_process: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GroupInfo {
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Config {
    #[serde(default)]
    pub services: Vec<ServiceItem>,
    #[serde(default)]
    pub groups: BTreeMap<String, GroupInfo>,
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn get_config_path() -> PathBuf {
    let dir = exe_dir();
    let root_cfg = dir.join("services.yaml");
    if root_cfg.exists() {
        return root_cfg;
    }
    dir.join("config").join("services.yaml")
}

pub fn load_config(path: &Path) -> Option<Config> {
    let content = fs::read_to_string(path).ok()?;
    let trimmed = content.trim_start_matches('\u{feff}');
    serde_yaml_ng::from_str::<Config>(trimmed).ok()
}

pub fn create_sample_config(path: &Path) -> bool {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
        let default_cfg = parent.join("services.default.yaml");
        if default_cfg.exists() && fs::copy(&default_cfg, path).is_ok() {
            return true;
        }
    }

    let sample = r#"# Service Manager configuration
# Edit this file to add / remove services.
# Commands are executed via cmd.exe /c ...

services:
  - name: "Docker Desktop"
    start: 'net start "com.docker.service"'
    stop:  'net stop "com.docker.service"'
    group: "Infrastructure"

  - name: "Local Web Server (Port 8080)"
    start: 'powershell.exe -NoProfile -Command "Start-Process python -ArgumentList ''-m http.server 8080'' -WindowStyle Hidden"'
    stop:  'powershell.exe -NoProfile -Command "Get-Process -Name python -ErrorAction SilentlyContinue | Stop-Process -Force"'
    open:  'http://127.0.0.1:8080'
    group: "Web Applications"
    check_port: 8080
"#;
    fs::write(path, sample).is_ok()
}
