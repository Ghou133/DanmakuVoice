//! Native input reducers. These do not do I/O, authenticate, insert a feed item,
//! or optimistically change backend state. Keep one instance per open editor.
//! Invalidate on logout, account/room/generation change, offline or editor close.
//! Bind IME preedit to the widget only; feed committed edits to `edit`.

use std::sync::Arc;

/// Unforgeable in-process identity, safe to carry through an async request.
/// Distinct editor instances and A → B → A context changes never reuse it.
#[derive(Clone)]
pub struct Ticket(Arc<()>);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Completion {
    Stale,
    Failed,
    Applied,
    AppliedWithNewDraft,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Unavailable,
    Composing,
    Busy,
    Empty,
    TooLong,
    Invalid,
}

/// Truncate a UI prefill, not a submitted message. Never split a scalar in half.
pub fn prefix_utf16(value: &str, mut units: usize) -> &str {
    for (i, c) in value.char_indices() {
        let Some(rest) = units.checked_sub(c.len_utf16()) else {
            return &value[..i];
        };
        units = rest;
    }
    value
}

#[derive(Default)]
struct Pending {
    ticket: Option<Ticket>,
    edited: bool,
}
impl Pending {
    fn begin(&mut self) -> Ticket {
        let ticket = Ticket(Arc::new(()));
        self.ticket = Some(ticket.clone());
        self.edited = false;
        ticket
    }
    fn finish(&mut self, ticket: &Ticket, success: bool) -> Completion {
        if !self
            .ticket
            .as_ref()
            .is_some_and(|x| Arc::ptr_eq(&x.0, &ticket.0))
        {
            return Completion::Stale;
        }
        self.ticket = None;
        if !success {
            Completion::Failed
        } else if self.edited {
            Completion::AppliedWithNewDraft
        } else {
            Completion::Applied
        }
    }
}

/// Only the backend resolves/verifies the destination (the account's own room).
/// Do not add a target-room argument based on the watched room.
pub enum ChatAction {
    SendText(String),
    SendEmoticon(String),
}

#[derive(Default)]
pub struct Composer {
    draft: String,
    limit: Option<usize>,
    composing: bool,
    pending: Pending,
    sent_text: bool,
}
impl Composer {
    /// Call on *every* identity, watched-room or authentication-generation change.
    /// None disables sending. The backend can supply the default (20 UTF-16
    /// units) before the actual own-room limit has loaded.
    pub fn reset_context(&mut self, limit: Option<usize>) {
        *self = Self {
            limit,
            ..Self::default()
        };
    }
    /// Metadata updates do not discard a draft or cancel a pending send.
    pub fn set_limit(&mut self, limit: usize) {
        if self.limit.is_some() {
            self.limit = Some(limit);
        }
    }
    pub fn set_composing(&mut self, value: bool) {
        self.composing = value;
    }
    pub fn draft(&self) -> &str {
        &self.draft
    }
    pub fn edit(&mut self, value: String) {
        if self.draft != value {
            self.draft = value;
            self.pending.edited = true;
        }
    }
    /// Call only on explicit submit or explicit pack-item selection. A platform
    /// key event consumed by IME must never become submit, even if preedit just ended.
    pub fn submit(
        &mut self,
        emoticon: Option<&str>,
        ime_consumed: bool,
    ) -> Result<(Ticket, ChatAction), Block> {
        let limit = self.limit.ok_or(Block::Unavailable)?;
        if self.composing || ime_consumed {
            return Err(Block::Composing);
        }
        if self.pending.ticket.is_some() {
            return Err(Block::Busy);
        }
        let action = match emoticon {
            Some("") => return Err(Block::Empty),
            Some(id) if id.len() > 256 || id.chars().any(char::is_control) => {
                return Err(Block::Invalid);
            }
            Some(id) => ChatAction::SendEmoticon(id.to_owned()),
            None => {
                let text = self.draft.trim();
                if text.is_empty() {
                    return Err(Block::Empty);
                }
                if text.chars().any(char::is_control) {
                    return Err(Block::Invalid);
                }
                if text.encode_utf16().count() > limit {
                    return Err(Block::TooLong);
                }
                ChatAction::SendText(text.to_owned())
            }
        };
        self.sent_text = matches!(action, ChatAction::SendText(_));
        Ok((self.pending.begin(), action))
    }
    pub fn finish(&mut self, ticket: &Ticket, success: bool) -> Completion {
        let outcome = self.pending.finish(ticket, success);
        if outcome == Completion::Applied && self.sent_text {
            self.draft.clear();
        }
        outcome
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct BroadcastFields {
    pub title: String,
    pub area_id: u64,
}

/// Native inline editor for the broadcast title AND verified subcategory.
/// This reducer does not validate whether a selected subcategory is available
/// to this account: use the backend's current list and authoritative dispatch.
pub struct BroadcastEditor {
    saved: BroadcastFields,
    draft: BroadcastFields,
    submitted: Option<BroadcastFields>,
    composing: bool,
    pending: Pending,
}
impl BroadcastEditor {
    pub fn new(saved: BroadcastFields) -> Self {
        Self {
            draft: saved.clone(),
            saved,
            submitted: None,
            composing: false,
            pending: Pending::default(),
        }
    }
    pub fn draft(&self) -> &BroadcastFields {
        &self.draft
    }
    pub fn edit(&mut self, value: BroadcastFields) {
        if self.draft != value {
            self.draft = value;
            self.pending.edited = true;
        }
    }
    pub fn set_composing(&mut self, value: bool) {
        self.composing = value;
    }
    /// Drop this instance on scope changes. Escape discards an unsent draft;
    /// once dispatched, a write cannot be canceled or falsely reported undone.
    pub fn escape(&mut self, ime_consumed: bool) -> bool {
        if self.composing || ime_consumed || self.pending.ticket.is_some() {
            return false;
        }
        self.draft = self.saved.clone();
        true
    }
    /// Enter/explicit apply. Never infer a write from focus loss alone unless
    /// the product's entry point actually commits on blur. None means unchanged.
    pub fn commit(
        &mut self,
        ime_consumed: bool,
    ) -> Result<Option<(Ticket, BroadcastFields)>, Block> {
        if self.composing || ime_consumed {
            return Err(Block::Composing);
        }
        if self.pending.ticket.is_some() {
            return Err(Block::Busy);
        }
        let title = self.draft.title.trim();
        if title.is_empty() {
            return Err(Block::Empty);
        }
        // The baseline title input has HTML maxlength=40 (UTF-16 units).
        // Backend scalar-length validation remains independent.
        if title.encode_utf16().count() > 40 {
            return Err(Block::TooLong);
        }
        if self.draft.area_id == 0 || title.chars().any(char::is_control) {
            return Err(Block::Invalid);
        }
        let fields = BroadcastFields {
            title: title.to_owned(),
            area_id: self.draft.area_id,
        };
        if fields == self.saved {
            return Ok(None);
        }
        self.submitted = Some(fields.clone());
        Ok(Some((self.pending.begin(), fields)))
    }
    pub fn finish(&mut self, ticket: &Ticket, success: bool) -> Completion {
        let outcome = self.pending.finish(ticket, success);
        if outcome == Completion::Stale {
            return outcome;
        }
        if let Some(fields) = self.submitted.take()
            && matches!(
                outcome,
                Completion::Applied | Completion::AppliedWithNewDraft
            )
        {
            self.saved = fields;
            if outcome == Completion::Applied {
                self.draft = self.saved.clone();
            }
        }
        outcome
    }
}

#[cfg(test)]
mod tests;
