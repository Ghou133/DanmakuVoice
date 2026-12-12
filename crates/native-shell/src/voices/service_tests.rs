use super::{Service, VoiceAction, VoicePanel};
use crate::fish_form::Form;
use danmakuvoice::{
    native_fish::{DISCOVERY_URL, Request},
    preview_presets::{LocalServiceAction, LocalServiceKind},
    preview_sounds::LakeAudition,
};
use eframe::egui::{self, Context, Event, Pos2, Ui, vec2};
use serde_json::json;

struct Frame<T> {
    action: Option<T>,
    labels: Vec<(String, Pos2)>,
    urls: Vec<String>,
}

fn frame<T>(
    ctx: &Context,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui) -> Option<T>,
) -> Frame<T> {
    let mut action = None;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(305., 550.))),
            events,
            ..Default::default()
        },
        |ui| {
            if let Some(a) = draw(ui) {
                action = Some(a);
            }
        },
    );
    output.textures_delta.clear();
    let labels = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => {
                Some((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
            }
            _ => None,
        })
        .collect();
    let urls = output
        .platform_output
        .commands
        .into_iter()
        .filter_map(|cmd| match cmd {
            egui::OutputCommand::OpenUrl(target) => Some(target.url),
            _ => None,
        })
        .collect();
    Frame {
        action,
        labels,
        urls,
    }
}

fn click<T>(ctx: &Context, label: &str, mut draw: impl FnMut(&mut Ui) -> Option<T>) -> Frame<T> {
    let idle = frame(ctx, vec![], &mut draw);
    assert!(idle.action.is_none() && idle.urls.is_empty());
    let pos = idle
        .labels
        .iter()
        .find(|(text, _)| text == label)
        .unwrap_or_else(|| panic!("Missing {label}: {:?}", idle.labels))
        .1;
    let mouse = |pressed| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let held = frame(ctx, mouse(true), &mut draw);
    assert!(held.action.is_none() && held.urls.is_empty());
    frame(ctx, mouse(false), draw)
}

#[test]
fn keyboard_selects_only_enabled_service_tabs() {
    for enabled in [true, false] {
        let ctx = Context::default();
        let panel = VoicePanel::default();
        let mut target = None;
        let draw = |ui: &mut Ui| {
            let (provider, changed) = panel.tabs(ui, true, enabled);
            changed.then_some(provider)
        };
        let idle = frame(&ctx, vec![], |ui| {
            target = Some(ui.id().with(("voice-tab", 2usize)));
            draw(ui)
        });
        assert!(idle.action.is_none());
        ctx.memory_mut(|m| m.request_focus(target.unwrap()));
        let enter = |pressed| Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let down = frame(&ctx, vec![enter(true)], draw).action;
        let up = frame(&ctx, vec![enter(false)], draw).action;
        assert_eq!(down.or(up), enabled.then_some(Service::Sovits));
    }
}

#[test]
fn fish_model_edits_clear_old_titles_and_only_explicit_actions_leave_the_form() {
    let ctx = Context::default();
    let mut form = Form {
        revision: 3,
        saved: true,
        ..Default::default()
    };
    let pressed = |form: &mut Form, label| {
        click(&ctx, label, |ui| {
            form.show(ui, Some("fish"), 3, false, true)
        })
    };
    let type_model = |form: &mut Form, value: &str| {
        let typed = frame(&ctx, vec![Event::Text(value.into())], |ui| {
            form.show(ui, Some("fish"), 3, false, true)
        });
        assert!(typed.urls.is_empty() && typed.action.is_none());
    };
    assert_eq!(
        pressed(&mut form, "Browse voices on Fish Audio").urls,
        [DISCOVERY_URL]
    );
    pressed(&mut form, "Model ID or URL");
    type_model(&mut form, "model-one");
    assert_eq!(form.model, "model-one");
    assert!(!form.saved);
    assert!(matches!(pressed(&mut form, "Look up model").action,
        Some(Request::Lookup(id, model)) if id == "fish" && model == "model-one"));
    form.settle(3, Some("Ocean".into()));
    assert_eq!(form.name, "Ocean");
    pressed(&mut form, "model-one");
    type_model(&mut form, "X");
    assert_ne!(form.model, "model-one");
    assert!(form.notice.is_empty() && form.name.is_empty() && !form.saved);
    assert!(pressed(&mut form, "Save voice").action.is_none());
    form.name = "Custom".into();
    assert!(matches!(
        pressed(&mut form, "Look up model").action,
        Some(Request::Lookup(..))
    ));
    form.settle(3, Some("Another voice".into()));
    assert_eq!(form.name, "Custom");
    assert!(matches!(pressed(&mut form, "Save voice").action,
        Some(Request::Save(id, model, name)) if id == "fish" && model == form.model && name == "Custom"));
}

#[test]
fn catalog_search_keeps_duplicate_names_bound_to_their_actual_ids() {
    let ctx = Context::default();
    let panel = VoicePanel::read(&json!({
        "connections":[{"id":"active","name":"Long name ".repeat(25),
            "settings":{"provider":"doubao","timeout_secs":15},"has_credential":true}],
        "presets":[{"id":"saved","provider":"doubao","voice_id":"one","connection_id":"active"}],
        "doubao_voices":[{"id":"one","name":"Same"},{"id":"two","name":"Same"},{"id":"three","name":"Very long ".repeat(30)}]
    })).unwrap();
    let draw = |ui: &mut Ui| panel.add(ui, true, true, 19, Service::Doubao);
    assert!(click(&ctx, "Added", draw).action.is_none());
    assert!(matches!(click(&ctx, "Preview · Same", draw).action,
        Some(VoiceAction::Audition(LakeAudition::Catalog {connection, voice}))
            if connection == "active" && voice == "one"));
    click(&ctx, "Search voices", draw);
    let empty = frame(&ctx, vec![Event::Text("absent".into())], draw);
    assert!(
        empty
            .labels
            .iter()
            .any(|(s, _)| s.starts_with("No matching voices"))
    );
    click(&ctx, "Clear", draw);
    frame(&ctx, vec![Event::Text("two".into())], draw);
    assert!(matches!(click(&ctx, "Preview · Same", draw).action,
        Some(VoiceAction::Audition(LakeAudition::Catalog {connection, voice}))
            if connection == "active" && voice == "two"));
    assert!(matches!(click(&ctx, "Add", draw).action,
        Some(VoiceAction::AddCatalog(19, connection, voice))
            if connection == "active" && voice == "two"));
}

#[test]
fn empty_service_choice_and_local_commands_do_not_start_audio() {
    let ctx = Context::default();
    assert!(matches!(
        click(&ctx, "Choose a service", |ui| super::inventory::empty(
            ui, true, true
        ))
        .action,
        Some(VoiceAction::Add)
    ));
    let panel = VoicePanel::read(&json!({
        "connections":[{"id":"local","name":"Studio ".repeat(48),
            "settings":{"provider":"gpt_sovits","timeout_secs":15}}],
        "presets":[], "local_services":{"gpt_sovits":{"state":"ready","owned":false}}
    }))
    .unwrap();
    let draw = |ui: &mut Ui| panel.add(ui, true, true, 11, Service::Sovits);
    assert!(matches!(
        click(&ctx, "Choose GPT-SoVITS folder", draw).action,
        Some(VoiceAction::ChooseDirectory(
            11,
            LocalServiceKind::GptSovits
        ))
    ));
    assert!(click(&ctx, "Stop", draw).action.is_none());
    assert!(matches!(click(&ctx, "Check", draw).action,
        Some(VoiceAction::Service(11, LocalServiceKind::GptSovits, id, LocalServiceAction::Check)) if id == "local"));
}
