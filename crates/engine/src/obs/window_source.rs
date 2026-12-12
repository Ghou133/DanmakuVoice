//! Local OBS window capture. Only an explicit command can create or show an
//! item. Browser-source synchronization is independent and never calls this.
use super::{
    OBS_DEFAULT_HOST, OVERLAY_SOURCE_NAME, ObsConnection, ObsError, ObsOverlayResult, ObsProbe,
    ObsSettings, OverlaySourceOutcome, STATUS_RESOURCE_NOT_FOUND, Value, json, probe_on,
};

pub const NATIVE_OVERLAY_TITLE: &str = "DanmakuVoice · Overlay";
pub const NATIVE_OVERLAY_EDGE: u32 = 4096;

// obs-studio 33.0.3: plugins/win-capture/window-capture.c and
// libobs/util/windows/window-helpers.{c,h}. The dropdown index is not the
// value. Automatic can pick BitBlt; class or process matching can capture
// the main window once the actual overlay closes.
const WGC: u32 = 2;
const TITLE_ONLY: u32 = 1;
const KIND: &str = "window_capture";

#[derive(Clone)]
pub struct OverlayWindow(String);

impl OverlayWindow {
    /// Only the local renderer supplies a class. Neither a caller-provided
    /// title nor an arbitrary executable is accepted from a settings file.
    pub fn for_class(class: &str) -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let exe = exe.file_name()?.to_str()?;
        if class.is_empty() || class.chars().any(char::is_control) || exe.is_empty() {
            return None;
        }
        let escape = |s: &str| s.replace('#', "#22").replace(':', "#3A");
        Some(Self(format!(
            "{NATIVE_OVERLAY_TITLE}:{}:{}",
            escape(class),
            escape(exe)
        )))
    }

    fn settings(&self) -> Value {
        json!({"window":self.0,"method":WGC,"priority":TITLE_ONLY,"cursor":false,
            "capture_audio":false,"client_area":true})
    }

    fn matches(&self, input: &Value) -> bool {
        let s = &input["inputSettings"];
        input["inputKind"] == KIND
            && s["window"] == self.0
            && s["method"] == WGC
            && s["priority"] == TITLE_ONLY
            && s["cursor"] == false
            && s.get("capture_audio").is_none_or(|v| v == false)
            && s.get("client_area").is_none_or(|v| v == true)
    }
}

pub async fn add_window_source(
    settings: &ObsSettings,
    password: Option<&str>,
    target: &OverlayWindow,
    current: impl Fn() -> bool,
) -> Result<ObsOverlayResult, ObsError> {
    if !settings.is_valid() {
        return Err(ObsError::InvalidSettings);
    }
    if !settings.is_local() {
        return Err(ObsError::OverlayRemote);
    }
    let mut local = settings.clone();
    if local.host.eq_ignore_ascii_case("localhost") {
        local.host = OBS_DEFAULT_HOST.to_owned();
    }
    let mut connection = ObsConnection::connect(&local, password).await?;
    let result = async {
        let probe = probe_on(&mut connection).await?;
        let overlay = install(&mut connection, target, &probe, &current).await;
        Ok(ObsOverlayResult {
            probe,
            overlay,
            refresh_attempted: false,
        })
    }
    .await;
    connection.close().await;
    result
}

async fn program(c: &mut ObsConnection) -> Result<String, ObsError> {
    let data = c
        .request("GetCurrentProgramScene", "读取当前场景", None)
        .await?;
    data.get("currentProgramSceneName")
        .or_else(|| data.get("sceneName"))
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .ok_or(ObsError::Protocol("当前场景"))
}

async fn ensure_current(
    c: &mut ObsConnection,
    scene: &str,
    current: &impl Fn() -> bool,
) -> Result<(), ObsError> {
    if program(c).await? != scene {
        return Err(ObsError::SceneChanged);
    }
    if !current() {
        return Err(ObsError::CaptureClosed);
    }
    Ok(())
}

async fn settings(c: &mut ObsConnection, name: &str) -> Result<Option<Value>, ObsError> {
    match c
        .request(
            "GetInputSettings",
            "核对窗口来源",
            Some(json!({"inputName":name})),
        )
        .await
    {
        Ok(value) => Ok(Some(value)),
        Err(ObsError::Request {
            code: STATUS_RESOURCE_NOT_FOUND,
            ..
        }) => Ok(None),
        Err(error) => Err(error),
    }
}

struct Item {
    id: u64,
    enabled: bool,
}

fn id(value: &Value) -> Result<u64, ObsError> {
    value["sceneItemId"]
        .as_u64()
        .ok_or(ObsError::Protocol("场景来源编号"))
}

/// Limit discovery to the requested program scene. A previously added manual
/// capture of this window is the user's own item; do not take it over.
async fn find(c: &mut ObsConnection, scene: &str) -> Result<Option<Item>, ObsError> {
    let list = c
        .request(
            "GetSceneItemList",
            "核对场景来源",
            Some(json!({"sceneName":scene})),
        )
        .await?;
    let mut found = None;
    for row in list["sceneItems"]
        .as_array()
        .ok_or(ObsError::Protocol("场景来源"))?
    {
        let name = row["sourceName"]
            .as_str()
            .ok_or(ObsError::Protocol("场景来源名称"))?;
        let enabled = row["sceneItemEnabled"]
            .as_bool()
            .ok_or(ObsError::Protocol("场景来源可见性"))?;
        if name == OVERLAY_SOURCE_NAME && enabled && row["inputKind"] == "browser_source" {
            return Err(ObsError::BrowserVisible);
        }
        if name == NATIVE_OVERLAY_TITLE {
            if found.is_some() || row["inputKind"] != KIND {
                return Err(ObsError::CaptureConflict);
            }
            found = Some(Item {
                id: id(row)?,
                enabled,
            });
        } else if enabled
            && row["inputKind"] == KIND
            && let Some(other) = settings(c, name).await?
            && other["inputSettings"]["window"]
                .as_str()
                .and_then(|v| v.split_once(':'))
                .is_some_and(|(title, _)| title.eq_ignore_ascii_case(NATIVE_OVERLAY_TITLE))
        {
            return Err(ObsError::CaptureConflict);
        }
    }
    Ok(found)
}

async fn verify(c: &mut ObsConnection, target: &OverlayWindow) -> Result<(), ObsError> {
    let actual = settings(c, NATIVE_OVERLAY_TITLE)
        .await?
        .ok_or(ObsError::CaptureUnconfirmed)?;
    if !target.matches(&actual) {
        return Err(ObsError::CaptureConflict);
    }
    // Read the plugin's actual list. OBS can silently select BitBlt when
    // WGC is unavailable even if the stored method is 2.
    let methods = c
        .request(
            "GetInputPropertiesListPropertyItems",
            "确认窗口采集方式",
            Some(json!({"inputName":NATIVE_OVERLAY_TITLE,"propertyName":"method"})),
        )
        .await?;
    if !methods["propertyItems"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|m| m["itemValue"] == WGC && m["itemEnabled"] == true)
    }) {
        return Err(ObsError::CaptureUnsupported);
    }
    Ok(())
}

async fn install(
    c: &mut ObsConnection,
    target: &OverlayWindow,
    probe: &ObsProbe,
    current: &impl Fn() -> bool,
) -> Result<OverlaySourceOutcome, ObsError> {
    let (Some(width), Some(height)) = (probe.canvas_width, probe.canvas_height) else {
        return Err(ObsError::Protocol("画布大小"));
    };
    let scene = program(c).await?;
    let present = find(c, &scene).await?;
    let existing = settings(c, NATIVE_OVERLAY_TITLE).await?;
    if existing.as_ref().is_some_and(|v| !target.matches(v)) {
        return Err(ObsError::CaptureConflict);
    }
    let created = existing.is_none();
    let added_to_scene = present.is_none();
    // Create hidden. If the method is unsupported, a later verification
    // fails or the scene changes, do not expose an unverified source.
    let item =
        if let Some(item) = present {
            if created {
                return Err(ObsError::CaptureUnconfirmed);
            }
            item
        } else {
            ensure_current(c, &scene, current).await?;
            let value =
                if created {
                    c.request(
                        "CreateInput",
                        "添加透明窗来源",
                        Some(json!({
                            "sceneName":scene,"inputKind":KIND,"inputName":NATIVE_OVERLAY_TITLE,
                            "inputSettings":target.settings(),"sceneItemEnabled":false
                        })),
                    )
                    .await?
                } else {
                    c.request("CreateSceneItem","将透明窗加入场景",Some(json!({
                "sceneName":scene,"sourceName":NATIVE_OVERLAY_TITLE,"sceneItemEnabled":false
            }))).await?
                };
            Item {
                id: id(&value)?,
                enabled: false,
            }
        };
    verify(c, target).await?;
    if !item.enabled {
        let checked = find(c, &scene)
            .await?
            .filter(|i| i.id == item.id && !i.enabled)
            .ok_or(ObsError::CaptureUnconfirmed)?;
        let edge = width.max(height);
        if added_to_scene && edge > u64::from(NATIVE_OVERLAY_EDGE) {
            // The renderer limits its longest physical edge. Only adjust a
            // new item. A user's existing transform is always preserved.
            let scale = edge as f64 / f64::from(NATIVE_OVERLAY_EDGE);
            ensure_current(c, &scene, current).await?;
            c.request(
                "SetSceneItemTransform",
                "适配画布尺寸",
                Some(json!({
                    "sceneName":scene,"sceneItemId":checked.id,
                    "sceneItemTransform":{"scaleX":scale,"scaleY":scale}
                })),
            )
            .await?;
        }
        ensure_current(c, &scene, current).await?;
        c.request(
            "SetSceneItemEnabled",
            "显示透明窗",
            Some(json!({
                "sceneName":scene,"sceneItemId":checked.id,"sceneItemEnabled":true
            })),
        )
        .await?;
        if !find(c, &scene)
            .await?
            .is_some_and(|i| i.id == item.id && i.enabled)
        {
            return Err(ObsError::CaptureUnconfirmed);
        }
    }
    ensure_current(c, &scene, current).await?;
    Ok(OverlaySourceOutcome {
        created,
        updated: !item.enabled && !added_to_scene,
        refreshed: false,
        added_to_scene,
        found: true,
        scene,
        width,
        height,
    })
}

#[cfg(test)]
mod tests;
