use super::*;
use egui::{Event, ImeEvent, Key, Modifiers};

#[test]
fn locale_draft_roundtrip() {
    let ctx = egui::Context::default();
    let mut composer = chat::Composer::default();
    let view = chat::ChatView::read(serde_json::json!({
        "scope":{"uid":1,"selected_room":2,"account_epoch":0,"chat_epoch":0},
        "account_id":1,"room_id":2,"message_limit":20,"emoticons":[],"warnings":[]
    }))
    .unwrap()
    .unwrap();
    let mut frame = |english, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                let mut lake = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("account-chat")
                        .max_rect(Rect::from_min_size(egui::pos2(85., 626.), vec2(615., 48.))),
                );
                assert!(
                    composer
                        .show(&mut lake, &view, english, true, false, false)
                        .is_none()
                );
            },
        );
        output.textures_delta.clear();
        composer.draft().to_owned()
    };
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let pos = egui::pos2(100., 636.);
    frame(false, vec![]);
    for pressed in [true, false] {
        frame(
            false,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
    let field = ctx
        .memory(|memory| memory.focused())
        .expect("lake editor focus");
    frame(false, vec![Event::Text("湖🙂岸".into())]);
    frame(false, vec![key(Key::ArrowLeft, Modifiers::SHIFT)]);
    let selection = || {
        egui::TextEdit::load_state(&ctx, field)
            .unwrap()
            .cursor
            .char_range()
            .unwrap()
    };
    let before = selection();
    assert_eq!(before.as_sorted_char_range(), 2usize.into()..3usize.into());
    assert_eq!(frame(true, vec![]), "湖🙂岸");
    assert_eq!(ctx.memory(|memory| memory.focused()), Some(field));
    assert_eq!(selection(), before);
    frame(
        true,
        vec![Event::Ime(ImeEvent::Preedit {
            text: "xing".into(),
            active_range_chars: None,
        })],
    );
    assert_eq!(frame(false, vec![]), "湖🙂xing");
    assert_eq!(ctx.memory(|memory| memory.focused()), Some(field));
    assert_eq!(
        frame(
            false,
            vec![
                Event::Ime(ImeEvent::Commit("星".into())),
                key(Key::Enter, Modifiers::NONE)
            ]
        ),
        "湖🙂星"
    );
    for current_english in [false, true] {
        let mut button = egui::Pos2::ZERO;
        let mut selected = None;
        for pressed in [None, Some(true), Some(false)] {
            let events = pressed.map_or_else(Vec::new, |pressed| {
                vec![
                    Event::PointerMoved(button),
                    Event::PointerButton {
                        pos: button,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]
            });
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    if let Some(action) =
                        settings::language_choices(ui, current_english, |id, resp| {
                            if id == if current_english { "zh" } else { "en" } {
                                button = resp.rect.center();
                            }
                        })
                    {
                        assert!(selected.replace(action).is_none());
                    }
                },
            );
            output.textures_delta.clear();
        }
        let Some(danmakuvoice::PreviewAction::Language(language)) = selected else {
            panic!("language click produced no language action");
        };
        let english = language == danmakuvoice::LanguagePreference::English;
        assert_ne!(english, current_english);
        assert_eq!(frame(english, vec![]), "湖🙂星");
        assert_ne!(ctx.memory(|memory| memory.focused()), Some(field));
    }
}
