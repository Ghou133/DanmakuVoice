use super::{ConsoleView, Value};
use serde::Deserialize;

/// The only observations we can display when a stream has ended. Older and
/// interrupted sessions can lack either the duration or the distinct speakers.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct LastSession {
    ended_observed_at: u64,
    seconds: Option<u64>,
    messages: u64,
    unique_viewers: Option<u64>,
}

impl LastSession {
    pub(super) fn read(value: &Value) -> Option<Self> {
        Self::deserialize(value)
            .ok()
            .filter(|s| s.ended_observed_at > 0)
    }
}

impl ConsoleView {
    pub(crate) fn auto_refresh_allowed(&self) -> bool {
        self.auto_refresh
    }

    pub(crate) fn is_live(&self) -> bool {
        self.live
    }

    pub(crate) fn on_air_label(
        &self,
        ctx: &eframe::egui::Context,
        visible: bool,
        reception: &str,
        english: bool,
    ) -> Option<String> {
        if !self.live || self.scope.room.is_none() || self.scope.selected != self.scope.room {
            return None;
        }
        let now = chrono::Utc::now();
        let clock = self.live_clock(now.timestamp().max(0) as u64)?;
        if visible {
            let ms = 1000 - now.timestamp_subsec_millis() as u64;
            crate::pacing::deadline(ctx, std::time::Duration::from_millis(ms));
        }
        let label = if english { "Live" } else { "直播中" };
        Some(format!("{reception}  ·  {label} {clock}"))
    }

    pub(crate) fn live_clock(&self, now: u64) -> Option<String> {
        let elapsed = now.checked_sub(self.live_since?)?;
        Some(format!(
            "{:02}:{:02}:{:02}",
            elapsed / 3600,
            elapsed / 60 % 60,
            elapsed % 60
        ))
    }

    pub(crate) fn last_session_lines(&self, english: bool) -> Option<[String; 2]> {
        let session = self.last_session.as_ref()?;
        let date = chrono::DateTime::from_timestamp(session.ended_observed_at.try_into().ok()?, 0)?
            .with_timezone(&chrono::Local);
        let heading = if english { "Last stream" } else { "上一场" };
        let mut first = format!("{heading} · {}", date.format("%m.%d"));
        if let Some(seconds) = session.seconds {
            let hours = seconds / 3600;
            let minutes = seconds / 60 % 60;
            let duration = match (english, hours, minutes) {
                (true, 0, 0) => format!("{seconds}s"),
                (false, 0, 0) => format!("{seconds} 秒"),
                (true, 0, _) => format!("{minutes}m"),
                (false, 0, _) => format!("{minutes} 分"),
                (true, _, _) => format!("{hours}h {minutes}m"),
                (false, _, _) => format!("{hours} 小时 {minutes} 分"),
            };
            first.push_str(" · ");
            first.push_str(&duration);
        }
        let messages = session.messages;
        let mut second = match (english, messages) {
            (true, 1) => "1 message".to_owned(),
            (true, _) => format!("{messages} messages"),
            (false, _) => format!("{messages} 句弹幕"),
        };
        if let Some(count) = session.unique_viewers.filter(|&n| n <= messages) {
            second.push_str(" · ");
            second.push_str(&match (english, count) {
                (true, 1) => "1 person chatted".to_owned(),
                (true, _) => format!("{count} people chatted"),
                (false, _) => format!("{count} 位朋友说过话"),
            });
        }
        Some([first, second])
    }
}
