pub(crate) fn resolve(
    review: &mut Option<u64>,
    current: u64,
    cancelled: bool,
    confirm: impl FnOnce() -> bool,
) -> Option<u64> {
    let revision = (*review)?;
    if cancelled || current != revision {
        *review = None;
        return None;
    }
    if confirm() { review.take() } else { None }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cancellation_and_expiry_never_reach_confirmation() {
        for (current, cancelled) in [(7, true), (8, false)] {
            let mut review = Some(7);
            assert_eq!(
                super::resolve(&mut review, current, cancelled, || panic!()),
                None
            );
            assert_eq!(review, None);
        }
    }
}
