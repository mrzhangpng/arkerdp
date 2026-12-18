use crate::theme::{self, UiFont as _};
use gpui::{Div, ElementId, Stateful, div, prelude::*, px};
use rdp_core::LatencyState;

pub fn hairline_h() -> Div {
    div().w_full().h(px(1.)).bg(theme::line())
}

pub fn hairline_v() -> Div {
    div().h_full().w(px(1.)).bg(theme::line())
}

pub fn button_primary(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .ui_font()
        .h(theme::h_ctl())
        .px(theme::s_12())
        .rounded(theme::r_8())
        .bg(theme::signal())
        .text_color(theme::on_signal())
        .text_size(theme::fs_13())
        .font_weight(theme::FW_STRONG)
        .flex()
        .items_center()
        .justify_center()
        .gap(theme::s_6())
        .cursor_pointer()
        .hover(|s| s.bg(theme::accent_hover()))
        .active(|s| s.bg(theme::accent_pressed()))
        .child(label)
}

pub fn button_secondary(
    id: impl Into<ElementId>,
    label: impl Into<gpui::SharedString>,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .ui_font()
        .h(theme::h_ctl())
        .px(theme::s_12())
        .rounded(theme::r_8())
        .bg(theme::card())
        .border_1()
        .border_color(theme::line_strong())
        .text_color(theme::text())
        .text_size(theme::fs_13())
        .flex()
        .items_center()
        .justify_center()
        .gap(theme::s_6())
        .cursor_pointer()
        .hover(|s| s.bg(theme::wash()))
        .active(|s| s.bg(theme::wash_strong()))
        .child(label)
}

pub fn button_ghost(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .ui_font()
        .h(theme::h_ctl_sm())
        .px(theme::s_8())
        .rounded(theme::r_8())
        .text_color(theme::text_muted())
        .text_size(theme::fs_13())
        .flex()
        .items_center()
        .justify_center()
        .gap(theme::s_6())
        .cursor_pointer()
        .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
        .active(|s| s.bg(theme::wash_strong()))
        .child(label)
}

pub fn button_danger(id: impl Into<ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .ui_font()
        .h(theme::h_ctl_sm())
        .px(theme::s_12())
        .rounded(theme::r_8())
        .bg(theme::danger_surface())
        .border_1()
        .border_color(theme::danger())
        .text_color(theme::danger())
        .text_size(theme::fs_13())
        .font_weight(theme::FW_STRONG)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(theme::wash_strong()))
        .child(label)
}

pub fn keycap(label: impl Into<gpui::SharedString>) -> Div {
    div()
        .ui_font()
        .px(theme::s_6())
        .py(px(1.))
        .rounded(theme::r_4())
        .bg(theme::wash())
        .border_1()
        .border_color(theme::line())
        .text_size(theme::fs_11())
        .text_color(theme::text_subtle())
        .child(label.into())
}

pub fn tag_chip(label: impl Into<gpui::SharedString>) -> Div {
    div()
        .ui_font()
        .px(theme::s_6())
        .py(px(1.))
        .rounded(theme::r_4())
        .bg(theme::wash())
        .text_size(theme::fs_11())
        .text_color(theme::text_muted())
        .child(label.into())
}

pub fn latency_pill(state: LatencyState) -> Div {
    let (dot_color, text_color, bg_color, label) = match state {
        LatencyState::Online(ms) => (
            theme::synced(),
            theme::synced(),
            theme::synced_wash(),
            format!("{ms} ms"),
        ),
        LatencyState::Checking => (
            theme::signal(),
            theme::text_muted(),
            theme::wash(),
            "探测中".to_owned(),
        ),
        LatencyState::Offline => (
            theme::danger(),
            theme::danger(),
            theme::danger_surface(),
            "离线".to_owned(),
        ),
        LatencyState::Unknown => (
            theme::text_subtle(),
            theme::text_subtle(),
            theme::wash(),
            "未测".to_owned(),
        ),
    };

    div()
        .ui_font()
        .px(theme::s_6())
        .py(px(2.))
        .rounded(theme::R_FULL)
        .bg(bg_color)
        .flex()
        .items_center()
        .gap(theme::s_4())
        .child(div().size(px(6.)).rounded(theme::R_FULL).bg(dot_color))
        .child(
            div()
                .font_family(theme::mono_font())
                .text_size(theme::fs_11())
                .text_color(text_color)
                .child(label),
        )
}

pub fn section_card() -> Div {
    div()
        .rounded(theme::r_8())
        .bg(theme::card())
        .border_1()
        .border_color(theme::line())
        .p(theme::s_12())
}

pub fn toggle_pill(id: impl Into<ElementId>, checked: bool) -> Stateful<Div> {
    let track_bg = if checked {
        theme::signal()
    } else {
        theme::wash_strong()
    };
    let thumb_bg = if checked {
        theme::on_signal()
    } else {
        theme::text_muted()
    };

    div()
        .id(id)
        .w(px(34.))
        .h(px(18.))
        .rounded(theme::R_FULL)
        .bg(track_bg)
        .border_1()
        .border_color(if checked {
            theme::signal()
        } else {
            theme::line_strong()
        })
        .px(px(2.))
        .flex()
        .items_center()
        .justify_end_if(checked)
        .cursor_pointer()
        .child(div().size(px(12.)).rounded(theme::R_FULL).bg(thumb_bg))
}

trait JustifyExt: Sized {
    fn justify_end_if(self, cond: bool) -> Self;
}

impl JustifyExt for Stateful<Div> {
    fn justify_end_if(self, cond: bool) -> Self {
        if cond {
            self.justify_end()
        } else {
            self.justify_start()
        }
    }
}
