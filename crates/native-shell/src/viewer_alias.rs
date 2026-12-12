//! Identity-scoped pronunciation drafts survive switching cards within a session.
use crate::bridge::View;
use danmakuvoice::preview_bindings::ViewerAliasEdit;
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
    sequence: u64,
    revision: u64,
    value: String,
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
        sequence: u64,
        uid: Option<u64>,
        name: &str,
    ) {
        self.observe(view);
        let viewer = Viewer::key(uid, name);
        self.visible = Some(viewer.clone());
        let saved = view.readings.viewer_alias(uid, name);
        let draft = self.drafts.iter_mut().find(|d| d.viewer == viewer);
        let base = draft.as_ref().map_or(saved, |d| d.value.as_str());
        let preedit = self.preedit.take().filter(|(n, _)| n == &viewer);
        let mut composing = preedit.is_some();
        let mut value = preedit.map_or_else(|| base.to_owned(), |(_, v)| v);
        let tr = |zh, en| if view.english { en } else { zh };
        let response = ui
            .horizontal(|ui| {
                ui.label(tr("读作", "Pronounce as"));
                ui.add(
                    egui::TextEdit::singleline(&mut value)
                        .id(egui::Id::new((&self.session, "viewer-alias", sequence)))
                        .hint_text(name)
                        .char_limit(40),
                )
            })
            .inner;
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
                d.value = value;
                d.due = now + 0.6;
                d.error = None;
            } else {
                self.drafts.push(Draft {
                    viewer: viewer.clone(),
                    sequence,
                    revision: view.revision,
                    value,
                    due: now + 0.6,
                    error: None,
                });
            }
        }
        if let Some(d) = self.drafts.iter_mut().find(|d| d.viewer == viewer) {
            let stale = d.revision != view.revision;
            if stale || d.error.is_some() {
                ui.label(if stale {
                    tr(
                        "读法已更新，请核对后重试。",
                        "Readings changed. Review before retrying.",
                    )
                } else {
                    d.error.as_deref().unwrap_or_default()
                });
                if stale {
                    ui.label(format!(
                        "{}{}",
                        tr("当前读法：", "Saved reading: "),
                        if saved.is_empty() { name } else { saved }
                    ));
                }
                if ui.button(tr("重试保存", "Retry save")).clicked() {
                    d.revision = view.revision;
                    d.error = None;
                    d.due = now;
                }
                if ui.button(tr("放弃草稿", "Discard draft")).clicked() {
                    self.drafts.retain(|d| d.viewer != viewer);
                }
            }
        }
    }

    pub fn has_drafts(&self) -> bool {
        !self.drafts.is_empty()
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

    pub fn flush(&mut self, ctx: &egui::Context, view: &View) -> Option<ViewerAliasEdit> {
        // Bypass only the debounce. Keep the session, revision and IME checks.
        self.expedite();
        self.due(ctx, view, true)
    }

    pub fn due(
        &mut self,
        ctx: &egui::Context,
        view: &View,
        ready: bool,
    ) -> Option<ViewerAliasEdit> {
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
                ctx.request_repaint_after(Duration::from_secs_f64(d.due - now));
                continue;
            }
            self.sent = Some(d.clone());
            return Some(ViewerAliasEdit {
                session: self.session.clone(),
                sequence: d.sequence,
                revision: d.revision,
                alias: d.value.clone(),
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
                self.drafts
                    .retain(|d| d.viewer != sent.viewer || d.value != sent.value);
                for d in &mut self.drafts {
                    if d.revision == sent.revision {
                        d.revision = revision;
                    }
                }
            }
            Err(error) => {
                if let Some(d) = self.drafts.iter_mut().find(|d| d.viewer == sent.viewer) {
                    d.error = Some(error);
                }
            }
        }
    }
}
