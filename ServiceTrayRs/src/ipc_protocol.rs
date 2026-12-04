use serde::{Deserialize, Serialize};

pub const PIPE_NAME: &str = r"\\.\pipe\ServiceManager";

pub const CMD_LIST: &str = "list";
pub const CMD_GET_SERVICE: &str = "get_service";
pub const CMD_START: &str = "start";
pub const CMD_STOP: &str = "stop";
pub const CMD_RESTART: &str = "restart";
pub const CMD_START_GROUP: &str = "start_group";
pub const CMD_STOP_GROUP: &str = "stop_group";
pub const CMD_STATUS: &str = "status";
pub const CMD_RELOAD: &str = "reload";

#[derive(Debug, Deserialize, Default)]
pub struct IpcRequest {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub service: String,
    #[serde(default)]
    pub group: String,
}

#[derive(Debug, Serialize)]
pub struct ServiceListItem {
    pub name: String,
    pub group: String,
    pub state: String,
    pub port: u16,
    pub process: String,
    pub open: String,
}
