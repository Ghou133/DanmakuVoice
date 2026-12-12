//! Identity-scoped pronunciation drafts survive switching cards within a session.
use crate::bridge::View;
use danmakuvoice::ViewerOrigin;
use danmakuvoice::preview_bindings::{ViewerCardEdit, ViewerVoiceChange, ViewerVoiceEdit};
use eframe::egui;
use std::time::Duration;

#[derive(Clone, PartialEq, Eq)]
enum Viewer {
    Id(u64),
    Name(String),
}

impl Viewer {
    fn key(uid: Option<u64>, name: &str) -> Self {
        uid.filter(|id| *id > 0)
            .map_or_else(|| Self::Name(name.into()), Self::Id)
    }
}

#[derive(Clone)]
struct Draft {
    viewer: Viewer,
    origin: ViewerOrigin,
    revision: u64,
    value: Option<String>,
    voice: ViewerVoiceChange,
    due: f64,
    error: Option<String>,
}

#[derive(Default)]
pub struct Editor {
    session: String,
    drafts: Vec<Draft>,
    sent: Option<Draft>,
    preedit: Option<(Viewer, String)>,
    visible: Option<Viewer>,
}

impl Editor {
    fn observe(&mut self, view: &View) {
        if self.session != view.history.session() {
            *self = Self {
                session: view.history.session().into(),
                ..Default::default()
            };
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &View,
        origin: ViewerOrigin,
        uid: Option<u64>,
        name: &str,
    ) {
        self.observe(view);
        let viewer = Viewer::key(uid, name);
        self.visible = Some(viewer.clone());
        let saved = view.readings.viewer_alias(uid, name);
        let draft = self.drafts.iter_mut().find(|d| d.viewer == viewer);
        let base = draft
            .as_ref()
            .and_then(|d| d.value.as_deref())
            .unwrap_or(saved);
        let preedit = self.preedit.take().filter(|(n, _)| n == &viewer);
        let mut composing = preedit.is_some();
        let mut value = preedit.map_or_else(|| base.to_owned(), |(_, v)| v);
        let tr = |zh, en| if view.english { en } else { zh };
        let ink = crate::settings_ui::Ink::new(ui);
        let (status, color) = if self.sent.as_ref().is_some_and(|d| d.viewer == viewer) {
            (tr("保存中…", "Saving…"), ink.accent)
        } else if draft
            .as_ref()
            .is_some_and(|d| d.error.is_some() || d.revision != view.revision)
        {
            (tr("未保存", "Not saved"), ink.rose)
        } else if draft.is_some() {
            (tr("等待保存", "Pending"), ink.accent)
        } else if !saved.is_empty() {
            (tr("已保存", "Saved"), ink.live)
        } else {
            (tr("停笔后自动保存", "Auto-saves"), ink.secondary)
        };
        let label = tr("读作", "Pronounce as");
        crate::viewer_sheet::heading(ui, label, status, color);
        let response = ui.add_enabled(
            !name.trim().is_empty(),
            crate::pacing::text(
                egui::TextEdit::singleline(&mut value)
                    .id(egui::Id::new((&self.session, "viewer-alias", origin)))
                    .desired_width(ui.available_width())
                    .margin(egui::Margin::symmetric(11, 8))
                    .hint_text(name)
                    .char_limit(40),
            ),
        );
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label(label);
            node.set_description(status);
        });
        let ime = crate::rule_toggles::ime_state(ui, &response, &mut composing);
        if composing {
            if response.has_focus() {
                self.preedit = Some((viewer, value));
            }
            return;
        }
        // JS maxlength counts UTF-16 units. Keep the final scalar intact.
        let mut units = 0;
        if let Some((end, _)) = value.char_indices().find(|(_, ch)| {
            units += ch.len_utf16();
            units > 40
        }) {
            value.truncate(end);
        }
        let now = ui.input(|i| i.time);
        if (response.changed() || ime) && value != base {
            if let Some(d) = draft {
                // An old selection cannot authorize a new save. Rebind only
                // when the viewer explicitly edits or retries on the new card.
                d.origin = origin;
                d.value = Some(value);
                d.due = now + 0.6;
                d.error = None;
            } else {
                self.drafts.push(Draft {
                    viewer: viewer.clone(),
                    origin,
                    revision: view.revision,
                    value: Some(value),
                    voice: ViewerVoiceChange::Keep,
                    due: now + 0.6,
                    error: None,
                });
            }
        }
        if let Some(d) = self.drafts.iter_mut().find(|d| d.viewer == viewer) {
            let stale = d.revision != view.revision;
            if stale || d.error.is_some() {
                ui.colored_label(
                    ink.rose,
                    if stale {
                        tr(
                            "读法已更新，请核对后重试。",
                            "Readings changed. Review before retrying.",
                        )
                    } else {
                        d.error.as_deref().unwrap_or_default()
                    },
                );
                if stale {
                    ui.label(format!(
                        "{}{}",
                        tr("当前读法：", "Saved reading: "),
                        if saved.is_empty() { name } else { saved }
                    ));
                }
                let discard = ui
                    .horizontal_wrapped(|ui| {
                        if ui.add(ink.primary(tr("重试保存", "Retry save"))).clicked() {
                            d.revision = view.revision;
                            d.origin = origin;
                            d.error = None;
                            d.due = now;
                        }
                        ui.button(tr("放弃草稿", "Discard draft")).clicked()
                    })
                    .inner;
                if discard {
                    self.drafts.retain(|d| d.viewer != viewer);
                }
            }
        }
    }

    pub fn pending_voice(&self, uid: Option<u64>, name: &str) -> Option<Option<&str>> {
        let viewer = Viewer::key(uid, name);
        self.drafts
            .iter()
            .find(|d| d.viewer == viewer)?
            .voice
            .selected()
    }

    /// A click shortly after typing must not move the revision under the
    /// debounce. Send both edits in the next single card request.
    pub fn choose_voice(&mut self, uid: Option<u64>, name: &str, edit: ViewerVoiceEdit) {
        if self.session != edit.session {
            return;
        }
        let viewer = Viewer::key(uid, name);
        let voice = ViewerCardEdit::from(edit);
        if let Some(d) = self.drafts.iter_mut().find(|d| d.viewer == viewer) {
            d.origin = voice.origin;
            d.voice = voice.voice;
            d.due = 0.;
        } else {
            self.drafts.push(Draft {
                viewer,
                origin: voice.origin,
                revision: voice.revision,
                value: None,
                voice: voice.voice,
                due: 0.,
                error: None,
            });
        }
    }

    pub fn retire_target(&mut self, target: danmakuvoice::AudienceTarget, english: bool) {
        for draft in &mut self.drafts {
            if draft.origin == ViewerOrigin::Audience(target) {
                draft.error = Some(if english {
                    "Audience changed. Reopen this viewer and review your draft.".into()
                } else {
                    "观众榜已更新，请重新打开这位观众的卡片核对草稿。".into()
                });
            }
        }
        self.preedit = None;
    }

    pub fn has_drafts(&self) -> bool {
        !self.drafts.is_empty()
    }

    pub fn has_voice_drafts(&self) -> bool {
        self.drafts
            .iter()
            .any(|d| d.voice != ViewerVoiceChange::Keep)
    }

    pub fn action_ready(
        &mut self,
        uid: Option<u64>,
        name: &str,
        revision: u64,
    ) -> Result<bool, ()> {
        let viewer = Viewer::key(uid, name);
        if self
            .preedit
            .as_ref()
            .is_some_and(|(current, _)| current == &viewer)
        {
            return Err(());
        }
        if let Some(draft) = self.drafts.iter_mut().find(|draft| draft.viewer == viewer) {
            if draft.error.is_some() || draft.revision != revision {
                return Err(());
            }
            draft.due = 0.;
            return Ok(false);
        }
        Ok(true)
    }

    pub fn expedite(&mut self) {
        for draft in &mut self.drafts {
            draft.due = 0.;
        }
    }

    pub fn prepare_settings(
        &mut self,
        uid: Option<u64>,
        name: &str,
        revision: u64,
        retry: bool,
    ) -> bool {
        let viewer = Viewer::key(uid, name);
        if self
            .preedit
            .as_ref()
            .is_some_and(|(current, _)| current == &viewer)
        {
            return false;
        }
        if retry
            && let Some(draft) = self
                .drafts
                .iter_mut()
                .find(|d| d.viewer == viewer && d.revision == revision)
        {
            draft.error = None;
        }
        self.action_ready(uid, name, revision) != Ok(false)
    }

    pub fn flush(&mut self, ctx: &egui::Context, view: &View) -> Option<ViewerCardEdit> {
        // Bypass only the debounce. Keep the session, revision and IME checks.
        self.expedite();
        self.due(ctx, view, true)
    }

    pub fn due(&mut self, ctx: &egui::Context, view: &View, ready: bool) -> Option<ViewerCardEdit> {
        self.observe(view);
        let visible = self.visible.take();
        if self
            .preedit
            .as_ref()
            .is_some_and(|(n, _)| Some(n) != visible.as_ref())
        {
            self.preedit = None;
        }
        if !ready || self.sent.is_some() {
            return None;
        }
        let now = ctx.input(|i| i.time);
        for d in &self.drafts {
            if d.error.is_some()
                || d.revision != view.revision
                || self.preedit.as_ref().is_some_and(|(n, _)| n == &d.viewer)
            {
                continue;
            }
            if Some(&d.viewer) == visible.as_ref() && d.due > now {
                crate::pacing::deadline(ctx, Duration::from_secs_f64(d.due - now));
                continue;
            }
            self.sent = Some(d.clone());
            return Some(ViewerCardEdit {
                session: self.session.clone(),
                origin: d.origin,
                revision: d.revision,
                alias: d.value.clone(),
                voice: d.voice.clone(),
            });
        }
        None
    }

    pub fn settle(&mut self, result: Result<(), String>, revision: u64) {
        let Some(sent) = self.sent.take() else {
            return;
        };
        match result {
            Ok(()) => {
                self.drafts.retain_mut(|d| {
                    if d.revision == sent.revision {
                        d.revision = revision;
                    }
                    if d.viewer == sent.viewer && d.origin == sent.origin {
                        if d.value == sent.value {
                            d.value = None;
                        }
                        if d.voice == sent.voice {
                            d.voice = ViewerVoiceChange::Keep;
                        }
                    }
                    d.value.is_some() || d.voice != ViewerVoiceChange::Keep
                });
            }
            Err(error) => {
                if let Some(d) = self
                    .drafts
                    .iter_mut()
                    .find(|d| d.viewer == sent.viewer && d.origin == sent.origin)
                {
                    d.error = Some(error);
                }
            }
        }
    }
}
