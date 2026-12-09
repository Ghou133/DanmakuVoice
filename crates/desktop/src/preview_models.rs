//! Read the model inventory from the selected installation without running the service.
use super::{Controller, Provider, display};
use crate::OfflinePreview;
pub use danmakuvoice_engine::voice_library::{ModelIssueKind, ModelScan};
use std::path::PathBuf;

fn model_directory(state: &Controller, revision: u64, connection: &str) -> Result<PathBuf, String> {
    if !state.network_disabled || !state.isolated_preview || state.shutdown.is_cancelled() {
        return Err("当前无法读取隔离模型目录".into());
    }
    if state.config_snapshot.is_none() || state.config_revision != revision {
        return Err("服务设置已更新，请重新扫描".into());
    }
    if !state
        .store
        .connections()
        .map_err(display)?
        .iter()
        .any(|c| c.id == connection && c.settings.provider() == Provider::GptSovits)
    {
        return Err("未找到 GPT-SoVITS 连接".into());
    }
    state
        .local_services
        .gpt_sovits
        .directory
        .clone()
        .ok_or_else(|| "请先选择 GPT-SoVITS 安装目录".into())
}
impl OfflinePreview {
    pub fn scan_models(&self, revision: u64, connection: &str) -> Result<ModelScan, String> {
        let root = model_directory(&*self.app.lock()?, revision, connection)?;
        let scan = super::scan_sovits_models(&root).map_err(display)?;
        if model_directory(&*self.app.lock()?, revision, connection)? != root {
            return Err("服务目录已更新，请重新扫描".into());
        }
        Ok(scan)
    }
}
