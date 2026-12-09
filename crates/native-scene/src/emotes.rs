//! Match verified packet or catalog markers without interpreting arbitrary bracket text.
pub fn visit<'a, T>(
    mut body: &'a str,
    metadata: &[(&str, T)],
    mut emit: impl FnMut(&'a str, Option<&T>),
) {
    while !body.is_empty() {
        let next = metadata
            .iter()
            .take(32)
            .filter(|entry| !entry.0.is_empty())
            .filter_map(|entry| body.find(entry.0).map(|offset| (offset, entry)))
            .min_by_key(|(offset, entry)| (*offset, std::cmp::Reverse(entry.0.len())));
        let Some((offset, entry)) = next else {
            emit(body, None);
            return;
        };
        if offset > 0 {
            emit(&body[..offset], None);
        }
        let end = offset + entry.0.len();
        emit(&body[offset..end], Some(&entry.1));
        body = &body[end..];
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn longest_verified_marker_wins() {
        let mut parts = Vec::new();
        super::visit(
            "中文 hello [ab][ab] [unknown]",
            &[("[a", 1), ("[ab]", 2)],
            |part, image| parts.push((part, image.copied())),
        );
        assert_eq!(
            parts,
            [
                ("中文 hello ", None),
                ("[ab]", Some(2)),
                ("[ab]", Some(2)),
                (" [unknown]", None)
            ]
        );
    }
}
