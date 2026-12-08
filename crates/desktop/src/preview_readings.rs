//! Narrow, compare-and-set reading edits for OfflinePreview. No API accepts a
//! data directory, full rule payload, untrusted command name, or credentials.
use super::OfflinePreview;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadingGroup {
    Viewer,
    Word,
    Emote,
}
impl ReadingGroup {
    pub fn key(self) -> &'static str {
        match self {
            Self::Viewer => "user_words",
            Self::Word => "message_words",
            Self::Emote => "emote_words",
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadingPair {
    pub from: String,
    pub to: String,
}
#[derive(Clone, Debug)]
pub struct ReadingEdit {
    pub revision: u64,
    pub group: ReadingGroup,
    /// None inserts. A Some original must still have this exact reading.
    pub original: Option<ReadingPair>,
    /// None removes the named original. Blank entries are never new reads.
    pub replacement: Option<ReadingPair>,
}

impl OfflinePreview {
    pub async fn edit_reading(&self, edit: ReadingEdit) -> Result<Value, String> {
        let _serialize = self.changes.lock().await;
        let mut snapshot = self.app.snapshot()?;
        if snapshot["config_revision"].as_u64() != Some(edit.revision) {
            return Err("读法已更新，请核对当前内容后重试".into());
        }
        let mut rules = snapshot["rules"].take();
        let rows = rules[edit.group.key()]
            .as_array_mut()
            .ok_or("读法列表未就绪")?;
        let at = if let Some(old) = edit.original.as_ref() {
            Some(
                rows.iter()
                    .position(|r| {
                        r["from"].as_str() == Some(&old.from) && r["to"].as_str() == Some(&old.to)
                    })
                    .ok_or("这条读法已更改，请核对后重试")?,
            )
        } else {
            None
        };
        let replacement = match edit.replacement {
            None if at.is_none() => return Err("没有可删除的读法".into()),
            None => None,
            Some(pair) => {
                let from = pair.from.trim();
                let to = pair.to.trim();
                if from.is_empty() || to.is_empty() {
                    return Err("请填入原文和读法".into());
                }
                if edit.group != ReadingGroup::Word
                    && edit.original.as_ref().is_some_and(|old| old.from != from)
                {
                    return Err("已有观众或表情的原文不能改名".into());
                }
                Some((from.to_owned(), to.to_owned()))
            }
        };
        // Match the legacy drawer: a new row goes first, an edited row keeps
        // its position, and a collision replaces exactly the same source key.
        rows.retain(|row| {
            let key = row["from"].as_str();
            !edit
                .original
                .as_ref()
                .is_some_and(|old| key == Some(old.from.as_str()))
                && !replacement
                    .as_ref()
                    .is_some_and(|(from, _)| key == Some(from.as_str()))
        });
        if let Some((from, to)) = replacement {
            rows.insert(
                at.unwrap_or(0).min(rows.len()),
                json!({"from":from,"to":to}),
            );
        }
        self.app
            .dispatch("rules.save", json!({"rules":rules}))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair(from: &str, to: &str) -> ReadingPair {
        ReadingPair {
            from: from.into(),
            to: to.into(),
        }
    }
    fn edit(
        s: &Value,
        group: ReadingGroup,
        original: Option<ReadingPair>,
        replacement: Option<ReadingPair>,
    ) -> ReadingEdit {
        ReadingEdit {
            revision: s["config_revision"].as_u64().unwrap(),
            group,
            original,
            replacement,
        }
    }
    #[tokio::test]
    async fn edits_are_scoped_atomic_ordered_and_checked_by_existing_rules() {
        let c = OfflinePreview::open().unwrap();
        let initial = c.snapshot_since(None).unwrap();
        let v = c
            .edit_reading(edit(
                &initial,
                ReadingGroup::Word,
                None,
                Some(pair("弹幕", "读音一")),
            ))
            .await
            .unwrap();
        let z = c
            .edit_reading(edit(
                &v,
                ReadingGroup::Word,
                None,
                Some(pair("新", "读音二")),
            ))
            .await
            .unwrap();
        assert_eq!(z["rules"]["message_words"][0]["from"], "新");
        assert!(
            c.edit_reading(edit(
                &v,
                ReadingGroup::Word,
                Some(pair("弹幕", "读音一")),
                None
            ))
            .await
            .is_err()
        );
        let v = c
            .edit_reading(edit(
                &z,
                ReadingGroup::Word,
                Some(pair("弹幕", "读音一")),
                Some(pair("新", "合并读法")),
            ))
            .await
            .unwrap();
        assert_eq!(
            v["rules"]["message_words"],
            json!([{"from":"新","to":"合并读法"}])
        );
        assert_eq!(v["rules"]["templates"], initial["rules"]["templates"]);
        assert_eq!(v["rules"]["sounds"], initial["rules"]["sounds"]);
        let old = c.snapshot_since(None).unwrap();
        assert!(
            c.edit_reading(edit(
                &old,
                ReadingGroup::Word,
                None,
                Some(pair("超长", &"x".repeat(100_000)))
            ))
            .await
            .is_err()
        );
        let restored = c.snapshot_since(None).unwrap();
        assert_eq!(restored["rules"], old["rules"]);
        let gone = c
            .edit_reading(edit(
                &restored,
                ReadingGroup::Word,
                Some(pair("新", "合并读法")),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(gone["rules"]["message_words"], json!([]));
    }
    #[tokio::test]
    async fn removing_a_viewer_reading_does_not_remove_other_groups_or_bindings() {
        let c = OfflinePreview::open().unwrap();
        let first = c.snapshot_since(None).unwrap();
        let v = c
            .edit_reading(edit(
                &first,
                ReadingGroup::Viewer,
                None,
                Some(pair("虚构观众", "合成读法")),
            ))
            .await
            .unwrap();
        let v = c
            .edit_reading(edit(
                &v,
                ReadingGroup::Emote,
                None,
                Some(pair("[示例]", "虚构")),
            ))
            .await
            .unwrap();
        let v = c
            .edit_reading(edit(
                &v,
                ReadingGroup::Viewer,
                Some(pair("虚构观众", "合成读法")),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(v["rules"]["user_words"], json!([]));
        assert_eq!(v["rules"]["emote_words"][0]["to"], "虚构");
        assert_eq!(v["bindings"], first["bindings"]);
    }
    #[tokio::test]
    async fn rename_collision_before_original_uses_legacy_splice_index() {
        let c = OfflinePreview::open().unwrap();
        let mut s = c.snapshot_since(None).unwrap();
        for key in ["d", "c", "b", "a"] {
            s = c
                .edit_reading(edit(&s, ReadingGroup::Word, None, Some(pair(key, key))))
                .await
                .unwrap();
        }
        // JS: at=2; filter deletes a/c leaving [b,d]; splice(min(2,2),0,a).
        let s = c
            .edit_reading(edit(
                &s,
                ReadingGroup::Word,
                Some(pair("c", "c")),
                Some(pair("a", "renamed")),
            ))
            .await
            .unwrap();
        let rows = s["rules"]["message_words"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|r| r["from"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["b", "d", "a"]
        );
    }
}
