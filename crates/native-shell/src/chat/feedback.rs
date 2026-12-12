use super::*;
use crate::settings_ui::line;
use egui::{Color32, FontId, Rect, Sense, Stroke, vec2};

pub(super) fn brief<'a>(message: &'a str, detail: &str) -> std::borrow::Cow<'a, str> {
    if let Some((_, code)) = detail.rsplit_once("[DV-")
        && let Some(code) = code.strip_suffix(']')
        && (2..=8).contains(&code.len())
        && code.bytes().all(|c| c.is_ascii_alphanumeric())
    {
        return format!("{message}  [DV-{code}]").into();
    }
    message.into()
}

impl Composer {
    // The narrow waterline has 24 points below the text field. Never wrap a
    // diagnostic below the bottom edge. Preserve the complete message on
    // hover and for screen readers, and never repeat a send on refresh.
    pub(super) fn show_feedback(
        &self,
        ui: &mut Ui,
        field: Rect,
        view: &ChatView,
        english: bool,
        night: bool,
    ) {
        let tr = |zh, en| if english { en } else { zh };
        let count = self.draft.encode_utf16().count();
        let (text, ok, detail) = if self.sending {
            (tr("发送中…", "Sending…").into(), false, None)
        } else if !self.composing && count > view.message_limit {
            (
                tr(
                    "超过本房间字数限制，请缩短后再发",
                    "Over the room limit. Shorten the message.",
                )
                .into(),
                false,
                None,
            )
        } else if let Some(Ok(())) = &self.status {
            let result = if self.sticker_sent {
                tr("表情已发送", "Emoticon sent")
            } else {
                tr("已发送", "Sent")
            };
            (result.into(), true, None)
        } else if let Some(error) = self
            .status
            .as_ref()
            .and_then(|r| r.as_ref().err())
            .or(view.error.as_ref())
        {
            let summary = if error.contains("登录") || error.contains("过期") {
                tr("登录已失效，请检查账号", "Check your Bilibili sign-in")
            } else if self.refresh_error || self.status.is_none() {
                tr(
                    "表情加载失败，打开表情包可重试",
                    "Open emoticons to retry loading",
                )
            } else if error.contains("平台拦截") {
                tr("弹幕被平台拦截，未确认发送", "Blocked by the platform")
            } else if error.contains("直播间屏蔽") {
                tr("弹幕被直播间屏蔽，未确认发送", "Blocked by the room")
            } else {
                tr(
                    "发送未确认，请先核对直播间",
                    "Check the room before resending",
                )
            };
            (brief(summary, error), false, Some(error))
        } else {
            return;
        };
        let area =
            Rect::from_min_size(field.left_bottom() + vec2(0., 1.), vec2(field.width(), 21.));
        let r = ui.interact(area, ui.id().with("chat-feedback"), Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &*text));
        let p = ui.painter();
        if !night {
            let width = p
                .layout_no_wrap(text.to_string(), FontId::proportional(12.5), Color32::WHITE)
                .size()
                .x;
            let chip = Rect::from_min_size(
                area.min - vec2(5., 0.),
                vec2((width + 33.).min(area.width() + 5.), area.height()),
            );
            p.rect_filled(chip, 9., Color32::from_rgba_unmultiplied(28, 24, 56, 186));
        }
        let color = if ok {
            Color32::from_rgb(154, 229, 213)
        } else if self.sending {
            Color32::from_rgb(221, 211, 242)
        } else {
            Color32::from_rgb(255, 185, 199)
        };
        let at = area.left_center() + vec2(7., 0.);
        if ok {
            p.add(egui::Shape::line(
                vec![at + vec2(-4., 0.), at + vec2(-1., 3.), at + vec2(5., -3.)],
                Stroke::new(1.5, color),
            ));
        } else {
            p.circle_filled(at, 2.7, color);
        }
        line(
            p,
            at + vec2(12., 0.),
            area.width() - 21.,
            &text,
            FontId::proportional(12.5),
            color,
        );
        if let Some(detail) = detail {
            ui.ctx()
                .accesskit_node_builder(r.id, |node| node.set_description(detail.as_str()));
            r.on_hover_text(detail);
        }
    }
}
