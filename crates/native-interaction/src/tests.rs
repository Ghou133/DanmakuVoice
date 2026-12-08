use super::*;

fn fields(title: &str, area_id: u64) -> BroadcastFields {
    BroadcastFields {
        title: title.into(),
        area_id,
    }
}
fn composer(text: &str) -> Composer {
    let mut c = Composer::default();
    c.reset_context(Some(4));
    c.edit(text.into());
    c
}

#[test]
fn prefill_and_send_use_utf16_not_bytes_or_scalars() {
    for (limit, expected) in [(0, ""), (1, "中"), (2, "中"), (3, "中🦀"), (4, "中🦀英")] {
        assert_eq!(prefix_utf16("中🦀英", limit), expected);
    }
    let mut c = composer("  中🦀英 ");
    c.set_limit(3);
    assert!(matches!(c.submit(None, false), Err(Block::TooLong)));
    c.set_limit(4);
    let (t, a) = c.submit(None, false).unwrap();
    assert!(matches!(a, ChatAction::SendText(s) if s == "中🦀英"));
    assert_eq!(c.finish(&t, true), Completion::Applied);
    assert_eq!(c.draft(), "");
}
#[test]
fn ime_commit_and_keydown_do_not_send_twice() {
    let mut c = composer("早安");
    c.set_composing(true);
    assert!(matches!(c.submit(None, false), Err(Block::Composing)));
    c.set_composing(false);
    assert!(matches!(c.submit(None, true), Err(Block::Composing)));
    let (t, _) = c.submit(None, false).unwrap();
    assert!(matches!(c.submit(None, false), Err(Block::Busy)));
    assert_eq!(c.finish(&t, true), Completion::Applied);
    assert_eq!(c.finish(&t, true), Completion::Stale);
}
#[test]
fn late_text_reply_never_clears_new_draft_even_after_retyping_same_value() {
    let mut c = composer("旧");
    let (t, _) = c.submit(None, false).unwrap();
    c.edit("新".into());
    c.edit("旧".into());
    assert_eq!(c.finish(&t, true), Completion::AppliedWithNewDraft);
    assert_eq!(c.draft(), "旧");
}
#[test]
fn failures_and_emoticon_sends_retain_draft() {
    let mut c = composer("草稿");
    let (t, _) = c.submit(None, false).unwrap();
    assert_eq!(c.finish(&t, false), Completion::Failed);
    assert_eq!(c.draft(), "草稿");
    let (t, a) = c.submit(Some("account:12:6"), false).unwrap();
    assert!(matches!(a, ChatAction::SendEmoticon(s) if s == "account:12:6"));
    assert_eq!(c.finish(&t, true), Completion::Applied);
    assert_eq!(c.draft(), "草稿");
}
#[test]
fn switching_away_and_back_rejects_old_response() {
    let mut c = composer("同一句");
    let (old, _) = c.submit(None, false).unwrap();
    c.reset_context(None);
    c.set_limit(20); // metadata must not re-enable a logged-out composer
    assert!(matches!(c.submit(None, false), Err(Block::Unavailable)));
    c.reset_context(Some(4));
    c.edit("同一句".into());
    let (new, _) = c.submit(None, false).unwrap();
    assert_eq!(c.finish(&old, true), Completion::Stale);
    assert!(matches!(c.submit(None, false), Err(Block::Busy)));
    assert_eq!(c.draft(), "同一句");
    assert_eq!(c.finish(&new, true), Completion::Applied);
}
#[test]
fn unchanged_title_and_escape_are_not_writes() {
    let mut e = BroadcastEditor::new(fields("直播", 5));
    assert!(e.commit(false).unwrap().is_none());
    e.edit(fields("草稿", 6));
    e.set_composing(true);
    assert!(!e.escape(false));
    assert!(matches!(e.commit(false), Err(Block::Composing)));
    e.set_composing(false);
    assert!(e.escape(false));
    assert!(e.commit(false).unwrap().is_none());
}
#[test]
fn title_and_area_commit_atomically_and_failures_preserve_both() {
    let mut e = BroadcastEditor::new(fields("直播", 5));
    e.edit(fields(" 草稿 ", 8));
    let (t, f) = e.commit(false).unwrap().unwrap();
    assert_eq!((f.title.as_str(), f.area_id), ("草稿", 8));
    assert!(!e.escape(false));
    assert_eq!(e.finish(&t, false), Completion::Failed);
    assert_eq!((e.draft().title.as_str(), e.draft().area_id), (" 草稿 ", 8));
    let (t, _) = e.commit(false).unwrap().unwrap();
    e.edit(fields("继续编辑", 10));
    assert_eq!(e.finish(&t, true), Completion::AppliedWithNewDraft);
    assert_eq!(e.draft().title, "继续编辑");
    assert!(e.escape(false));
    assert_eq!((e.draft().title.as_str(), e.draft().area_id), ("草稿", 8));
}
#[test]
fn stale_or_other_editor_reply_does_not_apply() {
    let mut a = BroadcastEditor::new(fields("基准", 1));
    a.edit(fields("写入", 2));
    let (at, _) = a.commit(false).unwrap().unwrap();
    let mut b = BroadcastEditor::new(fields("基准", 1));
    b.edit(fields("写入", 2));
    let (bt, _) = b.commit(false).unwrap().unwrap();
    assert_eq!(b.finish(&at, true), Completion::Stale);
    assert_eq!(b.finish(&bt, true), Completion::Applied);
}
#[test]
fn title_validation_rejects_empty_control_invalid_area_and_too_long() {
    let mut e = BroadcastEditor::new(fields("old", 1));
    for (title, area, expected) in [
        (" ", 3, Block::Empty),
        ("a\nb", 4, Block::Invalid),
        ("live", 0, Block::Invalid),
    ] {
        e.edit(fields(title, area));
        assert!(matches!(e.commit(false), Err(reason) if reason == expected));
    }
    e.edit(fields(&"🦀".repeat(21), 5));
    assert!(matches!(e.commit(false), Err(Block::TooLong)));
    e.edit(fields(&"🦀".repeat(20), 5));
    assert!(e.commit(false).unwrap().is_some());
}

#[test]
fn invalid_controls_and_tokens_do_not_take_a_pending_slot_or_clear_draft() {
    let mut c = composer("中\n文");
    c.set_limit(128);
    assert!(matches!(c.submit(None, false), Err(Block::Invalid)));
    assert_eq!(c.draft(), "中\n文");
    c.edit("草稿".into());
    for token in ["x\ty".into(), "界".repeat(86)] {
        assert!(matches!(c.submit(Some(&token), false), Err(Block::Invalid)));
        assert_eq!(c.draft(), "草稿");
    }
    let (ticket, _) = c.submit(Some(&"a".repeat(256)), false).unwrap();
    assert_eq!(c.finish(&ticket, true), Completion::Applied);
    assert_eq!(c.draft(), "草稿");
}
