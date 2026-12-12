//! Text-only surface typography from lakeLettersHtml; image/emote runs must be
//! supplied by the validated desktop asset adapter, not fetched by this crate.
use regex::Regex;
use std::sync::LazyLock;
use unicode_segmentation::UnicodeSegmentation;
static CJK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{scx:Han}\p{scx:Hiragana}\p{scx:Katakana}\p{scx:Hangul}]")
        .expect("static Unicode expression")
});
static FULL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\u{2014}\u{2018}\u{2019}\u{201c}\u{201d}\u{2026}\u{3000}-\u{303f}\u{fe10}-\u{fe19}\u{fe30}-\u{fe6f}\u{ff01}-\u{ff60}\u{ffe0}-\u{ffe6}\u{20e3}\p{Extended_Pictographic}\p{Regional_Indicator}]").expect("static Unicode expression")
});
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionFormat {
    pub text: String,
    pub font_size: f32,
    pub line_height: f32,
}
// UAX #29 keeps connector punctuation with its word, including a run of underscores.
fn word_character(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '_' | '\u{203f}'..='\u{2040}' | '\u{2054}' | '\u{fe33}'..='\u{fe34}' | '\u{fe4d}'..='\u{fe4f}' | '\u{ff3f}')
}

/// No float thresholds. Keep whitespace + non-CJK words together, allocate
/// whole CJK grapheme opportunities, then split the nearest of two boundaries.
pub fn format_caption(text: &str, window_width: f32) -> CaptionFormat {
    // Each group ends at a UTF-8 byte boundary in the original caption.
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut total = 0usize;
    let weight = |g: &str| {
        if CJK.is_match(g) || FULL.is_match(g) {
            100
        } else {
            55
        }
    };
    // Never introduce a break before Chinese closing punctuation, after
    // an opening quote, or on either side of a name separator. Keep byte
    // offsets in the source so inline emotes and the PCM cursor still agree.
    let mut after_open = false;
    let mut joined = false;
    let mut add = |start: usize, part: &str, width: usize, spaces: bool| {
        total += width;
        let end = start + part.len();
        let closes = part.starts_with([
            '，', '。', '、', '！', '？', '：', '；', '”', '’', '）', '》', '〉', '】', '」', '』',
            '〕', '·',
        ]);
        if (spaces || closes || after_open)
            && let Some(group) = groups.last_mut()
        {
            group.0 = end;
            group.1 += width;
            joined |= !spaces;
        } else {
            groups.push((end, width));
        }
        if !spaces {
            after_open = part.ends_with(['“', '‘', '（', '《', '〈', '【', '「', '『', '〔', '·']);
        }
    };
    for (start, word) in text.split_word_bound_indices() {
        let spaces = start > 0 && word.chars().all(char::is_whitespace);
        if spaces || !CJK.is_match(word) && word.chars().any(word_character) {
            add(start, word, word.graphemes(true).map(weight).sum(), spaces);
        } else {
            for (index, g) in word.grapheme_indices(true) {
                add(start + index, g, weight(g), false);
            }
        }
    }
    let lines = if total <= 800 {
        1
    } else if total <= 1600 {
        2
    } else {
        3
    };
    let mut remaining = total;
    let mut target = total.div_ceil(lines * 100).max(1) * 100;
    let mut rendered = String::with_capacity(text.len() + 2);
    let mut line = 1;
    let mut len = 0usize;
    let mut start = 0;
    for (end, n) in groups {
        if line < lines
            && len > 0
            && len + n > target
            && (len + n).abs_diff(target) > len.abs_diff(target)
        {
            rendered.push('\n');
            remaining -= len;
            if joined {
                target = remaining.div_ceil(lines - line);
            }
            len = 0;
            line += 1;
        }
        rendered.push_str(&text[start..end]);
        start = end;
        len += n;
    }
    let scale = if window_width <= 780. {
        window_width / 1040.
    } else {
        1.
    };
    let (size, spacing) = if total <= 1600 {
        (48., 1.36)
    } else if total <= 2600 {
        (38., 1.38)
    } else {
        (30., 1.42)
    };
    CaptionFormat {
        text: rendered,
        font_size: size * scale,
        line_height: spacing * size * scale,
    }
}
/// Allocate a galley through egui's native font layout cache. Supply the actual
/// project bold family; a medium fallback cannot satisfy the original 700 weight.
pub fn layout_caption(
    p: &egui::Painter,
    text: &str,
    window_width: f32,
    caption_width: f32,
    bold: egui::FontFamily,
) -> std::sync::Arc<egui::Galley> {
    let style = format_caption(text, window_width);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = caption_width.max(1.);
    job.wrap.max_rows = 3;
    job.append(
        &style.text,
        0.,
        egui::TextFormat {
            font_id: egui::FontId::new(style.font_size, bold),
            // The three upstream WOFF2 filenames intentionally contain identical variable data.
            // Selecting the "Bold" family without wght still draws the default (thin) outlines.
            coords: egui::epaint::text::VariationCoords::new([("wght", 700.0)]),
            extra_letter_spacing: style.font_size * 0.03,
            line_height: Some(style.line_height),
            color: egui::Color32::WHITE,
            ..Default::default()
        },
    );
    p.layout_job(job)
}
/// Never animate a reading position using elapsed UI time or a stale job.
pub fn matched_progress(job: Option<u64>, clock: Option<(u64, u64, u64)>) -> Option<f32> {
    let (id, played_ms, queued_ms) = clock?;
    if Some(id) != job || queued_ms == 0 {
        return None;
    }
    Some((played_ms.min(queued_ms) as f64 / queued_ms as f64) as f32)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connector_words_and_leading_spaces_match_lake_letters() {
        assert_eq!(
            format_caption("hi ____________ hi", 1040.).text,
            "hi \n____________ hi"
        );
        assert_eq!(
            format_caption("hi ............ hi", 1040.).text,
            "hi ......\n...... hi"
        );
        assert_eq!(
            format_caption("          三个字", 1040.).text,
            "         \n 三个字"
        );
    }

    #[test]
    fn matches_source_thresholds_and_does_not_split_words() {
        assert_eq!(
            format_caption("湖湖湖湖湖湖湖湖", 1040.)
                .text
                .lines()
                .count(),
            1
        );
        let x = format_caption("湖湖湖湖湖湖湖湖湖", 1040.);
        assert_eq!(x.text, "湖湖湖湖湖\n湖湖湖湖");
        let x = format_caption("lake reflection tonight with music", 1040.);
        assert_eq!(
            x.text.replace('\n', ""),
            "lake reflection tonight with music"
        );
        assert!(x.text.contains("reflection"));
        assert_eq!(format_caption(&"湖".repeat(17), 1040.).font_size, 38.);
        assert_eq!(format_caption(&"湖".repeat(27), 780.).font_size, 22.5);
    }
    #[test]
    fn extended_clusters_and_punctuation_keep_width() {
        assert_eq!(
            format_caption(&"👩‍💻".repeat(9), 1040.)
                .text
                .replace('\n', ""),
            "👩‍💻".repeat(9)
        );
        assert_eq!(
            format_caption(&"…".repeat(9), 1040.).text.lines().count(),
            2
        );
    }
    #[test]
    fn chinese_breaks_keep_quotes_and_stops_with_their_words() {
        for text in [
            "春江潮水连海平，海上明月共潮生 · 12",
            "北辰问：“今晚有人吗？”",
            "云上有一轮（很亮的）月亮",
            "小兔子带来《月光曲》！",
            "春江潮水连海平，海上明月共潮生",
            "第一条👨‍👩‍👧‍👦弹幕，第二条　弹幕。",
        ] {
            for w in [780., 1040.] {
                let caption = format_caption(text, w);
                assert_eq!(caption.text.replace('\n', ""), text);
                let lines: Vec<_> = caption.text.lines().collect();
                assert!((2..=3).contains(&lines.len()));
                for line in lines {
                    let line = line.trim();
                    assert!(!line.is_empty());
                    assert!(
                        !line.starts_with([
                            '，', '、', '。', '：', '！', '？', '）', '》', '”', '·'
                        ]),
                        "{:?}",
                        caption.text
                    );
                    assert!(!line.ends_with(['（', '《', '“']), "{:?}", caption.text);
                }
            }
        }
    }

    #[test]
    fn only_matching_clock_with_queued_audio_highlights() {
        assert_eq!(matched_progress(Some(7), Some((8, 3, 10))), None);
        assert_eq!(matched_progress(Some(7), Some((7, 0, 0))), None);
        assert_eq!(matched_progress(Some(7), Some((7, 3, 10))), Some(0.3));
        assert_eq!(matched_progress(Some(7), Some((7, 12, 10))), Some(1.));
    }
}
