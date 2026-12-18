use gpui::{
    App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, Subscription, Window,
    div, prelude::*, px,
};
use rdp_core::{ConnectionProfile, HostStatus, LatencyState, StatusFilter, filter::matches_query};
use rdp_ui::components::{hairline_h, keycap, latency_pill};
use rdp_ui::theme::{self, UiFont as _};
use rdp_ui::{InputEvent, TextInput};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub enum PaletteCommand {
    ConnectEmbedded(String),
    ConnectExternal(String),
    NewConnection,
    ImportMru,
    Deduplicate,
    SetStatusFilter(StatusFilter),
    ProbeAll,
    ToggleSidebar,
    OpenSettings,
}

#[derive(Clone)]
struct PaletteRow {
    title: String,
    subtitle: String,
    badge: Option<LatencyState>,
    command: PaletteCommand,
}

pub struct CommandPalette {
    input: Entity<TextInput>,
    selected: usize,
    focus_handle: FocusHandle,
    _sub: Subscription,
}

impl Focusable for CommandPalette {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl CommandPalette {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new("搜索主机名、IP、用户名或输入命令...", cx));
        input.update(cx, |i, cx| i.focus(window, cx));

        let sub = cx.subscribe(&input, move |this, _, ev: &InputEvent, cx| {
            if *ev == InputEvent::Changed {
                this.selected = 0;
                cx.notify();
            }
        });

        Self {
            input,
            selected: 0,
            focus_handle: cx.focus_handle(),
            _sub: sub,
        }
    }

    pub fn move_selection(&mut self, delta: isize, total: usize, cx: &mut Context<Self>) {
        if total == 0 {
            self.selected = 0;
            return;
        }
        let next = (self.selected as isize + delta).rem_euclid(total as isize) as usize;
        self.selected = next;
        cx.notify();
    }

    fn build_rows(
        &self,
        profiles: &[ConnectionProfile],
        statuses: &HashMap<String, HostStatus>,
        cx: &gpui::App,
    ) -> Vec<PaletteRow> {
        let query = self.input.read(cx).text().trim().to_owned();
        let mut rows = Vec::new();

        for p in profiles.iter().filter(|p| matches_query(p, &query)) {
            let lat = statuses.get(&p.id).map(|s| s.latency);
            rows.push(PaletteRow {
                title: p.name.clone(),
                subtitle: if p.username.is_empty() {
                    p.target_address()
                } else {
                    format!("{}  ·  {}", p.target_address(), p.qualified_username())
                },
                badge: lat,
                command: PaletteCommand::ConnectEmbedded(p.id.clone()),
            });
            if rows.len() >= 12 {
                break;
            }
        }

        let actions = [
            ("新建远程桌面连接", "Ctrl+N", PaletteCommand::NewConnection),
            ("一键去重（清理重复主机）", "去重", PaletteCommand::Deduplicate),
            ("筛选：全部状态", "状态", PaletteCommand::SetStatusFilter(StatusFilter::All)),
            ("筛选：隐藏离线主机", "状态", PaletteCommand::SetStatusFilter(StatusFilter::HideOffline)),
            ("筛选：仅看在线主机", "状态", PaletteCommand::SetStatusFilter(StatusFilter::OnlineOnly)),
            ("筛选：仅看离线主机", "状态", PaletteCommand::SetStatusFilter(StatusFilter::OfflineOnly)),
            ("导入 Windows 最近 10 条历史记录", "注册表", PaletteCommand::ImportMru),
            ("检测全部主机在线状态", "F5", PaletteCommand::ProbeAll),
            ("折叠 / 展开左侧导航栏", "Ctrl+B", PaletteCommand::ToggleSidebar),
            ("打开设置与主题外观", "Ctrl+,", PaletteCommand::OpenSettings),
        ];

        let q_low = query.to_ascii_lowercase();
        for (title, sub, cmd) in actions {
            if q_low.is_empty()
                || title.to_ascii_lowercase().contains(&q_low)
                || sub.to_ascii_lowercase().contains(&q_low)
            {
                rows.push(PaletteRow {
                    title: title.to_owned(),
                    subtitle: sub.to_owned(),
                    badge: None,
                    command: cmd,
                });
            }
        }

        rows
    }

    pub fn render_palette(
        &mut self,
        profiles: &[ConnectionProfile],
        statuses: &HashMap<String, HostStatus>,
        on_pick: impl Fn(PaletteCommand, &mut Window, &mut gpui::App) + Clone + 'static,
        on_close: impl Fn(&mut Window, &mut gpui::App) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rows = self.build_rows(profiles, statuses, cx);
        let selected = self.selected.min(rows.len().saturating_sub(1));
        let commands: Vec<PaletteCommand> = rows.iter().map(|r| r.command.clone()).collect();

        let on_close_bg = on_close.clone();
        let on_close_key = on_close;
        let on_pick_key = on_pick.clone();

        div()
            .id("palette-scrim")
            .absolute()
            .inset_0()
            .bg(theme::veil())
            .pt(px(84.))
            .flex()
            .justify_center()
            .items_start()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                on_close_bg(window, cx);
            })
            .child(
                div()
                    .id("palette-box")
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        match ev.keystroke.key.as_str() {
                            "up" => {
                                this.move_selection(-1, commands.len(), cx);
                                cx.stop_propagation();
                            }
                            "down" => {
                                this.move_selection(1, commands.len(), cx);
                                cx.stop_propagation();
                            }
                            "enter" => {
                                if let Some(cmd) = commands.get(selected).cloned() {
                                    let final_cmd = match cmd {
                                        PaletteCommand::ConnectEmbedded(id)
                                            if ev.keystroke.modifiers.shift =>
                                        {
                                            PaletteCommand::ConnectExternal(id)
                                        }
                                        other => other,
                                    };
                                    on_pick_key(final_cmd, window, cx);
                                }
                                cx.stop_propagation();
                            }
                            "escape" => {
                                on_close_key(window, cx);
                                cx.stop_propagation();
                            }
                            _ => {}
                        }
                    }))
                    .ui_font()
                    .w(theme::dialog_w_wide())
                    .rounded(theme::r_12())
                    .bg(theme::overlay())
                    .border_1()
                    .border_color(theme::line_strong())
                    .shadow_lg()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .p(theme::s_12())
                            .flex()
                            .items_center()
                            .gap(theme::s_8())
                            .child(div().flex_1().child(self.input.clone()))
                            .child(keycap("Esc")),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .id("palette-list")
                            .max_h(px(380.))
                            .overflow_y_scroll()
                            .p(theme::s_6())
                            .flex()
                            .flex_col()
                            .gap(theme::s_2())
                            .when(rows.is_empty(), |el| {
                                el.child(
                                    div()
                                        .py(theme::s_24())
                                        .flex()
                                        .justify_center()
                                        .child(theme::type_caption(div()).child("没有匹配的主机或操作")),
                                )
                            })
                            .children(rows.into_iter().enumerate().map(|(ix, row)| {
                                let is_sel = ix == selected;
                                let cmd = row.command.clone();
                                let pick = on_pick.clone();
                                div()
                                    .id(("pal-row", ix))
                                    .h(px(40.))
                                    .px(theme::s_12())
                                    .rounded(theme::r_8())
                                    .bg(if is_sel {
                                        theme::list_selection()
                                    } else {
                                        gpui::Rgba::default()
                                    })
                                    .hover(|s| s.bg(theme::wash()))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .on_click(move |_, window, cx| {
                                        pick(cmd.clone(), window, cx);
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(theme::fs_13())
                                                    .font_weight(theme::FW_STRONG)
                                                    .text_color(theme::text())
                                                    .child(row.title),
                                            )
                                            .child(theme::type_mono(div()).child(row.subtitle)),
                                    )
                                    .when_some(row.badge, |el, lat| el.child(latency_pill(lat)))
                            })),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .px(theme::s_12())
                            .py(theme::s_8())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(theme::type_caption(div()).child("回车：内嵌标签页连接"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(theme::s_6())
                                    .child(keycap("↑↓"))
                                    .child(keycap("Enter")),
                            ),
                    ),
            )
    }
}
