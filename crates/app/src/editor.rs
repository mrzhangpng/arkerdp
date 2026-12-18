use gpui::{Context, Entity, FocusHandle, Focusable, MouseButton, Subscription, Window, div, prelude::*, px};
use rdp_core::{AppStore, ConnectionGroup, ConnectionProfile, DisplayMode, ResolutionPreset};
use rdp_ui::components::{button_primary, button_secondary, hairline_h, toggle_pill};
use rdp_ui::theme::{self, UiFont as _};
use rdp_ui::{InputEvent, TextInput};

pub enum EditorAction {
    Save {
        profile: ConnectionProfile,
        password_changed: bool,
        new_password: String,
    },
    Cancel,
}

pub struct ProfileEditor {
    editing_id: Option<String>,
    name_input: Entity<TextInput>,
    host_input: Entity<TextInput>,
    port_input: Entity<TextInput>,
    user_input: Entity<TextInput>,
    domain_input: Entity<TextInput>,
    pass_input: Entity<TextInput>,
    tags_input: Entity<TextInput>,
    gateway_input: Entity<TextInput>,
    notes_input: Entity<TextInput>,

    group_id: Option<String>,
    favorite: bool,
    display_mode: DisplayMode,
    resolution: ResolutionPreset,
    smart_sizing: bool,
    redirect_clipboard: bool,
    redirect_drives: bool,
    redirect_audio: bool,
    enable_nla: bool,
    password_touched: bool,
    existing_has_password: bool,
    existing_use_count: u64,
    existing_last_connected: Option<u64>,
    existing_created_at: u64,
    error_msg: Option<String>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Focusable for ProfileEditor {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ProfileEditor {
    pub fn new(
        existing: Option<&ConnectionProfile>,
        default_group: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_input = cx.new(|cx| TextInput::new("例如：生产数据库 / 跳板机", cx));
        let host_input = cx.new(|cx| {
            let mut t = TextInput::new("IP 或域名，如 192.168.1.100", cx);
            t.set_mono(true, cx);
            t
        });
        let port_input = cx.new(|cx| {
            let mut t = TextInput::new("3389", cx);
            t.set_mono(true, cx);
            t
        });
        let user_input = cx.new(|cx| TextInput::new("Administrator", cx));
        let domain_input = cx.new(|cx| TextInput::new("可选工作组或域", cx));
        let pass_input = cx.new(|cx| {
            let mut t = TextInput::new(
                if existing.is_some_and(|p| p.has_saved_password) {
                    "已加密保存（留空则保持原密码）"
                } else {
                    "可选，保存后使用 DPAPI 加密"
                },
                cx,
            );
            t.set_masked(true, cx);
            t
        });
        let tags_input = cx.new(|cx| TextInput::new("逗号分隔，如 生产, 数据库", cx));
        let gateway_input = cx.new(|cx| TextInput::new("可选 RD 网关地址", cx));
        let notes_input = cx.new(|cx| TextInput::new("备注说明...", cx));

        let mut password_touched = false;
        let sub = cx.subscribe(&pass_input, |this, _, ev: &InputEvent, _| {
            if *ev == InputEvent::Changed {
                this.password_touched = true;
            }
        });

        if let Some(p) = existing {
            name_input.update(cx, |i, cx| i.set_text(p.name.clone(), cx));
            host_input.update(cx, |i, cx| i.set_text(p.host.clone(), cx));
            port_input.update(cx, |i, cx| i.set_text(p.port.to_string(), cx));
            user_input.update(cx, |i, cx| i.set_text(p.username.clone(), cx));
            domain_input.update(cx, |i, cx| i.set_text(p.domain.clone(), cx));
            tags_input.update(cx, |i, cx| i.set_text(p.tags.join(", "), cx));
            gateway_input.update(cx, |i, cx| i.set_text(p.gateway_host.clone(), cx));
            notes_input.update(cx, |i, cx| i.set_text(p.notes.clone(), cx));
        } else {
            port_input.update(cx, |i, cx| i.set_text("3389", cx));
            password_touched = true;
        }

        name_input.update(cx, |i, cx| i.focus(window, cx));

        Self {
            editing_id: existing.map(|p| p.id.clone()),
            name_input,
            host_input,
            port_input,
            user_input,
            domain_input,
            pass_input,
            tags_input,
            gateway_input,
            notes_input,
            group_id: existing
                .and_then(|p| p.group_id.clone())
                .or(default_group),
            favorite: existing.is_some_and(|p| p.favorite),
            display_mode: existing.map_or(DisplayMode::Embedded, |p| p.display_mode),
            resolution: existing.map_or(ResolutionPreset::FitWindow, |p| p.resolution),
            smart_sizing: existing.map_or(true, |p| p.smart_sizing),
            redirect_clipboard: existing.map_or(true, |p| p.redirect_clipboard),
            redirect_drives: existing.is_some_and(|p| p.redirect_drives),
            redirect_audio: existing.map_or(true, |p| p.redirect_audio),
            enable_nla: existing.map_or(true, |p| p.enable_nla),
            password_touched,
            existing_has_password: existing.is_some_and(|p| p.has_saved_password),
            existing_use_count: existing.map_or(0, |p| p.use_count),
            existing_last_connected: existing.and_then(|p| p.last_connected_unix),
            existing_created_at: existing.map_or_else(rdp_core::model::unix_now, |p| p.created_at_unix),
            error_msg: None,
            focus_handle: cx.focus_handle(),
            _subs: vec![sub],
        }
    }

    pub fn build_result(&mut self, cx: &gpui::App) -> Result<EditorAction, String> {
        let host = self.host_input.read(cx).text().trim().to_owned();
        if host.is_empty() {
            return Err("请填写远程主机 IP 或域名".to_owned());
        }
        let raw_name = self.name_input.read(cx).text().trim().to_owned();
        let name = if raw_name.is_empty() {
            host.clone()
        } else {
            raw_name
        };
        let port = self
            .port_input
            .read(cx)
            .text()
            .trim()
            .parse::<u16>()
            .unwrap_or(3389);
        let password = self.pass_input.read(cx).text().to_owned();
        let has_saved_password = if self.password_touched {
            !password.is_empty()
        } else {
            self.existing_has_password
        };

        let tags: Vec<String> = self
            .tags_input
            .read(cx)
            .text()
            .split([',', '，'])
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();

        let id = self
            .editing_id
            .clone()
            .unwrap_or_else(|| AppStore::next_id("rdp"));
        let mut profile = ConnectionProfile::new(id, name, host);
        profile.port = port;
        profile.username = self.user_input.read(cx).text().trim().to_owned();
        profile.domain = self.domain_input.read(cx).text().trim().to_owned();
        profile.group_id = self.group_id.clone();
        profile.tags = tags;
        profile.favorite = self.favorite;
        profile.display_mode = self.display_mode;
        profile.resolution = self.resolution;
        profile.smart_sizing = self.smart_sizing;
        profile.redirect_clipboard = self.redirect_clipboard;
        profile.redirect_drives = self.redirect_drives;
        profile.redirect_audio = self.redirect_audio;
        profile.enable_nla = self.enable_nla;
        profile.gateway_host = self.gateway_input.read(cx).text().trim().to_owned();
        profile.notes = self.notes_input.read(cx).text().trim().to_owned();
        profile.has_saved_password = has_saved_password;
        profile.use_count = self.existing_use_count;
        profile.last_connected_unix = self.existing_last_connected;
        profile.created_at_unix = self.existing_created_at;

        Ok(EditorAction::Save {
            profile,
            password_changed: self.password_touched,
            new_password: password,
        })
    }

    pub fn render_modal(
        &mut self,
        groups: &[ConnectionGroup],
        on_done: impl Fn(EditorAction, &mut Window, &mut gpui::App) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let title = if self.editing_id.is_some() {
            "编辑远程连接"
        } else {
            "新建远程连接"
        };

        let on_save = on_done.clone();
        let on_cancel = on_done;
        let entity = cx.entity().clone();

        let mut group_chips = Vec::with_capacity(groups.len() + 1);
        group_chips.push(self.group_chip(None, "未分组".into(), cx));
        for g in groups {
            group_chips.push(self.group_chip(Some(g.id.clone()), g.name.clone().into(), cx));
        }

        div()
            .id("editor-backdrop")
            .absolute()
            .inset_0()
            .bg(theme::veil())
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .ui_font()
                    .w(theme::dialog_w_wide())
                    .max_h(px(680.))
                    .rounded(theme::r_12())
                    .bg(theme::overlay())
                    .border_1()
                    .border_color(theme::line_strong())
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(theme::s_20())
                            .py(theme::s_16())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(theme::type_dialog_title(div()).child(title))
                            .child(
                                div()
                                    .id("fav-toggle")
                                    .px(theme::s_8())
                                    .py(theme::s_4())
                                    .rounded(theme::r_8())
                                    .bg(if self.favorite {
                                        theme::signal_wash()
                                    } else {
                                        theme::wash()
                                    })
                                    .text_size(theme::fs_12())
                                    .text_color(if self.favorite {
                                        theme::signal()
                                    } else {
                                        theme::text_muted()
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.favorite = !this.favorite;
                                        cx.notify();
                                    }))
                                    .child(if self.favorite { "★ 已收藏" } else { "☆ 收藏" }),
                            ),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .id("editor-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .p(theme::s_20())
                            .flex()
                            .flex_col()
                            .gap(theme::s_12())
                            .child(field_row("连接名称", self.name_input.clone()))
                            .child(
                                div()
                                    .flex()
                                    .gap(theme::s_8())
                                    .child(div().flex_1().child(field_row("主机 IP / 域名 *", self.host_input.clone())))
                                    .child(div().w(px(108.)).child(field_row("端口", self.port_input.clone()))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(theme::s_8())
                                    .child(div().flex_1().child(field_row("用户名", self.user_input.clone())))
                                    .child(div().w(px(150.)).child(field_row("域 / 工作组", self.domain_input.clone()))),
                            )
                            .child(field_row("登录密码（DPAPI 加密保存）", self.pass_input.clone()))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(theme::s_6())
                                    .child(theme::type_panel_label(div()).child("所属分组"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap(theme::s_6())
                                            .children(group_chips),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(theme::s_6())
                                    .child(theme::type_panel_label(div()).child("打开方式"))
                                    .child(
                                        div()
                                            .flex()
                                            .gap(theme::s_6())
                                            .child(self.mode_chip(DisplayMode::Embedded, "内嵌多标签", cx))
                                            .child(self.mode_chip(DisplayMode::ExternalMstsc, "mstsc 窗口", cx))
                                            .child(self.mode_chip(DisplayMode::Fullscreen, "全屏 mstsc", cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(theme::s_6())
                                    .child(theme::type_panel_label(div()).child("分辨率模板"))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap(theme::s_6())
                                            .child(self.res_chip(ResolutionPreset::FitWindow, "自适应窗口", cx))
                                            .child(self.res_chip(ResolutionPreset::Hd1280x720, "1280×720", cx))
                                            .child(self.res_chip(ResolutionPreset::Fhd1920x1080, "1920×1080", cx))
                                            .child(self.res_chip(ResolutionPreset::Qhd2560x1440, "2560×1440", cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .rounded(theme::r_8())
                                    .bg(theme::card())
                                    .border_1()
                                    .border_color(theme::line())
                                    .p(theme::s_12())
                                    .flex()
                                    .flex_col()
                                    .gap(theme::s_8())
                                    .child(self.switch_row("sw-clip", "剪贴板共享", self.redirect_clipboard, cx, |t, v| t.redirect_clipboard = v))
                                    .child(self.switch_row("sw-drives", "映射本地磁盘", self.redirect_drives, cx, |t, v| t.redirect_drives = v))
                                    .child(self.switch_row("sw-smart", "智能缩放（Smart Sizing）", self.smart_sizing, cx, |t, v| t.smart_sizing = v))
                                    .child(self.switch_row("sw-audio", "重定向远程音频", self.redirect_audio, cx, |t, v| t.redirect_audio = v))
                                    .child(self.switch_row("sw-nla", "启用 NLA 网络级身份验证", self.enable_nla, cx, |t, v| t.enable_nla = v)),
                            )
                            .child(field_row("标签（逗号分隔）", self.tags_input.clone()))
                            .child(field_row("RD 网关（可选）", self.gateway_input.clone()))
                            .child(field_row("备注", self.notes_input.clone()))
                            .when_some(self.error_msg.clone(), |el, msg| {
                                el.child(
                                    div()
                                        .px(theme::s_12())
                                        .py(theme::s_8())
                                        .rounded(theme::r_8())
                                        .bg(theme::danger_surface())
                                        .text_size(theme::fs_12())
                                        .text_color(theme::danger())
                                        .child(msg),
                                )
                            }),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .px(theme::s_20())
                            .py(theme::s_12())
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(theme::s_8())
                            .child(
                                button_secondary("editor-cancel", "取消").on_click(move |_, window, cx| {
                                    on_cancel(EditorAction::Cancel, window, cx);
                                }),
                            )
                            .child(button_primary("editor-save", "保存连接").on_click(
                                move |_, window, cx| {
                                    let res = entity.update(cx, |this, cx| this.build_result(cx));
                                    match res {
                                        Ok(act) => on_save(act, window, cx),
                                        Err(msg) => {
                                            entity.update(cx, |this, cx| {
                                                this.error_msg = Some(msg);
                                                cx.notify();
                                            });
                                        }
                                    }
                                },
                            )),
                    ),
            )
    }

    fn group_chip(
        &self,
        gid: Option<String>,
        label: gpui::SharedString,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active = self.group_id == gid;
        let id_str = format!("grp-opt-{}", gid.as_deref().unwrap_or("none"));
        div()
            .id(gpui::ElementId::Name(id_str.into()))
            .h(theme::h_ctl_sm())
            .px(theme::s_8())
            .rounded(theme::r_8())
            .bg(if active {
                theme::signal_wash()
            } else {
                theme::card()
            })
            .border_1()
            .border_color(if active {
                theme::signal_line()
            } else {
                theme::line()
            })
            .text_size(theme::fs_12())
            .text_color(if active {
                theme::signal()
            } else {
                theme::text_muted()
            })
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.group_id = gid.clone();
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn mode_chip(
        &self,
        mode: DisplayMode,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.display_mode == mode;
        div()
            .id(gpui::ElementId::Name(format!("mode-{label}").into()))
            .h(theme::h_ctl_sm())
            .px(theme::s_12())
            .rounded(theme::r_8())
            .bg(if active {
                theme::signal_wash()
            } else {
                theme::card()
            })
            .border_1()
            .border_color(if active {
                theme::signal_line()
            } else {
                theme::line()
            })
            .text_size(theme::fs_12())
            .text_color(if active {
                theme::signal()
            } else {
                theme::text_muted()
            })
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.display_mode = mode;
                cx.notify();
            }))
            .child(label)
    }

    fn res_chip(
        &self,
        preset: ResolutionPreset,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.resolution == preset;
        div()
            .id(gpui::ElementId::Name(format!("res-{label}").into()))
            .h(theme::h_ctl_sm())
            .px(theme::s_8())
            .rounded(theme::r_8())
            .bg(if active {
                theme::signal_wash()
            } else {
                theme::card()
            })
            .border_1()
            .border_color(if active {
                theme::signal_line()
            } else {
                theme::line()
            })
            .text_size(theme::fs_12())
            .text_color(if active {
                theme::signal()
            } else {
                theme::text_muted()
            })
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.resolution = preset;
                cx.notify();
            }))
            .child(label)
    }

    fn switch_row(
        &self,
        id: &'static str,
        label: &'static str,
        value: bool,
        cx: &mut Context<Self>,
        setter: fn(&mut Self, bool),
    ) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(theme::type_dense(div()).child(label))
            .child(toggle_pill(id, value).on_click(cx.listener(move |this, _, _, cx| {
                setter(this, !value);
                cx.notify();
            })))
    }
}

fn field_row(label: &'static str, input: Entity<TextInput>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(theme::s_4())
        .child(theme::type_panel_label(div()).child(label))
        .child(input)
}
