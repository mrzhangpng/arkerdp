use crate::editor::{EditorAction, ProfileEditor};
use crate::palette::{CommandPalette, PaletteCommand};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, Image, ImageFormat, MouseButton, SharedString,
    Subscription, Window, WindowControlArea, actions, canvas, div, img, prelude::*, px,
};
use std::sync::OnceLock;
use parking_lot::Mutex;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rdp_core::filter::{SidebarFilter, SortField, SortOrder, StatusFilter, filter_and_sort};
use rdp_core::model::ViewLayout;
use rdp_core::{
    AppStore, ConnectionGroup, ConnectionProfile, Density, DisplayMode, HostStatus, LatencyState,
    ThemeMode, export_rdp, parse_rdp,
};
use rdp_platform::{
    CURRENT_VERSION, EmbeddedRdpSession, REPO_RELEASES_URL, RdpSessionState, ReleaseInfo,
    UpdateCheckResult, check_latest_release, delete_profile_secret, download_and_apply_update,
    hide_main_window_to_tray, import_windows_mru_connections, launch_external_mstsc,
    probe::probe_targets_from_profiles, save_profile_secret, set_close_to_tray,
    set_window_immersive_dark_mode, spawn_batch_probe, spawn_pick_rdp_files,
    spawn_pick_rdp_save, sync_windows_credman, trim_process_working_set,
};
use rdp_ui::components::{
    button_danger, button_ghost, button_primary, button_secondary, hairline_h, hairline_v,
    keycap, latency_pill, section_card, tag_chip, toggle_pill,
};
use rdp_ui::theme::{self, UiFont as _};
use rdp_ui::{InputEvent, TextInput};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

actions!(
    arkerdp,
    [
        ToggleSidebar,
        OpenPalette,
        NewConnection,
        FocusSearch,
        OpenSettings,
        CloseActiveTab,
        ProbeAll,
        DismissOverlay,
    ]
);

#[derive(Clone, Debug, PartialEq, Eq)]
enum ActiveView {
    Vault,
    Settings,
    RdpTab(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Downloading,
    NoReleases,
    Error(String),
}

struct OpenRdpTab {
    tab_id: u64,
    profile_id: String,
    title: String,
    subtitle: String,
    session: Arc<Mutex<Option<EmbeddedRdpSession>>>,
    pending_connect: Arc<Mutex<Option<ConnectionProfile>>>,
    last_error: Arc<Mutex<Option<String>>>,
}

pub struct RdpWorkspace {
    store: AppStore,
    statuses: HashMap<String, HostStatus>,
    sidebar_filter: SidebarFilter,
    status_filter: StatusFilter,
    sort_field: SortField,
    sort_order: SortOrder,
    active_view: ActiveView,
    selected_profile_id: Option<String>,
    tabs: Vec<OpenRdpTab>,
    next_tab_id: u64,

    search_input: Entity<TextInput>,
    editor: Option<Entity<ProfileEditor>>,
    palette: Option<Entity<CommandPalette>>,
    group_modal_input: Option<Entity<TextInput>>,
    group_editing_id: Option<String>,
    update_state: UpdateState,
    toast: Option<(String, bool)>,

    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Focusable for RdpWorkspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl RdpWorkspace {
    pub fn new(mut store: AppStore, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_input = cx.new(|cx| TextInput::new("搜索服务器、IP、用户名 (Ctrl+F)", cx));
        let sub = cx.subscribe(&search_input, |_, _, ev: &InputEvent, cx| {
            if *ev == InputEvent::Changed {
                cx.notify();
            }
        });
        let bounds_sub = cx.observe_window_bounds(window, |this, window, cx| {
            if matches!(this.active_view, ActiveView::RdpTab(_)) {
                window.refresh();
                cx.notify();
            }
        });

        // Auto-import Windows Registry's 10 MRU entries on first launch when store is empty.
        let mut toast = None;
        if store.profiles.is_empty() {
            let mru = import_windows_mru_connections();
            let count = store.merge_imported(mru);
            if count > 0 {
                let _ = store.save_connections();
                toast = Some((
                    format!("已自动导入 Windows 历史连接 {count} 条（无 10 条上限）"),
                    false,
                ));
            }
        }

        let selected_profile_id = store.profiles.first().map(|p| p.id.clone());

        let mut ws = Self {
            store,
            statuses: HashMap::new(),
            sidebar_filter: SidebarFilter::All,
            status_filter: StatusFilter::All,
            sort_field: SortField::FavoriteThenName,
            sort_order: SortOrder::Asc,
            active_view: ActiveView::Vault,
            selected_profile_id,
            tabs: Vec::new(),
            next_tab_id: 1,
            search_input,
            editor: None,
            palette: None,
            group_modal_input: None,
            group_editing_id: None,
            update_state: UpdateState::Idle,
            toast,
            focus_handle: cx.focus_handle(),
            _subs: vec![sub, bounds_sub],
        };

        if ws.store.settings.probe_on_startup && !ws.store.profiles.is_empty() {
            ws.run_probe_all(cx);
        }

        ws.schedule_startup_update_check(cx);

        // Focus search on launch? No, focus root workspace so shortcuts work immediately.
        window.focus(&ws.focus_handle, cx);
        ws
    }

    fn schedule_startup_update_check(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, |this, cx| {
                this.check_updates(true, cx);
            });
        })
        .detach();
    }

    fn check_updates(&mut self, silent: bool, cx: &mut Context<Self>) {
        if matches!(self.update_state, UpdateState::Checking | UpdateState::Downloading) {
            return;
        }
        self.update_state = UpdateState::Checking;
        cx.notify();

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(check_latest_release());
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                match rx.try_recv() {
                    Ok(result) => {
                        let _ = this.update(cx, |this, cx| {
                            match result {
                                Ok(UpdateCheckResult::Available(info)) => {
                                    let tag = info.tag_name.clone();
                                    this.update_state = UpdateState::Available(info);
                                    this.show_toast(
                                        format!("发现 GitHub 新版本 {tag}，可在“外观与设置”一键升级"),
                                        false,
                                        cx,
                                    );
                                }
                                Ok(UpdateCheckResult::UpToDate { latest_tag }) => {
                                    this.update_state = UpdateState::UpToDate(latest_tag);
                                    if !silent {
                                        this.show_toast(
                                            format!("当前已是最新版本 v{CURRENT_VERSION}"),
                                            false,
                                            cx,
                                        );
                                    }
                                }
                                Ok(UpdateCheckResult::NoReleasesYet) => {
                                    this.update_state = UpdateState::NoReleases;
                                    if !silent {
                                        this.show_toast("GitHub 仓库暂无已发布 Release（推送 v* 标签即可自动发版）", false, cx);
                                    }
                                }
                                Err(err) => {
                                    this.update_state = UpdateState::Error(err.clone());
                                    if !silent {
                                        this.show_toast(format!("检查更新失败: {err}"), true, cx);
                                    }
                                }
                            }
                            cx.notify();
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        })
        .detach();
    }

    fn start_download_update(&mut self, url: String, cx: &mut Context<Self>) {
        if matches!(self.update_state, UpdateState::Downloading) {
            return;
        }
        self.update_state = UpdateState::Downloading;
        self.show_toast("正在从 GitHub 下载新版本...", false, cx);
        cx.notify();

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(download_and_apply_update(&url));
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                match rx.try_recv() {
                    Ok(Ok(_)) => {
                        std::process::exit(0);
                    }
                    Ok(Err(err)) => {
                        let _ = this.update(cx, |this, cx| {
                            this.update_state = UpdateState::Error(err.clone());
                            this.show_toast(format!("在线更新失败: {err}"), true, cx);
                            cx.notify();
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        })
        .detach();
    }

    fn show_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.toast = Some((msg.into(), is_error));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn run_probe_all(&mut self, cx: &mut Context<Self>) {
        let targets = probe_targets_from_profiles(&self.store.profiles);
        if targets.is_empty() {
            return;
        }
        for (id, _, _) in &targets {
            self.statuses.insert(
                id.clone(),
                HostStatus {
                    latency: LatencyState::Checking,
                    checked_at_unix: None,
                },
            );
        }
        cx.notify();

        let rx = spawn_batch_probe(targets, 1400);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let mut batch = Vec::new();
                while let Ok(item) = rx.try_recv() {
                    batch.push(item);
                }
                let disconnected = matches!(
                    rx.try_recv(),
                    Err(std::sync::mpsc::TryRecvError::Disconnected)
                );
                if !batch.is_empty() {
                    let ok = this
                        .update(cx, |this, cx| {
                            for upd in batch {
                                this.statuses.insert(upd.profile_id, upd.status);
                            }
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                }
                if disconnected {
                    break;
                }
            }
        })
        .detach();
    }

    fn has_overlay(&self) -> bool {
        self.editor.is_some() || self.palette.is_some() || self.group_modal_input.is_some()
    }

    fn hide_all_embedded_sessions(&self) {
        for t in &self.tabs {
            if let Some(sess) = t.session.lock().as_mut() {
                sess.set_bounds(0, 0, 1, 1, false);
            }
        }
    }

    pub fn prepare_hide_to_tray(&mut self, cx: &mut Context<Self>) {
        self.hide_all_embedded_sessions();
        cx.notify();
    }

    fn connect_profile(
        &mut self,
        profile_id: &str,
        override_mode: Option<DisplayMode>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self
            .store
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
        else {
            return;
        };

        self.store.mark_connected(&profile.id);
        let _ = self.store.save_connections();

        let mode = override_mode.unwrap_or(profile.display_mode);
        match mode {
            DisplayMode::ExternalMstsc | DisplayMode::Fullscreen => {
                let fullscreen = mode == DisplayMode::Fullscreen;
                match launch_external_mstsc(self.store.data_dir(), &profile, fullscreen) {
                    Ok(()) => self.show_toast(
                        format!("已通过 mstsc.exe 启动 {}", profile.name),
                        false,
                        cx,
                    ),
                    Err(e) => self.show_toast(format!("启动 mstsc 失败: {e}"), true, cx),
                }
            }
            DisplayMode::Embedded => {
                if let Some(existing) = self.tabs.iter().find(|t| t.profile_id == profile.id) {
                    self.active_view = ActiveView::RdpTab(existing.tab_id);
                    cx.notify();
                    return;
                }
                self.hide_all_embedded_sessions();
                let tab_id = self.next_tab_id;
                self.next_tab_id += 1;
                self.tabs.push(OpenRdpTab {
                    tab_id,
                    profile_id: profile.id.clone(),
                    title: profile.name.clone(),
                    subtitle: profile.target_address(),
                    session: Arc::new(Mutex::new(None)),
                    pending_connect: Arc::new(Mutex::new(Some(profile))),
                    last_error: Arc::new(Mutex::new(None)),
                });
                self.active_view = ActiveView::RdpTab(tab_id);
                window.refresh();
                cx.notify();
            }
        }
    }

    fn close_rdp_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        if let Some(idx) = self.tabs.iter().position(|t| t.tab_id == tab_id) {
            let removed = self.tabs.remove(idx);
            if let Some(mut sess) = removed.session.lock().take() {
                sess.disconnect();
            }
            if self.active_view == ActiveView::RdpTab(tab_id) {
                self.active_view = self
                    .tabs
                    .last()
                    .map(|t| ActiveView::RdpTab(t.tab_id))
                    .unwrap_or(ActiveView::Vault);
            }
            trim_process_working_set();
            cx.notify();
        }
    }

    fn open_editor(&mut self, existing: Option<ConnectionProfile>, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_all_embedded_sessions();
        let default_group = match &self.sidebar_filter {
            SidebarFilter::Group(gid) => Some(gid.clone()),
            _ => None,
        };
        let editor = cx.new(|cx| ProfileEditor::new(existing.as_ref(), default_group, window, cx));
        self.editor = Some(editor);
        cx.notify();
    }

    fn handle_editor_action(&mut self, action: EditorAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            EditorAction::Cancel => {
                self.editor = None;
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
            EditorAction::Save {
                profile,
                password_changed,
                new_password,
            } => {
                let id = profile.id.clone();
                if password_changed {
                    if let Err(e) = save_profile_secret(self.store.data_dir(), &id, &new_password) {
                        self.show_toast(format!("保存密码失败: {e}"), true, cx);
                    }
                }
                if self.store.settings.auto_sync_windows_credman && profile.has_saved_password {
                    let _ = sync_windows_credman(self.store.data_dir(), &profile);
                }
                self.store.upsert_profile(profile);
                if let Err(e) = self.store.save_connections() {
                    self.show_toast(format!("保存连接库失败: {e}"), true, cx);
                } else {
                    self.selected_profile_id = Some(id.clone());
                    self.show_toast("连接配置已加密保存", false, cx);
                }
                self.editor = None;
                self.run_probe_all(cx);
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
        }
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_all_embedded_sessions();
        let pal = cx.new(|cx| CommandPalette::new(window, cx));
        self.palette = Some(pal);
        cx.notify();
    }

    fn execute_palette_command(
        &mut self,
        cmd: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette = None;
        match cmd {
            PaletteCommand::ConnectEmbedded(id) => {
                self.connect_profile(&id, Some(DisplayMode::Embedded), window, cx);
            }
            PaletteCommand::ConnectExternal(id) => {
                self.connect_profile(&id, Some(DisplayMode::ExternalMstsc), window, cx);
            }
            PaletteCommand::NewConnection => self.open_editor(None, window, cx),
            PaletteCommand::ImportMru => self.import_mru(cx),
            PaletteCommand::Deduplicate => self.deduplicate_connections(cx),
            PaletteCommand::SetStatusFilter(sf) => {
                self.hide_all_embedded_sessions();
                self.active_view = ActiveView::Vault;
                self.status_filter = sf;
                cx.notify();
            }
            PaletteCommand::ProbeAll => self.run_probe_all(cx),
            PaletteCommand::ToggleSidebar => {
                self.toggle_sidebar_action(&ToggleSidebar, window, cx);
            }
            PaletteCommand::OpenSettings => {
                self.hide_all_embedded_sessions();
                self.active_view = ActiveView::Settings;
                cx.notify();
            }
        }
    }

    fn import_mru(&mut self, cx: &mut Context<Self>) {
        let imported = import_windows_mru_connections();
        let total = imported.len();
        let added = self.store.merge_imported(imported);
        if added > 0 {
            let _ = self.store.save_connections();
            self.run_probe_all(cx);
            self.show_toast(
                format!("从系统注册表发现 {total} 条，新增导入 {added} 条"),
                false,
                cx,
            );
        } else {
            self.show_toast(
                format!("系统注册表共 {total} 条连接，均已在库中"),
                false,
                cx,
            );
        }
    }

    fn deduplicate_connections(&mut self, cx: &mut Context<Self>) {
        let (removed, removed_ids) = self.store.deduplicate_profiles();
        if removed > 0 {
            for id in &removed_ids {
                let _ = delete_profile_secret(self.store.data_dir(), id);
            }
            if let Some(sel) = &self.selected_profile_id
                && removed_ids.iter().any(|r| r == sel)
            {
                self.selected_profile_id = self.store.profiles.first().map(|p| p.id.clone());
            }
            let _ = self.store.save_connections();
            self.show_toast(
                format!("一键去重完成：清理 {removed} 条重复连接，当前共 {} 台", self.store.profiles.len()),
                false,
                cx,
            );
        } else {
            self.show_toast(
                format!("未发现重复连接（当前共 {} 台）", self.store.profiles.len()),
                false,
                cx,
            );
        }
        cx.notify();
    }

    fn import_rdp_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        let hwnd = window_hwnd_raw(window);
        let rx = spawn_pick_rdp_files(hwnd);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                match rx.try_recv() {
                    Ok(paths) => {
                        if paths.is_empty() {
                            break;
                        }
                        let mut parsed = Vec::new();
                        for path in paths {
                            if let Ok(bytes) = std::fs::read(&path) {
                                let stem = path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("导入连接");
                                if let Some(p) = parse_rdp(&bytes, stem, AppStore::next_id("file"))
                                {
                                    parsed.push(p);
                                }
                            }
                        }
                        let _ = this.update(cx, |this, cx| {
                            let added = this.store.merge_imported(parsed);
                            if added > 0 {
                                let _ = this.store.save_connections();
                                this.run_probe_all(cx);
                            }
                            this.show_toast(
                                format!("已从 .rdp 文件导入 {added} 条连接"),
                                false,
                                cx,
                            );
                            cx.notify();
                        });
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        })
        .detach();
    }

    fn export_profile_rdp(
        &mut self,
        profile: &ConnectionProfile,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let hwnd = window_hwnd_raw(window);
        let rx = spawn_pick_rdp_save(hwnd, profile.name.clone());
        let content = export_rdp(profile, profile.display_mode == DisplayMode::Fullscreen);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                match rx.try_recv() {
                    Ok(Some(path)) => {
                        let res = std::fs::write(&path, &content);
                        let _ = this.update(cx, |this, cx| match res {
                            Ok(()) => {
                                this.show_toast(format!("已导出 {}", path.display()), false, cx);
                            }
                            Err(e) => {
                                this.show_toast(format!("导出失败: {e}"), true, cx);
                            }
                        });
                        break;
                    }
                    Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    Err(std::sync::mpsc::TryRecvError::Empty) => continue,
                }
            }
        })
        .detach();
    }

    fn delete_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(removed) = self.store.remove_profile(id) {
            let _ = delete_profile_secret(self.store.data_dir(), &removed.id);
            let _ = self.store.save_connections();
            if self.selected_profile_id.as_deref() == Some(id) {
                self.selected_profile_id = self.store.profiles.first().map(|p| p.id.clone());
            }
            self.show_toast(format!("已删除 {}", removed.name), false, cx);
        }
    }

    // --- Action handlers ---

    fn toggle_sidebar_action(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        let next = !theme::sidebar_collapsed();
        theme::set_sidebar_collapsed(next);
        self.store.settings.sidebar_collapsed = next;
        let _ = self.store.save_settings();
        cx.notify();
    }

    fn open_palette_action(&mut self, _: &OpenPalette, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.palette = None;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else {
            self.open_palette(window, cx);
        }
    }

    fn new_connection_action(&mut self, _: &NewConnection, window: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(None, window, cx);
    }

    fn focus_search_action(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.hide_all_embedded_sessions();
        self.active_view = ActiveView::Vault;
        self.search_input.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    fn open_settings_action(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.hide_all_embedded_sessions();
        self.active_view = ActiveView::Settings;
        cx.notify();
    }

    fn close_tab_action(&mut self, _: &CloseActiveTab, _: &mut Window, cx: &mut Context<Self>) {
        if let ActiveView::RdpTab(id) = self.active_view {
            self.close_rdp_tab(id, cx);
        }
    }

    fn probe_all_action(&mut self, _: &ProbeAll, _: &mut Window, cx: &mut Context<Self>) {
        self.run_probe_all(cx);
    }

    fn dismiss_overlay_action(&mut self, _: &DismissOverlay, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.take().is_some()
            || self.palette.take().is_some()
            || self.group_modal_input.take().is_some()
        {
            self.group_editing_id = None;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn cycle_sort(&mut self, cx: &mut Context<Self>) {
        self.sort_field = match self.sort_field {
            SortField::FavoriteThenName => SortField::Name,
            SortField::Name => SortField::Host,
            SortField::Host => SortField::Recent,
            SortField::Recent => SortField::Latency,
            SortField::Latency | SortField::UseCount => SortField::FavoriteThenName,
        };
        cx.notify();
    }

    fn sort_label(&self) -> &'static str {
        match self.sort_field {
            SortField::FavoriteThenName => "排序：收藏优先",
            SortField::Name => "排序：名称",
            SortField::Host => "排序：主机地址",
            SortField::Recent => "排序：最近连接",
            SortField::UseCount => "排序：使用次数",
            SortField::Latency => "排序：延迟高低",
        }
    }

    fn active_filter_title(&self) -> String {
        match &self.sidebar_filter {
            SidebarFilter::All => "全部远程主机".to_owned(),
            SidebarFilter::Favorites => "收藏夹".to_owned(),
            SidebarFilter::Recent => "最近连接".to_owned(),
            SidebarFilter::Ungrouped => "未分组主机".to_owned(),
            SidebarFilter::Group(gid) => self
                .store
                .groups
                .iter()
                .find(|g| g.id == *gid)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "分组".to_owned()),
            SidebarFilter::Tag(tag) => format!("标签 #{tag}"),
        }
    }

    fn sync_theme(&self, window: &Window) {
        let sys_dark = matches!(
            window.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        theme::apply_theme_mode(self.store.settings.theme, sys_dark);
        let hwnd = window_hwnd_raw(window);
        if hwnd != 0 {
            set_window_immersive_dark_mode(hwnd, theme::is_dark());
        }
    }
}

impl Render for RdpWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_theme(window);

        let overlay_open = self.has_overlay();
        if overlay_open || !matches!(self.active_view, ActiveView::RdpTab(_)) {
            self.hide_all_embedded_sessions();
        } else if let ActiveView::RdpTab(active_id) = self.active_view {
            for t in &self.tabs {
                if t.tab_id != active_id
                    && let Some(sess) = t.session.lock().as_mut()
                {
                    sess.set_bounds(0, 0, 1, 1, false);
                }
            }
        }

        div()
            .id("arkerdp-root")
            .key_context("ArkeRdpRoot")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::toggle_sidebar_action))
            .on_action(cx.listener(Self::open_palette_action))
            .on_action(cx.listener(Self::new_connection_action))
            .on_action(cx.listener(Self::focus_search_action))
            .on_action(cx.listener(Self::open_settings_action))
            .on_action(cx.listener(Self::close_tab_action))
            .on_action(cx.listener(Self::probe_all_action))
            .on_action(cx.listener(Self::dismiss_overlay_action))
            .ui_font()
            .size_full()
            .bg(theme::frame())
            .text_color(theme::text())
            .flex()
            .relative()
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.render_top_bar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .pr(theme::paper_gap())
                            .pb(theme::paper_gap())
                            .child(
                                div()
                                    .size_full()
                                    .rounded(theme::r_paper())
                                    .bg(theme::paper())
                                    .border_1()
                                    .border_color(theme::line())
                                    .overflow_hidden()
                                    .child(match self.active_view {
                                        ActiveView::Vault => self.render_vault(cx).into_any_element(),
                                        ActiveView::Settings => self.render_settings(cx).into_any_element(),
                                        ActiveView::RdpTab(id) => self.render_rdp_tab(id, cx).into_any_element(),
                                    }),
                            ),
                    ),
            )
            .when_some(self.editor.clone(), |el, editor| {
                let groups = self.store.groups.clone();
                let ws_entity = cx.entity().clone();
                let rendered = editor.update(cx, |ed, cx| {
                    ed.render_modal(
                        &groups,
                        move |action, window, cx| {
                            ws_entity.update(cx, |ws, cx| ws.handle_editor_action(action, window, cx));
                        },
                        cx,
                    )
                    .into_any_element()
                });
                el.child(rendered)
            })
            .when_some(self.palette.clone(), |el, palette| {
                let profiles = self.store.profiles.clone();
                let statuses = self.statuses.clone();
                let ws_entity = cx.entity().clone();
                let ws_close = cx.entity().clone();
                let rendered = palette.update(cx, |pal, cx| {
                    pal.render_palette(
                        &profiles,
                        &statuses,
                        move |cmd, window, cx| {
                            ws_entity.update(cx, |ws, cx| ws.execute_palette_command(cmd, window, cx));
                        },
                        move |window, cx| {
                            ws_close.update(cx, |ws, cx| {
                                ws.palette = None;
                                window.focus(&ws.focus_handle, cx);
                                cx.notify();
                            });
                        },
                        cx,
                    )
                    .into_any_element()
                });
                el.child(rendered)
            })
            .when_some(self.group_modal_input.clone(), |el, input| {
                el.child(self.render_group_modal(input, cx))
            })
            .when_some(self.toast.clone(), |el, (msg, is_err)| {
                el.child(
                    div()
                        .absolute()
                        .bottom(theme::s_16())
                        .right(theme::s_16())
                        .px(theme::s_12())
                        .py(theme::s_8())
                        .rounded(theme::r_12())
                        .bg(if is_err {
                            theme::danger_surface()
                        } else {
                            theme::overlay()
                        })
                        .border_1()
                        .border_color(if is_err {
                            theme::danger()
                        } else {
                            theme::line_strong()
                        })
                        .shadow_md()
                        .text_size(theme::fs_13())
                        .text_color(if is_err {
                            theme::danger()
                        } else {
                            theme::text()
                        })
                        .child(msg),
                )
            })
    }
}

impl RdpWorkspace {
    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let collapsed = theme::sidebar_collapsed();
        let all_count = self.store.profiles.len();
        let fav_count = self.store.profiles.iter().filter(|p| p.favorite).count();
        let recent_count = self
            .store
            .profiles
            .iter()
            .filter(|p| p.last_connected_unix.is_some())
            .count();
        let ungrouped_count = self
            .store
            .profiles
            .iter()
            .filter(|p| p.group_id.is_none())
            .count();
        let tags = self.store.all_tags();
        let groups = self.store.groups.clone();
        let mut group_rows = Vec::with_capacity(groups.len());
        for g in groups {
            let count = self
                .store
                .profiles
                .iter()
                .filter(|p| p.group_id.as_deref() == Some(g.id.as_str()))
                .count();
            group_rows.push(self.side_group_item(g, count, collapsed, cx));
        }
        let mut tag_rows = Vec::with_capacity(tags.len());
        for tag in &tags {
            tag_rows.push(self.side_item(
                format!("tag-{tag}"),
                format!("#{tag}"),
                "#",
                None,
                SidebarFilter::Tag(tag.clone()),
                collapsed,
                cx,
            ));
        }

        div()
            .w(theme::sidebar_width())
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .px(if collapsed { theme::s_6() } else { theme::s_8() })
            .pb(theme::s_8())
            .child(
                div()
                    .h(theme::h_bar())
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(theme::s_4())
                    .window_control_area(WindowControlArea::Drag)
                    .when(!collapsed, |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(theme::s_8())
                                .child(
                                    img(brand_logo())
                                        .size(px(22.))
                                        .rounded(theme::r_4()),
                                )
                                .child(
                                    div()
                                        .text_size(theme::fs_14())
                                        .font_weight(theme::FW_STRONG)
                                        .text_color(theme::text())
                                        .child("ArkeRDP"),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("sidebar-toggle-btn")
                            .size(theme::h_ctl_sm())
                            .rounded(theme::r_8())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(theme::fs_13())
                            .text_color(theme::text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_sidebar_action(&ToggleSidebar, window, cx);
                            }))
                            .child(if collapsed { "»" } else { "«" }),
                    ),
            )
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .child(self.side_item("nav-all", "全部主机", "◈", Some(all_count), SidebarFilter::All, collapsed, cx))
                    .child(self.side_item("nav-fav", "收藏夹", "★", Some(fav_count), SidebarFilter::Favorites, collapsed, cx))
                    .child(self.side_item("nav-rec", "最近连接", "◷", Some(recent_count), SidebarFilter::Recent, collapsed, cx))
                    .child(self.side_item("nav-ung", "未分组", "○", Some(ungrouped_count), SidebarFilter::Ungrouped, collapsed, cx))
                    .when(!collapsed, |el| {
                        el.child(
                            div()
                                .mt(theme::s_12())
                                .mb(theme::s_4())
                                .px(theme::s_8())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(theme::type_panel_label(div()).child("主机分组"))
                                .child(
                                    div()
                                        .id("add-group-btn")
                                        .px(theme::s_6())
                                        .py(px(1.))
                                        .rounded(theme::r_4())
                                        .text_size(theme::fs_12())
                                        .text_color(theme::text_muted())
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.hide_all_embedded_sessions();
                                            let inp = cx.new(|cx| TextInput::new("输入分组名称，如：阿里云生产", cx));
                                            inp.update(cx, |i, cx| i.focus(window, cx));
                                            this.group_editing_id = None;
                                            this.group_modal_input = Some(inp);
                                            cx.notify();
                                        }))
                                        .child("+"),
                                ),
                        )
                    })
                    .children(group_rows)
                    .when(!collapsed && !tags.is_empty(), |el| {
                        el.child(
                            div()
                                .mt(theme::s_12())
                                .mb(theme::s_4())
                                .px(theme::s_8())
                                .child(theme::type_panel_label(div()).child("环境标签")),
                        )
                        .children(tag_rows)
                    }),
            )
            .child(hairline_h())
            .child(
                div()
                    .pt(theme::s_6())
                    .flex()
                    .flex_col()
                    .gap(theme::s_2())
                    .child(
                        div()
                            .id("side-import-mru")
                            .h(theme::h_row_side())
                            .px(theme::s_8())
                            .rounded(theme::r_8())
                            .flex()
                            .items_center()
                            .gap(theme::s_8())
                            .text_size(theme::fs_13())
                            .text_color(theme::text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
                            .on_click(cx.listener(|this, _, _, cx| this.import_mru(cx)))
                            .child("⇩")
                            .when(!collapsed, |el| el.child("导入系统历史10条")),
                    )
                    .child(
                        div()
                            .id("side-settings")
                            .h(theme::h_row_side())
                            .px(theme::s_8())
                            .rounded(theme::r_8())
                            .bg(if self.active_view == ActiveView::Settings {
                                theme::list_selection()
                            } else {
                                gpui::Rgba::default()
                            })
                            .flex()
                            .items_center()
                            .gap(theme::s_8())
                            .text_size(theme::fs_13())
                            .text_color(if self.active_view == ActiveView::Settings {
                                theme::signal()
                            } else {
                                theme::text_muted()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.hide_all_embedded_sessions();
                                this.active_view = ActiveView::Settings;
                                cx.notify();
                            }))
                            .child("⚙")
                            .when(!collapsed, |el| el.child("外观与设置")),
                    ),
            )
    }

    fn side_item(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        icon: &'static str,
        count: Option<usize>,
        filter: SidebarFilter,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active = self.active_view == ActiveView::Vault && self.sidebar_filter == filter;
        let id_s = id.into();
        let label_s = label.into();

        div()
            .id(gpui::ElementId::Name(id_s))
            .h(theme::h_row_side())
            .px(theme::s_8())
            .rounded(theme::r_8())
            .bg(if active {
                theme::list_selection()
            } else {
                gpui::Rgba::default()
            })
            .flex()
            .items_center()
            .justify_between()
            .text_size(theme::fs_13())
            .text_color(if active {
                theme::signal()
            } else {
                theme::text_muted()
            })
            .font_weight(if active {
                theme::FW_STRONG
            } else {
                gpui::FontWeight::NORMAL
            })
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.hide_all_embedded_sessions();
                this.sidebar_filter = filter.clone();
                this.active_view = ActiveView::Vault;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .min_w_0()
                    .child(div().w(px(16.)).flex().justify_center().child(icon))
                    .when(!collapsed, |el| {
                        el.child(div().truncate().child(label_s))
                    }),
            )
            .when(!collapsed, |el| {
                el.when_some(count, |el, c| {
                    el.child(
                        div()
                            .font_family(theme::mono_font())
                            .text_size(theme::fs_11())
                            .text_color(theme::text_subtle())
                            .child(c.to_string()),
                    )
                })
            })
            .into_any_element()
    }

    fn side_group_item(
        &self,
        group: ConnectionGroup,
        count: usize,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let filter = SidebarFilter::Group(group.id.clone());
        let active = self.active_view == ActiveView::Vault && self.sidebar_filter == filter;
        let gid_rename = group.id.clone();
        let gname_rename = group.name.clone();
        let gid_del = group.id.clone();
        let gname_del = group.name.clone();

        div()
            .id(gpui::ElementId::Name(format!("grp-{}", group.id).into()))
            .h(theme::h_row_side())
            .px(theme::s_8())
            .rounded(theme::r_8())
            .bg(if active {
                theme::list_selection()
            } else {
                gpui::Rgba::default()
            })
            .flex()
            .items_center()
            .justify_between()
            .gap(theme::s_4())
            .text_size(theme::fs_13())
            .text_color(if active {
                theme::signal()
            } else {
                theme::text_muted()
            })
            .font_weight(if active {
                theme::FW_STRONG
            } else {
                gpui::FontWeight::NORMAL
            })
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.hide_all_embedded_sessions();
                this.sidebar_filter = filter.clone();
                this.active_view = ActiveView::Vault;
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .child(div().w(px(16.)).flex().justify_center().child("▣"))
                    .when(!collapsed, |el| {
                        el.child(div().truncate().child(group.name))
                    }),
            )
            .when(!collapsed, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme::s_2())
                        .flex_shrink_0()
                        .child(
                            div()
                                .id(gpui::ElementId::Name(
                                    format!("grp-ren-{}", gid_rename).into(),
                                ))
                                .size(px(18.))
                                .rounded(theme::r_4())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(theme::fs_11())
                                .text_color(theme::text_subtle())
                                .hover(|s| s.bg(theme::wash_strong()).text_color(theme::text()))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.hide_all_embedded_sessions();
                                    let inp = cx.new(|cx| {
                                        let mut t = TextInput::new("输入新的分组名称", cx);
                                        t.set_text(gname_rename.clone(), cx);
                                        t
                                    });
                                    inp.update(cx, |i, cx| i.focus(window, cx));
                                    this.group_editing_id = Some(gid_rename.clone());
                                    this.group_modal_input = Some(inp);
                                    cx.notify();
                                }))
                                .child("✎"),
                        )
                        .child(
                            div()
                                .id(gpui::ElementId::Name(
                                    format!("grp-del-{}", gid_del).into(),
                                ))
                                .size(px(18.))
                                .rounded(theme::r_4())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(theme::fs_11())
                                .text_color(theme::text_subtle())
                                .hover(|s| {
                                    s.bg(theme::danger_surface()).text_color(theme::danger())
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.store.groups.retain(|g| g.id != gid_del);
                                    for p in &mut this.store.profiles {
                                        if p.group_id.as_deref() == Some(gid_del.as_str()) {
                                            p.group_id = None;
                                        }
                                    }
                                    if this.sidebar_filter == SidebarFilter::Group(gid_del.clone()) {
                                        this.sidebar_filter = SidebarFilter::All;
                                    }
                                    let _ = this.store.save_connections();
                                    this.show_toast(
                                        format!("已删除分组「{gname_del}」（主机已移入未分组）"),
                                        false,
                                        cx,
                                    );
                                    cx.notify();
                                }))
                                .child("×"),
                        )
                        .child(
                            div()
                                .min_w(px(16.))
                                .text_right()
                                .font_family(theme::mono_font())
                                .text_size(theme::fs_11())
                                .text_color(theme::text_subtle())
                                .child(count.to_string()),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_top_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(theme::h_bar())
            .w_full()
            .px(theme::s_8())
            .flex()
            .items_center()
            .justify_between()
            .gap(theme::s_8())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(theme::s_4())
                    .child(self.tab_button(
                        "tab-vault",
                        "主机库",
                        None,
                        self.active_view == ActiveView::Vault,
                        cx.listener(|this, _, _, cx| {
                            this.hide_all_embedded_sessions();
                            this.active_view = ActiveView::Vault;
                            cx.notify();
                        }),
                        None::<fn(&mut Self, &gpui::ClickEvent, &mut Window, &mut Context<Self>)>,
                    ))
                    .children(self.tabs.iter().map(|t| {
                        let tab_id = t.tab_id;
                        let active = self.active_view == ActiveView::RdpTab(tab_id);
                        let state = t.session.lock().as_ref().map(|s| s.state());
                        let dot = match state {
                            Some(RdpSessionState::Connected) => Some(theme::synced()),
                            Some(RdpSessionState::Connecting) => Some(theme::signal()),
                            _ => Some(theme::text_subtle()),
                        };
                        div()
                            .id(("rdp-tab", tab_id))
                            .h(theme::h_ctl_md())
                            .max_w(px(180.))
                            .px(theme::s_8())
                            .rounded(theme::r_8())
                            .bg(if active {
                                theme::paper()
                            } else {
                                gpui::Rgba::default()
                            })
                            .border_1()
                            .border_color(if active {
                                theme::line()
                            } else {
                                gpui::Rgba::default()
                            })
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::wash()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.active_view = ActiveView::RdpTab(tab_id);
                                cx.notify();
                            }))
                            .when_some(dot, |el, c| {
                                el.child(div().size(px(6.)).rounded(theme::R_FULL).bg(c))
                            })
                            .child(
                                div()
                                    .text_size(theme::fs_12())
                                    .font_weight(if active {
                                        theme::FW_STRONG
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .text_color(if active {
                                        theme::text()
                                    } else {
                                        theme::text_muted()
                                    })
                                    .truncate()
                                    .child(t.title.clone()),
                            )
                            .child(
                                div()
                                    .id(("close-tab", tab_id))
                                    .px(theme::s_4())
                                    .rounded(theme::r_4())
                                    .text_size(theme::fs_11())
                                    .text_color(theme::text_subtle())
                                    .hover(|s| s.bg(theme::wash_strong()).text_color(theme::text()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.close_rdp_tab(tab_id, cx);
                                    }))
                                    .child("×"),
                            )
                    }))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .when_some(
                        match &self.update_state {
                            UpdateState::Available(info) => Some(info.tag_name.clone()),
                            _ => None,
                        },
                        |el, tag| {
                            el.child(
                                div()
                                    .id("top-update-pill")
                                    .h(theme::h_ctl_sm())
                                    .px(theme::s_8())
                                    .rounded(theme::R_FULL)
                                    .bg(theme::signal_wash())
                                    .border_1()
                                    .border_color(theme::signal_line())
                                    .text_size(theme::fs_12())
                                    .font_weight(theme::FW_STRONG)
                                    .text_color(theme::signal())
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::wash_strong()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.hide_all_embedded_sessions();
                                        this.active_view = ActiveView::Settings;
                                        cx.notify();
                                    }))
                                    .child(format!("发现更新 {tag}")),
                            )
                        },
                    )
                    .child(div().w(px(230.)).child(self.search_input.clone()))
                    .child(
                        button_secondary("top-palette", "命令面板")
                            .child(keycap("Ctrl+K"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_palette(window, cx);
                            })),
                    )
                    .child(
                        button_primary("top-new", "+ 新建连接").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.open_editor(None, window, cx);
                            },
                        )),
                    )
                    .child(
                        div()
                            .ml(theme::s_4())
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .id("cap-tray")
                                    .w(px(30.))
                                    .h(px(30.))
                                    .rounded(theme::r_4())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(theme::fs_12())
                                    .text_color(theme::text_muted())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.prepare_hide_to_tray(cx);
                                        hide_main_window_to_tray();
                                    }))
                                    .child("▾"),
                            )
                            .child(caption_btn("cap-min", "—", WindowControlArea::Min))
                            .child(caption_btn("cap-max", "□", WindowControlArea::Max))
                            .child(caption_btn_close("cap-close", "×")),
                    ),
            )
    }

    fn tab_button(
        &self,
        id: &'static str,
        label: &'static str,
        _dot: Option<gpui::Rgba>,
        active: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
        _on_close: Option<fn(&mut Self, &gpui::ClickEvent, &mut Window, &mut Context<Self>)>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .h(theme::h_ctl_md())
            .px(theme::s_12())
            .rounded(theme::r_8())
            .bg(if active {
                theme::paper()
            } else {
                gpui::Rgba::default()
            })
            .border_1()
            .border_color(if active {
                theme::line()
            } else {
                gpui::Rgba::default()
            })
            .flex()
            .items_center()
            .text_size(theme::fs_13())
            .font_weight(if active {
                theme::FW_STRONG
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(if active {
                theme::text()
            } else {
                theme::text_muted()
            })
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()))
            .on_click(on_click)
            .child(label)
    }

    fn render_vault(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.search_input.read(cx).text().to_owned();
        let items: Vec<ConnectionProfile> = filter_and_sort(
            &self.store.profiles,
            &self.statuses,
            &self.sidebar_filter,
            self.status_filter,
            &query,
            self.sort_field,
            self.sort_order,
        )
        .into_iter()
        .cloned()
        .collect();

        let online_count = self
            .store
            .profiles
            .iter()
            .filter(|p| {
                matches!(
                    self.statuses.get(&p.id).map(|s| s.latency),
                    Some(LatencyState::Online(_))
                )
            })
            .count();
        let offline_count = self
            .store
            .profiles
            .iter()
            .filter(|p| {
                matches!(
                    self.statuses.get(&p.id).map(|s| s.latency),
                    Some(LatencyState::Offline)
                )
            })
            .count();

        let selected = self
            .selected_profile_id
            .as_ref()
            .and_then(|id| self.store.profiles.iter().find(|p| &p.id == id))
            .cloned();

        let layout = self.store.settings.view_layout;
        let title = self.active_filter_title();
        let count_label = format!("已保存 {} 台（无 10 条限制）", items.len());
        let mut list_rows = Vec::new();
        let mut grid_cards = Vec::new();
        if !items.is_empty() {
            match layout {
                ViewLayout::List => {
                    for (ix, p) in items.iter().enumerate() {
                        list_rows.push(self.render_list_row(ix, p, cx));
                    }
                }
                ViewLayout::Grid => {
                    for (ix, p) in items.iter().enumerate() {
                        grid_cards.push(self.render_grid_card(ix, p, cx));
                    }
                }
            }
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(theme::s_20())
                    .py(theme::s_12())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(theme::s_12())
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(theme::s_12())
                            .child(theme::type_window_title(div()).child(title))
                            .child(theme::type_caption(div()).child(count_label)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .child(
                                button_ghost("btn-sort", self.sort_label())
                                    .on_click(cx.listener(|this, _, _, cx| this.cycle_sort(cx))),
                            )
                            .child(
                                button_ghost(
                                    "btn-layout",
                                    if layout == ViewLayout::List {
                                        "视图：列表"
                                    } else {
                                        "视图：卡片"
                                    },
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.store.settings.view_layout = match this.store.settings.view_layout {
                                        ViewLayout::List => ViewLayout::Grid,
                                        ViewLayout::Grid => ViewLayout::List,
                                    };
                                    let _ = this.store.save_settings();
                                    cx.notify();
                                })),
                            )
                            .child(
                                button_secondary("btn-dedup", "一键去重")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.deduplicate_connections(cx);
                                    })),
                            )
                            .child(
                                button_secondary("btn-probe", "测速 F5")
                                    .on_click(cx.listener(|this, _, _, cx| this.run_probe_all(cx))),
                            )
                            .child(
                                button_secondary("btn-import-rdp", "导入 .rdp")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.import_rdp_files(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .px(theme::s_20())
                    .pb(theme::s_8())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .child(self.status_filter_chip(
                                "sf-all",
                                format!("全部 ({})", self.store.profiles.len()),
                                StatusFilter::All,
                                cx,
                            ))
                            .child(self.status_filter_chip(
                                "sf-hide-off",
                                "隐藏离线".to_owned(),
                                StatusFilter::HideOffline,
                                cx,
                            ))
                            .child(self.status_filter_chip(
                                "sf-online",
                                format!("仅在线 ({online_count})"),
                                StatusFilter::OnlineOnly,
                                cx,
                            ))
                            .child(self.status_filter_chip(
                                "sf-offline",
                                format!("仅离线 ({offline_count})"),
                                StatusFilter::OfflineOnly,
                                cx,
                            )),
                    )
                    .when_some(
                        match &self.sidebar_filter {
                            SidebarFilter::Group(gid) => self
                                .store
                                .groups
                                .iter()
                                .find(|g| g.id == *gid)
                                .cloned(),
                            _ => None,
                        },
                        |el, grp| {
                            let grp_rename = grp.clone();
                            let gid_del = grp.id.clone();
                            let gname_del = grp.name.clone();
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(theme::s_6())
                                    .child(button_ghost("grp-rename-btn", "重命名分组").on_click(
                                        cx.listener(move |this, _, window, cx| {
                                            this.hide_all_embedded_sessions();
                                            let inp = cx.new(|cx| {
                                                let mut t = TextInput::new("输入新的分组名称", cx);
                                                t.set_text(grp_rename.name.clone(), cx);
                                                t
                                            });
                                            inp.update(cx, |i, cx| i.focus(window, cx));
                                            this.group_editing_id = Some(grp_rename.id.clone());
                                            this.group_modal_input = Some(inp);
                                            cx.notify();
                                        }),
                                    ))
                                    .child(button_danger("grp-delete-btn", "删除分组").on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.store.groups.retain(|g| g.id != gid_del);
                                            for p in &mut this.store.profiles {
                                                if p.group_id.as_deref() == Some(gid_del.as_str()) {
                                                    p.group_id = None;
                                                }
                                            }
                                            this.sidebar_filter = SidebarFilter::All;
                                            let _ = this.store.save_connections();
                                            this.show_toast(
                                                format!("已删除分组「{gname_del}」（主机已移入未分组）"),
                                                false,
                                                cx,
                                            );
                                            cx.notify();
                                        }),
                                    )),
                            )
                        },
                    ),
            )
            .child(hairline_h())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("vault-list-scroll")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .p(theme::s_12())
                            .when(items.is_empty(), |el| {
                                el.child(self.render_empty_state(cx))
                            })
                            .when(!list_rows.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(theme::s_4())
                                        .children(list_rows),
                                )
                            })
                            .when(!grid_cards.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(theme::s_8())
                                        .children(grid_cards),
                                )
                            }),
                    )
                    .when_some(selected, |el, prof| {
                        el.child(hairline_v()).child(self.render_inspector(&prof, cx))
                    }),
            )
    }

    fn status_filter_chip(
        &self,
        id: &'static str,
        label: String,
        filter: StatusFilter,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active = self.status_filter == filter;
        div()
            .id(id)
            .h(theme::h_ctl_xs())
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
            .font_weight(if active {
                theme::FW_STRONG
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(if active {
                theme::signal()
            } else {
                theme::text_muted()
            })
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.status_filter = filter;
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn render_empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .py(px(72.))
            .flex()
            .flex_col()
            .items_center()
            .gap(theme::s_12())
            .child(
                div()
                    .size(px(48.))
                    .rounded(theme::r_12())
                    .bg(theme::wash())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(theme::fs_20())
                    .text_color(theme::text_subtle())
                    .child("⌘"),
            )
            .child(theme::type_page_section(div()).child("暂无匹配的远程桌面连接"))
            .child(theme::type_caption(div()).child("可新建连接、导入系统注册表现有记录或导入 .rdp 文件"))
            .child(
                div()
                    .mt(theme::s_4())
                    .flex()
                    .gap(theme::s_8())
                    .child(
                        button_primary("empty-new", "+ 新建连接").on_click(cx.listener(
                            |this, _, window, cx| this.open_editor(None, window, cx),
                        )),
                    )
                    .child(
                        button_secondary("empty-mru", "导入系统历史 10 条")
                            .on_click(cx.listener(|this, _, _, cx| this.import_mru(cx))),
                    ),
            )
    }

    fn render_list_row(
        &self,
        ix: usize,
        p: &ConnectionProfile,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let is_sel = self.selected_profile_id.as_deref() == Some(p.id.as_str());
        let latency = self
            .statuses
            .get(&p.id)
            .map_or(LatencyState::Unknown, |s| s.latency);
        let group_name = p
            .group_id
            .as_ref()
            .and_then(|gid| self.store.groups.iter().find(|g| &g.id == gid))
            .map(|g| g.name.clone());

        let pid_click = p.id.clone();
        let pid_embed = p.id.clone();
        let pid_mstsc = p.id.clone();
        let prof_edit = p.clone();

        div()
            .id(("conn-row", ix))
            .min_h(theme::h_row_list())
            .px(theme::s_12())
            .py(theme::s_6())
            .rounded(theme::r_8())
            .bg(if is_sel {
                theme::list_selection()
            } else {
                gpui::Rgba::default()
            })
            .border_1()
            .border_color(if is_sel {
                theme::signal_line()
            } else {
                gpui::Rgba::default()
            })
            .hover(|s| s.bg(theme::wash()))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_between()
            .gap(theme::s_12())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    this.selected_profile_id = Some(pid_click.clone());
                    if ev.click_count >= 2 {
                        this.connect_profile(&pid_click, None, window, cx);
                    } else {
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(theme::fs_13())
                            .text_color(if p.favorite {
                                theme::signal()
                            } else {
                                theme::text_subtle()
                            })
                            .child(if p.favorite { "★" } else { "☆" }),
                    )
                    .child(
                        div()
                            .w(px(190.))
                            .text_size(theme::fs_14())
                            .font_weight(theme::FW_STRONG)
                            .text_color(theme::text())
                            .truncate()
                            .child(p.name.clone()),
                    )
                    .child(
                        div()
                            .w(px(170.))
                            .font_family(theme::mono_font())
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .truncate()
                            .child(p.target_address()),
                    )
                    .child(
                        div()
                            .w(px(120.))
                            .text_size(theme::fs_12())
                            .text_color(theme::text_subtle())
                            .truncate()
                            .child(if p.username.is_empty() {
                                "未填用户".to_owned()
                            } else {
                                p.qualified_username()
                            }),
                    )
                    .when_some(group_name, |el, gn| el.child(tag_chip(gn)))
                    .when(p.has_saved_password, |el| el.child(tag_chip("已存凭据"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .child(latency_pill(latency))
                    .child(
                        button_ghost(("row-embed", ix), "内嵌").on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.connect_profile(&pid_embed, Some(DisplayMode::Embedded), window, cx);
                            },
                        )),
                    )
                    .child(
                        button_ghost(("row-mstsc", ix), "mstsc").on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.connect_profile(
                                    &pid_mstsc,
                                    Some(DisplayMode::ExternalMstsc),
                                    window,
                                    cx,
                                );
                            },
                        )),
                    )
                    .child(
                        button_ghost(("row-edit", ix), "编辑").on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.open_editor(Some(prof_edit.clone()), window, cx);
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    fn render_grid_card(
        &self,
        ix: usize,
        p: &ConnectionProfile,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let is_sel = self.selected_profile_id.as_deref() == Some(p.id.as_str());
        let latency = self
            .statuses
            .get(&p.id)
            .map_or(LatencyState::Unknown, |s| s.latency);
        let pid_click = p.id.clone();
        let pid_embed = p.id.clone();
        let pid_mstsc = p.id.clone();

        div()
            .id(("conn-card", ix))
            .w(px(264.))
            .rounded(theme::r_8())
            .bg(if is_sel {
                theme::list_selection()
            } else {
                theme::card()
            })
            .border_1()
            .border_color(if is_sel {
                theme::signal_line()
            } else {
                theme::line()
            })
            .p(theme::s_12())
            .hover(|s| s.bg(theme::wash()))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(theme::s_8())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    this.selected_profile_id = Some(pid_click.clone());
                    if ev.click_count >= 2 {
                        this.connect_profile(&pid_click, None, window, cx);
                    } else {
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(theme::s_6())
                    .child(
                        div()
                            .text_size(theme::fs_14())
                            .font_weight(theme::FW_STRONG)
                            .text_color(theme::text())
                            .truncate()
                            .child(p.name.clone()),
                    )
                    .child(latency_pill(latency)),
            )
            .child(theme::type_mono(div()).truncate().child(p.target_address()))
            .child(
                theme::type_caption(div())
                    .truncate()
                    .child(if p.username.is_empty() {
                        "未指定用户名".to_owned()
                    } else {
                        p.qualified_username()
                    }),
            )
            .child(
                div()
                    .pt(theme::s_4())
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .child(
                        button_primary(("card-embed", ix), "内嵌连接")
                            .h(theme::h_ctl_sm())
                            .flex_1()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.connect_profile(&pid_embed, Some(DisplayMode::Embedded), window, cx);
                            })),
                    )
                    .child(
                        button_secondary(("card-mstsc", ix), "mstsc")
                            .h(theme::h_ctl_sm())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.connect_profile(
                                    &pid_mstsc,
                                    Some(DisplayMode::ExternalMstsc),
                                    window,
                                    cx,
                                );
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_inspector(&self, p: &ConnectionProfile, cx: &mut Context<Self>) -> impl IntoElement {
        let latency = self
            .statuses
            .get(&p.id)
            .map_or(LatencyState::Unknown, |s| s.latency);
        let pid_fav = p.id.clone();
        let pid_embed = p.id.clone();
        let pid_mstsc = p.id.clone();
        let pid_full = p.id.clone();
        let pid_del = p.id.clone();
        let p_edit = p.clone();
        let p_exp = p.clone();

        let mut group_chips = Vec::with_capacity(self.store.groups.len() + 2);
        group_chips.push(self.inspector_group_chip(
            p.id.clone(),
            None,
            "未分组".to_owned(),
            p.group_id.is_none(),
            cx,
        ));
        for g in &self.store.groups {
            let active = p.group_id.as_deref() == Some(g.id.as_str());
            group_chips.push(self.inspector_group_chip(
                p.id.clone(),
                Some(g.id.clone()),
                g.name.clone(),
                active,
                cx,
            ));
        }

        div()
            .id("inspector-scroll")
            .w(px(304.))
            .h_full()
            .flex_shrink_0()
            .overflow_y_scroll()
            .p(theme::s_16())
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .min_w_0()
                            .child(
                                div()
                                    .id("ins-fav-toggle")
                                    .px(theme::s_4())
                                    .py(px(2.))
                                    .rounded(theme::r_4())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::wash()))
                                    .text_size(theme::fs_14())
                                    .text_color(if p.favorite {
                                        theme::signal()
                                    } else {
                                        theme::text_subtle()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(prof) = this
                                            .store
                                            .profiles
                                            .iter_mut()
                                            .find(|x| x.id == pid_fav)
                                        {
                                            prof.favorite = !prof.favorite;
                                            let _ = this.store.save_connections();
                                            cx.notify();
                                        }
                                    }))
                                    .child(if p.favorite { "★" } else { "☆" }),
                            )
                            .child(theme::type_dialog_title(div()).truncate().child(p.name.clone())),
                    )
                    .child(latency_pill(latency)),
            )
            .child(
                section_card()
                    .flex()
                    .flex_col()
                    .gap(theme::s_8())
                    .child(info_pair("地址", p.target_address(), true))
                    .child(info_pair(
                        "用户",
                        if p.username.is_empty() {
                            "未配置".to_owned()
                        } else {
                            p.qualified_username()
                        },
                        false,
                    ))
                    .child(info_pair(
                        "凭据",
                        if p.has_saved_password {
                            "DPAPI 已加密保存".to_owned()
                        } else {
                            "连接时手动输入".to_owned()
                        },
                        false,
                    ))
                    .child(info_pair("分辨率", p.resolution.label(), false))
                    .child(info_pair("连接次数", p.use_count.to_string(), true)),
            )
            .child(
                section_card()
                    .flex()
                    .flex_col()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(theme::type_card_heading(div()).child("所属分组"))
                            .child(
                                div()
                                    .id("ins-new-group")
                                    .px(theme::s_6())
                                    .py(px(1.))
                                    .rounded(theme::r_4())
                                    .text_size(theme::fs_11())
                                    .text_color(theme::signal())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::wash()))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.hide_all_embedded_sessions();
                                        let inp = cx.new(|cx| {
                                            TextInput::new("输入分组名称，如：阿里云生产", cx)
                                        });
                                        inp.update(cx, |i, cx| i.focus(window, cx));
                                        this.group_editing_id = None;
                                        this.group_modal_input = Some(inp);
                                        cx.notify();
                                    }))
                                    .child("+ 新建分组"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(theme::s_6())
                            .children(group_chips),
                    ),
            )
            .when(!p.tags.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(theme::s_4())
                        .children(p.tags.iter().map(|t| tag_chip(format!("#{t}")))),
                )
            })
            .when(!p.notes.is_empty(), |el| {
                el.child(
                    section_card()
                        .child(theme::type_card_heading(div()).child("备注"))
                        .child(div().mt(theme::s_4()).text_size(theme::fs_12()).text_color(theme::text_muted()).child(p.notes.clone())),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::s_6())
                    .child(
                        button_primary("ins-embed", "内嵌多标签连接")
                            .w_full()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.connect_profile(&pid_embed, Some(DisplayMode::Embedded), window, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(theme::s_6())
                            .child(
                                button_secondary("ins-mstsc", "mstsc 窗口")
                                    .flex_1()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.connect_profile(
                                            &pid_mstsc,
                                            Some(DisplayMode::ExternalMstsc),
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .child(
                                button_secondary("ins-full", "全屏 mstsc")
                                    .flex_1()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.connect_profile(
                                            &pid_full,
                                            Some(DisplayMode::Fullscreen),
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
            .child(hairline_h())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        button_ghost("ins-edit", "编辑配置").on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_editor(Some(p_edit.clone()), window, cx);
                            },
                        )),
                    )
                    .child(
                        button_ghost("ins-export", "导出 .rdp").on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.export_profile_rdp(&p_exp, window, cx);
                            },
                        )),
                    )
                    .child(
                        button_danger("ins-del", "删除").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.delete_profile(&pid_del, cx);
                            },
                        )),
                    ),
            )
    }

    fn inspector_group_chip(
        &self,
        profile_id: String,
        target_gid: Option<String>,
        label: String,
        active: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let chip_id = format!("ins-grp-{}", target_gid.as_deref().unwrap_or("none"));
        let label_toast = label.clone();
        div()
            .id(gpui::ElementId::Name(chip_id.into()))
            .h(theme::h_ctl_xs())
            .px(theme::s_8())
            .rounded(theme::r_8())
            .bg(if active {
                theme::signal_wash()
            } else {
                theme::surface()
            })
            .border_1()
            .border_color(if active {
                theme::signal_line()
            } else {
                theme::line()
            })
            .text_size(theme::fs_12())
            .font_weight(if active {
                theme::FW_STRONG
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(if active {
                theme::signal()
            } else {
                theme::text_muted()
            })
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|s| s.bg(theme::wash()))
            .on_click(cx.listener(move |this, _, _, cx| {
                let mut changed_name = None;
                if let Some(prof) = this
                    .store
                    .profiles
                    .iter_mut()
                    .find(|x| x.id == profile_id)
                {
                    prof.group_id = target_gid.clone();
                    changed_name = Some(prof.name.clone());
                }
                if let Some(name) = changed_name {
                    let _ = this.store.save_connections();
                    this.show_toast(format!("已将 {name} 移至「{label_toast}」"), false, cx);
                    cx.notify();
                }
            }))
            .child(label)
            .into_any_element()
    }

    fn render_rdp_tab(&mut self, tab_id: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(tab) = self.tabs.iter().find(|t| t.tab_id == tab_id) else {
            return div().child("会话已关闭").into_any_element();
        };

        let title = tab.title.clone();
        let subtitle = tab.subtitle.clone();
        let pid = tab.profile_id.clone();
        let data_dir = self.store.data_dir().to_path_buf();
        let session_arc = tab.session.clone();
        let pending_arc = tab.pending_connect.clone();
        let error_arc = tab.last_error.clone();
        let overlay_open = self.has_overlay();

        let state_text = {
            let mut guard = session_arc.lock();
            if let Some(sess) = guard.as_mut() {
                match sess.poll_state() {
                    RdpSessionState::Connected => "已连接",
                    RdpSessionState::Connecting => "连接中...",
                    RdpSessionState::Disconnected => "已断开",
                    RdpSessionState::Failed => "连接失败",
                }
            } else if error_arc.lock().is_some() {
                "连接失败"
            } else {
                "初始化 ActiveX..."
            }
        };
        let err_msg = error_arc.lock().clone();

        let pid_pop = pid.clone();
        let profile_for_reconnect = self
            .store
            .profiles
            .iter()
            .find(|p| p.id == pid)
            .cloned();

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(38.))
                    .px(theme::s_12())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_8())
                            .child(theme::type_nav_group(div()).child(title))
                            .child(theme::type_mono(div()).child(subtitle))
                            .child(tag_chip(state_text)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::s_6())
                            .child(
                                button_ghost("rdp-fullscreen", "全屏").on_click(
                                    cx.listener({
                                        let sess_fs = session_arc.clone();
                                        move |_, _, _, _| {
                                            if let Some(s) = sess_fs.lock().as_mut() {
                                                s.set_fullscreen(true);
                                            }
                                        }
                                    }),
                                ),
                            )
                            .child(
                                button_ghost("rdp-popout", "弹出 mstsc 窗口").on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.connect_profile(
                                            &pid_pop,
                                            Some(DisplayMode::ExternalMstsc),
                                            window,
                                            cx,
                                        );
                                    }),
                                ),
                            )
                            .when_some(profile_for_reconnect, |el, prof| {
                                let sess_rc = session_arc.clone();
                                let pend_rc = pending_arc.clone();
                                let err_rc = error_arc.clone();
                                el.child(button_ghost("rdp-reconn", "重连").on_click(
                                    cx.listener(move |_, _, window, cx| {
                                        if let Some(mut old) = sess_rc.lock().take() {
                                            old.disconnect();
                                        }
                                        *err_rc.lock() = None;
                                        *pend_rc.lock() = Some(prof.clone());
                                        window.refresh();
                                        cx.notify();
                                    }),
                                ))
                            })
                            .child(button_danger("rdp-close", "断开").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.close_rdp_tab(tab_id, cx);
                                },
                            ))),
                    ),
            )
            .child(hairline_h())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .when_some(err_msg, |el, msg| {
                        el.child(
                            div()
                                .p(theme::s_24())
                                .text_size(theme::fs_13())
                                .text_color(theme::danger())
                                .child(format!("内嵌 RDP 初始化失败：{msg}（可使用右上角“弹出 mstsc 窗口”）")),
                        )
                    })
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, window, _| {
                                let scale = window.scale_factor();
                                let x = (f32::from(bounds.origin.x) * scale).round() as i32;
                                let y = (f32::from(bounds.origin.y) * scale).round() as i32;
                                let w = (f32::from(bounds.size.width) * scale).round() as i32;
                                let h = (f32::from(bounds.size.height) * scale).round() as i32;
                                let hwnd_raw = window_hwnd_raw(window);

                                if w >= 200 && h >= 150
                                    && let Some(prof) = pending_arc.lock().take()
                                {
                                    match EmbeddedRdpSession::connect(
                                        hwnd_raw, &data_dir, &prof, x, y, w, h,
                                    ) {
                                        Ok(sess) => {
                                            *session_arc.lock() = Some(sess);
                                        }
                                        Err(e) => {
                                            *error_arc.lock() = Some(e.to_string());
                                        }
                                    }
                                }
                                if let Some(sess) = session_arc.lock().as_mut() {
                                    sess.set_bounds(x, y, w, h, !overlay_open);
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
            .into_any_element()
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.store.settings.clone();

        div()
            .id("settings-scroll")
            .size_full()
            .overflow_y_scroll()
            .p(theme::s_24())
            .flex()
            .flex_col()
            .gap(theme::s_20())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(theme::type_page_title(div()).child("外观与设置"))
                    .child(
                        button_secondary("settings-back", "返回主机库").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.active_view = ActiveView::Vault;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                section_card()
                    .max_w(px(720.))
                    .flex()
                    .flex_col()
                    .gap(theme::s_12())
                    .child(theme::type_page_section(div()).child("主题与材质（复刻 Arke）"))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(theme::s_8())
                            .child(self.theme_btn(ThemeMode::System, "跟随系统", cx))
                            .child(self.theme_btn(ThemeMode::Light, "浅色 Light", cx))
                            .child(self.theme_btn(ThemeMode::Dark, "深色 Dark", cx))
                            .child(self.theme_btn(ThemeMode::DarkGray, "深灰 Dark Gray", cx)),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(theme::type_dense(div()).child("Windows 11 Mica 材质背景"))
                                    .child(theme::type_caption(div()).child("重启应用生效，让侧栏与顶栏透出桌面壁纸色调")),
                            )
                            .child(toggle_pill("set-mica", s.use_mica).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.store.settings.use_mica = !this.store.settings.use_mica;
                                    theme::set_mica(this.store.settings.use_mica);
                                    let _ = this.store.save_settings();
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(theme::s_6())
                            .child(theme::type_card_heading(div()).child("列表密度"))
                            .child(
                                div()
                                    .flex()
                                    .gap(theme::s_8())
                                    .child(self.density_btn(Density::Compact, "紧凑", cx))
                                    .child(self.density_btn(Density::Standard, "标准", cx))
                                    .child(self.density_btn(Density::Comfortable, "舒适", cx)),
                            ),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(theme::s_6())
                            .child(theme::type_card_heading(div()).child("强调色（Signal）"))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(theme::s_8())
                                    .children(theme::ACCENT_PRESETS.iter().enumerate().map(
                                        |(ix, (name, rgb))| {
                                            let active = s.accent_rgb.unwrap_or(theme::ARKE_ACCENT) == *rgb;
                                            let color = gpui::Rgba {
                                                r: ((*rgb >> 16) & 0xff) as f32 / 255.,
                                                g: ((*rgb >> 8) & 0xff) as f32 / 255.,
                                                b: (*rgb & 0xff) as f32 / 255.,
                                                a: 1.,
                                            };
                                            let rgb_val = *rgb;
                                            div()
                                                .id(("accent-swatch", ix))
                                                .px(theme::s_8())
                                                .h(theme::h_ctl_sm())
                                                .rounded(theme::r_8())
                                                .bg(if active {
                                                    theme::signal_wash()
                                                } else {
                                                    theme::surface()
                                                })
                                                .border_1()
                                                .border_color(if active {
                                                    theme::signal_line()
                                                } else {
                                                    theme::line()
                                                })
                                                .flex()
                                                .items_center()
                                                .gap(theme::s_6())
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let opt = if rgb_val == theme::ARKE_ACCENT {
                                                        None
                                                    } else {
                                                        Some(rgb_val)
                                                    };
                                                    this.store.settings.accent_rgb = opt;
                                                    theme::set_accent(opt);
                                                    let _ = this.store.save_settings();
                                                    cx.notify();
                                                }))
                                                .child(
                                                    div()
                                                        .size(px(12.))
                                                        .rounded(theme::R_FULL)
                                                        .bg(color),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(theme::fs_12())
                                                        .text_color(theme::text())
                                                        .child(*name),
                                                )
                                        },
                                    )),
                            ),
                    ),
            )
            .child(
                section_card()
                    .max_w(px(720.))
                    .flex()
                    .flex_col()
                    .gap(theme::s_12())
                    .child(theme::type_page_section(div()).child("连接与凭据"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(theme::type_dense(div()).child("启动时自动探测所有主机 3389 延迟"))
                            .child(toggle_pill("set-probe", s.probe_on_startup).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.store.settings.probe_on_startup =
                                        !this.store.settings.probe_on_startup;
                                    let _ = this.store.save_settings();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(theme::type_dense(div()).child("同步保存密码到 Windows 凭据管理器 (TERMSRV)"))
                            .child(toggle_pill("set-cred", s.auto_sync_windows_credman).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.store.settings.auto_sync_windows_credman =
                                        !this.store.settings.auto_sync_windows_credman;
                                    let _ = this.store.save_settings();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(theme::type_dense(div()).child("关闭窗口时常驻系统托盘"))
                                    .child(theme::type_caption(div()).child("开启后点击右上角 × 会最小化到右下角托盘并释放内存，右键托盘可彻底退出")),
                            )
                            .child(toggle_pill("set-tray", s.close_to_tray).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.store.settings.close_to_tray =
                                        !this.store.settings.close_to_tray;
                                    set_close_to_tray(this.store.settings.close_to_tray);
                                    let _ = this.store.save_settings();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(hairline_h())
                    .child(info_pair(
                        "数据存储目录",
                        self.store.data_dir().display().to_string(),
                        true,
                    )),
            )
            .child(self.render_update_card(cx))
    }

    fn render_update_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (status_text, is_err, available_info) = match &self.update_state {
            UpdateState::Idle => ("启动时自动检查 GitHub Releases 更新".to_owned(), false, None),
            UpdateState::Checking => ("正在检查 GitHub 最新版本...".to_owned(), false, None),
            UpdateState::UpToDate(tag) => (format!("当前已是最新版本（{tag}）"), false, None),
            UpdateState::NoReleases => (
                "仓库尚无已发布 Release（推送 v* 标签即可自动构建发布）".to_owned(),
                false,
                None,
            ),
            UpdateState::Downloading => ("正在下载新版本安装包并准备重启...".to_owned(), false, None),
            UpdateState::Error(e) => (format!("检查/更新失败：{e}"), true, None),
            UpdateState::Available(info) => (
                format!(
                    "发现新版本 {}（{} · {:.1} MB）",
                    info.tag_name,
                    info.asset_name,
                    info.asset_size as f64 / (1024.0 * 1024.0)
                ),
                false,
                Some(info.clone()),
            ),
        };

        section_card()
            .max_w(px(720.))
            .flex()
            .flex_col()
            .gap(theme::s_12())
            .child(theme::type_page_section(div()).child("版本与 GitHub 在线更新"))
            .child(info_pair("当前版本", format!("v{CURRENT_VERSION}"), true))
            .child(info_pair(
                "托管仓库",
                "github.com/mrzhangpng/arkerdp".to_owned(),
                true,
            ))
            .child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(if is_err {
                        theme::danger()
                    } else if available_info.is_some() {
                        theme::signal()
                    } else {
                        theme::text_muted()
                    })
                    .child(status_text),
            )
            .when_some(
                available_info.as_ref().filter(|i| !i.notes.trim().is_empty()),
                |el, info| {
                    el.child(
                        div()
                            .p(theme::s_8())
                            .rounded(theme::r_8())
                            .bg(theme::surface())
                            .border_1()
                            .border_color(theme::line())
                            .text_size(theme::fs_12())
                            .text_color(theme::text_muted())
                            .child(info.notes.chars().take(240).collect::<String>()),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .when_some(available_info, |el, info| {
                        let url = info.download_url.clone();
                        el.child(
                            button_primary("upd-download", "立即下载并重启更新").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.start_download_update(url.clone(), cx);
                                }),
                            ),
                        )
                    })
                    .child(
                        button_secondary("upd-check", "检查更新").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.check_updates(false, cx);
                            },
                        )),
                    )
                    .child(button_ghost("upd-open-gh", "打开 GitHub Releases").on_click(
                        |_, _, _| {
                            let _ = std::process::Command::new("cmd")
                                .args(["/c", "start", "", REPO_RELEASES_URL])
                                .spawn();
                        },
                    )),
            )
    }

    fn theme_btn(&self, mode: ThemeMode, label: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.store.settings.theme == mode;
        div()
            .id(gpui::ElementId::Name(format!("theme-{label}").into()))
            .h(theme::h_ctl())
            .px(theme::s_12())
            .rounded(theme::r_8())
            .bg(if active {
                theme::signal_wash()
            } else {
                theme::surface()
            })
            .border_1()
            .border_color(if active {
                theme::signal_line()
            } else {
                theme::line()
            })
            .text_size(theme::fs_13())
            .text_color(if active {
                theme::signal()
            } else {
                theme::text()
            })
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.store.settings.theme = mode;
                this.sync_theme(window);
                let _ = this.store.save_settings();
                cx.notify();
            }))
            .child(label)
    }

    fn density_btn(&self, density: Density, label: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.store.settings.density == density;
        div()
            .id(gpui::ElementId::Name(format!("dens-{label}").into()))
            .h(theme::h_ctl_sm())
            .px(theme::s_12())
            .rounded(theme::r_8())
            .bg(if active {
                theme::signal_wash()
            } else {
                theme::surface()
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
                theme::text()
            })
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.store.settings.density = density;
                theme::set_density(density);
                let _ = this.store.save_settings();
                cx.notify();
            }))
            .child(label)
    }

    fn render_group_modal(
        &self,
        input: Entity<TextInput>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_rename = self.group_editing_id.is_some();
        let editing_id = self.group_editing_id.clone();

        div()
            .id("group-modal-veil")
            .absolute()
            .inset_0()
            .bg(theme::veil())
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(360.))
                    .rounded(theme::r_12())
                    .bg(theme::overlay())
                    .border_1()
                    .border_color(theme::line_strong())
                    .shadow_lg()
                    .p(theme::s_20())
                    .flex()
                    .flex_col()
                    .gap(theme::s_12())
                    .child(
                        theme::type_dialog_title(div()).child(if is_rename {
                            "重命名主机分组"
                        } else {
                            "新建主机分组"
                        }),
                    )
                    .child(input.clone())
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(theme::s_8())
                            .child(button_secondary("grp-cancel", "取消").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.group_modal_input = None;
                                    this.group_editing_id = None;
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                },
                            )))
                            .child(
                                button_primary("grp-create", if is_rename { "保存" } else { "创建" })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let name = input.read(cx).text().trim().to_owned();
                                        if !name.is_empty() {
                                            if let Some(ref gid) = editing_id {
                                                if let Some(g) =
                                                    this.store.groups.iter_mut().find(|g| &g.id == gid)
                                                {
                                                    g.name = name;
                                                }
                                                let _ = this.store.save_connections();
                                            } else {
                                                let gid = AppStore::next_id("grp");
                                                this.store.groups.push(ConnectionGroup {
                                                    id: gid.clone(),
                                                    name,
                                                    color_hex: None,
                                                    order: this.store.groups.len() as i32,
                                                });
                                                let _ = this.store.save_connections();
                                                this.sidebar_filter = SidebarFilter::Group(gid);
                                            }
                                        }
                                        this.group_modal_input = None;
                                        this.group_editing_id = None;
                                        window.focus(&this.focus_handle, cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }
}

fn info_pair(label: &'static str, value: String, mono: bool) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme::s_8())
        .child(theme::type_caption(div()).child(label))
        .child(if mono {
            theme::type_mono(div()).truncate().child(value)
        } else {
            theme::type_dense(div()).truncate().child(value)
        })
}

fn caption_btn(id: &'static str, label: &'static str, area: WindowControlArea) -> impl IntoElement {
    div()
        .id(id)
        .w(px(34.))
        .h(px(30.))
        .rounded(theme::r_4())
        .window_control_area(area)
        .flex()
        .items_center()
        .justify_center()
        .text_size(theme::fs_13())
        .text_color(theme::text_muted())
        .hover(|s| s.bg(theme::wash()).text_color(theme::text()))
        .child(label)
}

fn caption_btn_close(id: &'static str, label: &'static str) -> impl IntoElement {
    div()
        .id(id)
        .w(px(34.))
        .h(px(30.))
        .rounded(theme::r_4())
        .window_control_area(WindowControlArea::Close)
        .flex()
        .items_center()
        .justify_center()
        .text_size(theme::fs_14())
        .text_color(theme::text_muted())
        .hover(|s| s.bg(theme::danger()).text_color(theme::on_signal()))
        .child(label)
}

fn brand_logo() -> Arc<Image> {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    LOGO.get_or_init(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../assets/arkerdp.png").to_vec(),
        ))
    })
    .clone()
}

fn window_hwnd_raw(window: &Window) -> isize {
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win32) = handle.as_raw()
    {
        return win32.hwnd.get();
    }
    0
}
