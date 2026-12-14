//! Native Iced 0.14 desktop UI for WowRust (v0.5.0 expansion-themed redesign).

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::alignment::{Horizontal, Vertical};
use iced::futures::SinkExt;
use iced::stream;
use iced::widget::{
    button, checkbox, column, container, image, pick_list, progress_bar, row, scrollable, space,
    stack, text, text_input,
};
use iced::{ContentFit, Element, Length, Task, Theme};

use crate::db::{
    AddonActivity, AppSettingsSnapshot, Database, InstalledAddon, SETTING_CLOSE_TO_TRAY,
    SETTING_CURSEFORGE_API_KEY, SETTING_DEFAULT_CHANNEL, SETTING_GITHUB_TOKEN, SETTING_SHOW_BG_ART,
    SETTING_VIEW_MODE, SETTING_WAGO_API_KEY, SETTING_WOW_BASE_PATH, WowInstallation,
};
use crate::images::{self, DecodedImage};
use crate::ops::{self, AddonDetailData, AddonTransferStage, AppSnapshot};
use crate::paths::AppPaths;
use crate::providers::github::GitHubClient;
use crate::providers::{ProviderKind, ReleaseChannel, RemoteAddon};
use crate::tray::{self, TrayAction};
use crate::ui::icons::{self, Icon};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ExpansionTheme, ThemePalette};
use crate::updater::{self, AppUpdateEvent, PendingUpdate};
use crate::wow::client_icon;

const LOGO_PNG: &[u8] = include_bytes!("../../assets/wowrust.png");
const BG_MIDNIGHT_JPG: &[u8] = include_bytes!("../../assets/bg_midnight.jpg");
const BG_FOREVER_JPG: &[u8] = include_bytes!("../../assets/bg_forever.jpg");
const BG_CLASSIC_JPG: &[u8] = include_bytes!("../../assets/bg_classic.jpg");
const ICON_MIDNIGHT_PNG: &[u8] = include_bytes!("../../assets/icon_midnight.png");
const ICON_FOREVER_PNG: &[u8] = include_bytes!("../../assets/icon_forever.png");
const ICON_CLASSIC_PNG: &[u8] = include_bytes!("../../assets/icon_classic.png");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    MyAddons,
    Browse,
    Activity,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddonViewMode {
    Cards,
    Rows,
}

impl AddonViewMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Cards => "cards",
            Self::Rows => "rows",
        }
    }

    fn from_str_lossy(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("rows") {
            Self::Rows
        } else {
            Self::Cards
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Description,
    Changelog,
    Previews,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddonFilter {
    All,
    Updates,
    UpToDate,
    Unmatched,
    Ignored,
}

impl AddonFilter {
    const ALL: [AddonFilter; 5] = [
        AddonFilter::All,
        AddonFilter::Updates,
        AddonFilter::UpToDate,
        AddonFilter::Unmatched,
        AddonFilter::Ignored,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All Addons",
            Self::Updates => "Updates",
            Self::UpToDate => "Up to Date",
            Self::Unmatched => "Unmatched",
            Self::Ignored => "Ignored",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseSort {
    Popularity,
    LastUpdated,
    TotalDownloads,
    Name,
}

impl BrowseSort {
    const ALL: [BrowseSort; 4] = [
        BrowseSort::Popularity,
        BrowseSort::LastUpdated,
        BrowseSort::TotalDownloads,
        BrowseSort::Name,
    ];

    fn sort_field(self) -> i32 {
        match self {
            Self::Popularity => 2,
            Self::LastUpdated => 3,
            Self::Name => 4,
            Self::TotalDownloads => 6,
        }
    }
}

impl std::fmt::Display for BrowseSort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Popularity => f.write_str("Popularity"),
            Self::LastUpdated => f.write_str("Recently Updated"),
            Self::TotalDownloads => f.write_str("Total Downloads"),
            Self::Name => f.write_str("Name"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseProvider {
    CurseForge,
    Wago,
    WoWInterface,
}

impl BrowseProvider {
    const ALL: [BrowseProvider; 3] = [
        BrowseProvider::CurseForge,
        BrowseProvider::Wago,
        BrowseProvider::WoWInterface,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::CurseForge => "curseforge",
            Self::Wago => "wago",
            Self::WoWInterface => "wowinterface",
        }
    }
}

impl std::fmt::Display for BrowseProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CurseForge => f.write_str("CurseForge"),
            Self::Wago => f.write_str("Wago"),
            Self::WoWInterface => f.write_str("WoWInterface"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum AddonTransferEvent {
    Progress {
        key: String,
        stage: AddonTransferStage,
    },
    Finished {
        key: String,
        result: Result<AppSnapshot, String>,
    },
}

#[derive(Debug, Clone)]
pub enum Message {
    SnapshotLoaded(Result<AppSnapshot, String>),
    ImagesLoaded(Vec<DecodedImage>),
    AddonTransferEvent(AddonTransferEvent),
    Navigate(Page),
    SelectInstallation(WowInstallation),
    SetAddonFilter(AddonFilter),
    SetAddonViewMode(AddonViewMode),
    AddonSearchChanged(String),
    ScanClicked,
    CheckUpdatesClicked,
    UpdateAllClicked,
    UpdateAddon(InstalledAddon),
    StartManualUpdate(InstalledAddon),
    StartManualRemoteInstall(String, String),
    CancelManualTransfer(String),
    ToggleIgnoreAddon(InstalledAddon),
    ChangeAddonChannel(i64, ReleaseChannel),
    ToggleAutoUpdate(i64, bool),
    RequestUninstall(i64),
    ConfirmUninstall(InstalledAddon),
    CancelUninstall,
    OpenActiveAddonsFolder,

    OpenInstalledDetail(i64),
    OpenRemoteDetail(RemoteAddon),
    SelectDetailTab(DetailTab),
    SelectScreenshot(usize),
    CloseAddonDetail,
    AddonDetailLoaded(Result<AddonDetailData, String>),
    InstallFromDetail(String, String),
    OpenExternalUrl(String),

    BrowseProviderChanged(BrowseProvider),
    BrowseQueryChanged(String),
    BrowseSortChanged(BrowseSort),
    SubmitBrowseSearch,
    BrowseResultsLoaded(Result<Vec<RemoteAddon>, String>),
    InstallRemoteAddon(RemoteAddon),
    GithubUrlChanged(String),
    InstallGithubUrlClicked,

    ActivityFilterChanged(String),

    SettingsApiKeyChanged(String),
    SettingsWagoKeyChanged(String),
    SettingsGithubTokenChanged(String),
    SettingsWowPathChanged(String),
    SettingsDefaultChannelChanged(ReleaseChannel),
    SettingsCloseToTrayToggled(bool),
    SettingsShowBgArtToggled(bool),
    SaveSettings,
    TestCurseForge,
    CurseForgeTested(Result<String, String>),
    TestWago,
    WagoTested(Result<String, String>),
    DetectClientsClicked,
    CreateSandboxClicked,
    DismissBanner,
    WindowCloseRequested(iced::window::Id),
    TrayAction(TrayAction),
    TaskbarBadgeSynced(Option<usize>),

    CheckAppUpdateClicked,
    AppUpdateEvent(AppUpdateEvent),
    RestartToApplyAppUpdate,
}

#[derive(Debug, Clone)]
pub enum AppUpdateState {
    Idle,
    Checking,
    Downloading {
        version: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Ready(PendingUpdate),
    UpToDate,
    Error(String),
}

pub struct App {
    paths: AppPaths,
    page: Page,
    busy_text: Option<String>,
    last_status_note: String,
    banner: Option<(String, bool)>,

    installations: Vec<WowInstallation>,
    active_installation_id: Option<i64>,
    addons: Vec<InstalledAddon>,
    activities: Vec<AddonActivity>,
    settings: AppSettingsSnapshot,

    addon_filter: AddonFilter,
    addon_view_mode: AddonViewMode,
    addon_search: String,
    confirm_uninstall_id: Option<i64>,

    selected_detail: Option<AddonDetailData>,
    detail_tab: DetailTab,
    selected_screenshot_idx: usize,
    detail_loading: bool,

    browse_provider: BrowseProvider,
    browse_query: String,
    browse_sort: BrowseSort,
    browse_results: Vec<RemoteAddon>,
    browse_searched: bool,
    github_url_input: String,

    activity_filter: String,

    settings_api_key_input: String,
    settings_wago_key_input: String,
    settings_github_token_input: String,
    settings_wow_path_input: String,
    settings_channel_input: ReleaseChannel,
    logo_handle: image::Handle,

    bg_handles: HashMap<ExpansionTheme, image::Handle>,
    fallback_client_icons: HashMap<ExpansionTheme, image::Handle>,
    client_icons: HashMap<i64, image::Handle>,

    image_handles: HashMap<String, image::Handle>,
    loading_images: HashSet<String>,
    addon_transfers: HashMap<String, AddonTransferStage>,
    manual_watch_cancels: HashMap<String, Arc<AtomicBool>>,
    startup_check_pending: bool,
    last_badge_count: Option<usize>,
    app_update_state: AppUpdateState,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let paths = AppPaths::resolve().unwrap_or_else(|_| {
            AppPaths::from_data_dir(std::env::temp_dir().join("WowRust"))
                .expect("temp fallback dir")
        });

        let mut fallback_client_icons = HashMap::new();
        fallback_client_icons.insert(
            ExpansionTheme::Midnight,
            image::Handle::from_bytes(ICON_MIDNIGHT_PNG.to_vec()),
        );
        fallback_client_icons.insert(
            ExpansionTheme::Forever,
            image::Handle::from_bytes(ICON_FOREVER_PNG.to_vec()),
        );
        fallback_client_icons.insert(
            ExpansionTheme::Classic,
            image::Handle::from_bytes(ICON_CLASSIC_PNG.to_vec()),
        );

        let initial_pending_update = updater::load_valid_pending_update(&paths);
        let initial_update_state = match initial_pending_update {
            Some(ref pending) => AppUpdateState::Ready(pending.clone()),
            None => AppUpdateState::Idle,
        };
        let initial_status = if let Some(ref pending) = initial_pending_update {
            format!("WowRust v{} downloaded and ready to install.", pending.version)
        } else if updater::was_cleaned_up_on_startup() {
            format!(
                "Updated to WowRust v{} — old update files cleaned up.",
                updater::CURRENT_VERSION
            )
        } else {
            "Ready".to_string()
        };
        let initial_github_token = Database::open(&paths.db_path)
            .ok()
            .and_then(|db| db.load_settings().ok())
            .map(|s| s.github_token)
            .filter(|t| !t.trim().is_empty());

        let mut app = Self {
            paths: paths.clone(),
            page: Page::MyAddons,
            busy_text: Some("Loading local database & WoW clients...".to_string()),
            last_status_note: initial_status,
            banner: None,
            installations: Vec::new(),
            active_installation_id: None,
            addons: Vec::new(),
            activities: Vec::new(),
            settings: AppSettingsSnapshot::default(),
            addon_filter: AddonFilter::All,
            addon_view_mode: AddonViewMode::Cards,
            addon_search: String::new(),
            confirm_uninstall_id: None,
            selected_detail: None,
            detail_tab: DetailTab::Description,
            selected_screenshot_idx: 0,
            detail_loading: false,
            browse_provider: BrowseProvider::CurseForge,
            browse_query: String::new(),
            browse_sort: BrowseSort::Popularity,
            browse_results: Vec::new(),
            browse_searched: false,
            github_url_input: String::new(),
            activity_filter: "all".to_string(),
            settings_api_key_input: String::new(),
            settings_wago_key_input: String::new(),
            settings_github_token_input: String::new(),
            settings_wow_path_input: crate::wow::detector::DEFAULT_WOW_BASE_PATH.to_string(),
            settings_channel_input: ReleaseChannel::Release,
            logo_handle: image::Handle::from_bytes(LOGO_PNG.to_vec()),
            bg_handles: HashMap::new(),
            fallback_client_icons,
            client_icons: HashMap::new(),
            image_handles: HashMap::new(),
            loading_images: HashSet::new(),
            addon_transfers: HashMap::new(),
            manual_watch_cancels: HashMap::new(),
            startup_check_pending: true,
            last_badge_count: None,
            app_update_state: initial_update_state,
        };
        app.ensure_backdrop_decoded(ExpansionTheme::Midnight);

        let snap_task = Task::perform(
            async move { ops::load_snapshot(&paths, None, true).await },
            Message::SnapshotLoaded,
        );
        let app_update_task = app.spawn_app_update_check(false, initial_github_token);

        (app, Task::batch([snap_task, app_update_task]))
    }

    fn spawn_app_update_check(
        &mut self,
        manual: bool,
        token_override: Option<String>,
    ) -> Task<Message> {
        if matches!(
            self.app_update_state,
            AppUpdateState::Checking | AppUpdateState::Downloading { .. }
        ) {
            return Task::none();
        }
        if manual && !matches!(self.app_update_state, AppUpdateState::Ready(_)) {
            self.app_update_state = AppUpdateState::Checking;
        }
        let paths = self.paths.clone();
        let token = token_override.or_else(|| {
            (!self.settings.github_token.trim().is_empty())
                .then(|| self.settings.github_token.clone())
        });
        Task::run(
            stream::channel(
                32,
                move |mut output: iced::futures::channel::mpsc::Sender<AppUpdateEvent>| async move {
                    updater::check_and_stage_update_with_progress(paths, token, manual, |ev| {
                        let _ = output.try_send(ev);
                    })
                    .await;
                },
            ),
            Message::AppUpdateEvent,
        )
    }

    fn active_installation(&self) -> Option<&WowInstallation> {
        self.active_installation_id
            .and_then(|id| self.installations.iter().find(|i| i.id == id))
            .or_else(|| self.installations.first())
    }

    fn active_expansion_theme(&self) -> ExpansionTheme {
        self.active_installation()
            .map(|inst| ExpansionTheme::from_flavor(&inst.flavor))
            .unwrap_or(ExpansionTheme::Midnight)
    }

    fn active_palette(&self) -> ThemePalette {
        self.active_expansion_theme().palette()
    }

    pub fn title(&self) -> String {
        match self.active_installation() {
            Some(inst) => format!("WowRust — {}", format_client_label(inst)),
            None => "WowRust — WoW Addon Updater".to_string(),
        }
    }

    pub fn theme(&self) -> Theme {
        theme::wowrust_theme_for(self.active_palette())
    }

    pub fn subscription(&self) -> iced::Subscription<Message> {
        iced::Subscription::batch([
            iced::window::close_requests().map(Message::WindowCloseRequested),
            tray::subscription().map(Message::TrayAction),
        ])
    }

    fn ensure_backdrop_decoded(&mut self, exp: ExpansionTheme) {
        if !self.settings.show_background_art || self.bg_handles.contains_key(&exp) {
            return;
        }
        let bytes = match exp {
            ExpansionTheme::Midnight => BG_MIDNIGHT_JPG,
            ExpansionTheme::Forever => BG_FOREVER_JPG,
            ExpansionTheme::Classic => BG_CLASSIC_JPG,
        };
        if let Ok(decoded) = ::image::load_from_memory(bytes) {
            let rgba = decoded.to_rgba8();
            let (w, h) = rgba.dimensions();
            self.bg_handles
                .insert(exp, image::Handle::from_rgba(w, h, rgba.into_raw()));
        }
    }

    fn refresh_client_icons(&mut self) {
        for inst in &self.installations {
            if self.client_icons.contains_key(&inst.id) {
                continue;
            }
            let search_root = if inst.is_sandbox {
                self.installations
                    .iter()
                    .find(|other| !other.is_sandbox && other.flavor == inst.flavor)
                    .map(|other| other.root_path.as_str())
                    .unwrap_or(inst.root_path.as_str())
            } else {
                inst.root_path.as_str()
            };

            let handle =
                if let Some((w, h, rgba)) = client_icon::extract_client_icon_rgba(Path::new(search_root), 48) {
                    image::Handle::from_rgba(w, h, rgba)
                } else {
                    let exp = ExpansionTheme::from_flavor(&inst.flavor);
                    self.fallback_client_icons
                        .get(&exp)
                        .cloned()
                        .unwrap_or_else(|| self.logo_handle.clone())
                };
            self.client_icons.insert(inst.id, handle);
        }
    }

    fn client_icon_handle(&self, inst: &WowInstallation) -> image::Handle {
        self.client_icons.get(&inst.id).cloned().unwrap_or_else(|| {
            let exp = ExpansionTheme::from_flavor(&inst.flavor);
            self.fallback_client_icons
                .get(&exp)
                .cloned()
                .unwrap_or_else(|| self.logo_handle.clone())
        })
    }

    fn queue_image_fetches(
        &mut self,
        urls: impl IntoIterator<Item = String>,
        max_dimension: u32,
    ) -> Task<Message> {
        let mut to_fetch = Vec::new();
        for raw in urls {
            let url = raw.trim().to_string();
            if url.is_empty()
                || self.image_handles.contains_key(&url)
                || self.loading_images.contains(&url)
            {
                continue;
            }
            self.loading_images.insert(url.clone());
            to_fetch.push(url);
        }

        if to_fetch.is_empty() {
            return Task::none();
        }

        let cache_dir = self.paths.image_cache_dir.clone();
        Task::perform(
            async move { images::fetch_images(cache_dir, to_fetch, max_dimension).await },
            Message::ImagesLoaded,
        )
    }

    fn spawn_single_addon_transfer(
        &mut self,
        installation_id: i64,
        existing_addon_id: Option<i64>,
        provider: String,
        external_id: String,
        channel: ReleaseChannel,
    ) -> Task<Message> {
        let key = transfer_key(&provider, &external_id);
        if self.addon_transfers.contains_key(&key) {
            return Task::none();
        }
        self.addon_transfers
            .insert(key.clone(), AddonTransferStage::Preparing);
        let paths = self.paths.clone();
        Task::run(
            stream::channel(
                32,
                move |mut output: iced::futures::channel::mpsc::Sender<AddonTransferEvent>| async move {
                    let key_for_progress = key.clone();
                    let result = ops::install_or_update_addon_with_progress(
                        paths,
                        installation_id,
                        existing_addon_id,
                        provider,
                        external_id,
                        channel,
                        |stage| {
                            let _ = output.try_send(AddonTransferEvent::Progress {
                                key: key_for_progress.clone(),
                                stage,
                            });
                        },
                    )
                    .await;
                    let _ = output
                        .send(AddonTransferEvent::Finished { key, result })
                        .await;
                },
            ),
            Message::AddonTransferEvent,
        )
    }

    fn spawn_manual_addon_transfer(
        &mut self,
        installation_id: i64,
        existing_addon_id: Option<i64>,
        provider: String,
        external_id: String,
        channel: ReleaseChannel,
    ) -> Task<Message> {
        let key = transfer_key(&provider, &external_id);
        if self.addon_transfers.contains_key(&key) {
            return Task::none();
        }
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.manual_watch_cancels
            .insert(key.clone(), Arc::clone(&cancel_flag));
        self.addon_transfers
            .insert(key.clone(), AddonTransferStage::Preparing);
        self.last_status_note =
            "Opened CurseForge download in browser — waiting for .zip in Downloads...".to_string();
        let paths = self.paths.clone();
        Task::run(
            stream::channel(
                32,
                move |mut output: iced::futures::channel::mpsc::Sender<AddonTransferEvent>| async move {
                    let key_for_progress = key.clone();
                    let result = ops::manual_download_and_install_with_progress(
                        paths,
                        installation_id,
                        existing_addon_id,
                        provider,
                        external_id,
                        channel,
                        cancel_flag,
                        |stage| {
                            let _ = output.try_send(AddonTransferEvent::Progress {
                                key: key_for_progress.clone(),
                                stage,
                            });
                        },
                    )
                    .await;
                    let _ = output
                        .send(AddonTransferEvent::Finished { key, result })
                        .await;
                },
            ),
            Message::AddonTransferEvent,
        )
    }

    fn apply_snapshot(&mut self, snap: AppSnapshot) -> Task<Message> {
        self.installations = snap.installations;
        self.active_installation_id = snap.active_installation_id;
        self.addons = snap.addons;
        self.activities = snap.activities;
        self.settings = snap.settings;

        self.addon_view_mode = AddonViewMode::from_str_lossy(&self.settings.addon_view_mode);
        self.settings_wow_path_input = self.settings.wow_base_path.clone();
        self.settings_channel_input =
            ReleaseChannel::from_str_lossy(&self.settings.default_release_channel);

        let exp = self.active_expansion_theme();
        self.ensure_backdrop_decoded(exp);
        self.refresh_client_icons();

        if let Some(msg) = snap.message {
            self.last_status_note = msg;
        }

        if let Some(ref mut detail) = self.selected_detail
            && let Some(ref installed) = detail.installed_addon
        {
            if let Some(updated) = self.addons.iter().find(|a| a.id == installed.id).cloned() {
                detail.installed_addon = Some(updated);
            } else {
                self.selected_detail = None;
            }
        }

        let thumb_urls: Vec<String> = self
            .addons
            .iter()
            .filter_map(|a| a.thumbnail_url.clone())
            .collect();
        let img_task = self.queue_image_fetches(thumb_urls, 96);
        let badge_task = self.sync_update_badges(true);
        Task::batch([img_task, badge_task])
    }

    fn sync_update_badges(&mut self, force_taskbar: bool) -> Task<Message> {
        let count = self.addons.iter().filter(|a| a.has_update()).count();
        if self.last_badge_count != Some(count) {
            tray::set_badge_count(count);
        } else if !force_taskbar {
            return Task::none();
        }
        iced::window::oldest().then(move |maybe_id| match maybe_id {
            Some(id) => iced::window::run(id, move |window| {
                #[cfg(windows)]
                {
                    use iced::window::raw_window_handle::RawWindowHandle;
                    if let Ok(handle) = window.window_handle()
                        && let RawWindowHandle::Win32(win32) = handle.as_raw()
                    {
                        tray::apply_taskbar_badge_for_hwnd(win32.hwnd.get(), count);
                        return Some(count);
                    }
                }
                let _ = &window;
                Some(count)
            })
            .map(Message::TaskbarBadgeSynced),
            None => Task::done(Message::TaskbarBadgeSynced(None)),
        })
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SnapshotLoaded(result) => {
                self.busy_text = None;
                match result {
                    Ok(snap) => {
                        let snap_task = self.apply_snapshot(snap);
                        if self.startup_check_pending {
                            self.startup_check_pending = false;
                            if let Some(inst_id) = self.active_installation_id {
                                let paths = self.paths.clone();
                                if self.addons.is_empty() {
                                    self.busy_text = Some(
                                        "Scanning AddOns across CurseForge, Wago, WoWInterface, & GitHub..."
                                            .to_string(),
                                    );
                                    let scan_task = Task::perform(
                                        async move { ops::scan_installation(paths, inst_id).await },
                                        Message::SnapshotLoaded,
                                    );
                                    return Task::batch([snap_task, scan_task]);
                                } else if self.addons.iter().any(|a| a.external_id.is_some()) {
                                    self.busy_text = Some(
                                        "Checking CurseForge, Wago, WoWInterface, & GitHub for updates..."
                                            .to_string(),
                                    );
                                    let check_task = Task::perform(
                                        async move { ops::check_updates(paths, inst_id).await },
                                        Message::SnapshotLoaded,
                                    );
                                    return Task::batch([snap_task, check_task]);
                                }
                            }
                        }
                        snap_task
                    }
                    Err(err) => {
                        self.startup_check_pending = false;
                        self.banner = Some((err, true));
                        Task::none()
                    }
                }
            }
            Message::ImagesLoaded(items) => {
                for item in items {
                    self.loading_images.remove(&item.url);
                    self.image_handles.insert(
                        item.url,
                        image::Handle::from_rgba(item.width, item.height, item.rgba),
                    );
                }
                Task::none()
            }
            Message::AddonTransferEvent(ev) => match ev {
                AddonTransferEvent::Progress { key, stage } => {
                    self.addon_transfers.insert(key, stage);
                    Task::none()
                }
                AddonTransferEvent::Finished { key, result } => {
                    self.addon_transfers.remove(&key);
                    self.manual_watch_cancels.remove(&key);
                    match result {
                        Ok(snap) => self.apply_snapshot(snap),
                        Err(err) if err == "MANUAL_WATCH_CANCELLED" => {
                            self.last_status_note = "Manual download watch cancelled.".to_string();
                            Task::none()
                        }
                        Err(err) => {
                            self.banner = Some((err, true));
                            Task::none()
                        }
                    }
                }
            },
            Message::Navigate(page) => {
                self.page = page;
                self.confirm_uninstall_id = None;
                self.selected_detail = None;
                if page == Page::Browse
                    && !self.browse_searched
                    && (self.browse_provider == BrowseProvider::WoWInterface
                        || (self.browse_provider == BrowseProvider::CurseForge
                            && !self.settings.curseforge_api_key.trim().is_empty())
                        || (self.browse_provider == BrowseProvider::Wago
                            && !self.settings.wago_api_key.trim().is_empty()))
                {
                    return self.update(Message::SubmitBrowseSearch);
                }
                Task::none()
            }
            Message::SelectInstallation(inst) => {
                self.active_installation_id = Some(inst.id);
                self.selected_detail = None;
                self.confirm_uninstall_id = None;
                let exp = ExpansionTheme::from_flavor(&inst.flavor);
                self.ensure_backdrop_decoded(exp);
                let paths = self.paths.clone();
                let id = inst.id;
                self.busy_text = Some(format!("Loading {}...", format_client_label(&inst)));
                Task::perform(
                    async move { ops::load_snapshot(&paths, Some(id), false).await },
                    Message::SnapshotLoaded,
                )
            }
            Message::SetAddonFilter(filter) => {
                self.addon_filter = filter;
                Task::none()
            }
            Message::SetAddonViewMode(mode) => {
                self.addon_view_mode = mode;
                self.settings.addon_view_mode = mode.as_str().to_string();
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    let _ = db.set_setting(SETTING_VIEW_MODE, Some(mode.as_str()));
                }
                Task::none()
            }
            Message::AddonSearchChanged(val) => {
                self.addon_search = val;
                Task::none()
            }
            Message::ScanClicked => {
                let Some(inst_id) = self.active_installation_id else {
                    return Task::none();
                };
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.busy_text = Some(
                    "Scanning AddOns across CurseForge, Wago, WoWInterface, & GitHub...".to_string(),
                );
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::scan_installation(paths, inst_id).await },
                    Message::SnapshotLoaded,
                )
            }
            Message::CheckUpdatesClicked => {
                let Some(inst_id) = self.active_installation_id else {
                    return Task::none();
                };
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.busy_text = Some(
                    "Checking CurseForge, Wago, WoWInterface, & GitHub for updates...".to_string(),
                );
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::check_updates(paths, inst_id).await },
                    Message::SnapshotLoaded,
                )
            }
            Message::UpdateAllClicked => {
                let Some(inst_id) = self.active_installation_id else {
                    return Task::none();
                };
                let targets: Vec<InstalledAddon> = self
                    .addons
                    .iter()
                    .filter(|a| {
                        !a.is_ignored
                            && a.allow_distribution
                            && a.status == "update_available"
                            && a.external_id.as_deref().is_some_and(|id| {
                                !self.addon_transfers.contains_key(&transfer_key(&a.provider, id))
                            })
                    })
                    .cloned()
                    .collect();
                if targets.is_empty() {
                    return Task::none();
                }
                for addon in &targets {
                    if let Some(ref ext_id) = addon.external_id {
                        self.addon_transfers.insert(
                            transfer_key(&addon.provider, ext_id),
                            AddonTransferStage::Queued,
                        );
                    }
                }
                let paths = self.paths.clone();
                Task::run(
                    stream::channel(
                        64,
                        move |mut output: iced::futures::channel::mpsc::Sender<AddonTransferEvent>| async move {
                            for addon in targets {
                                let Some(ext_id) = addon.external_id.clone() else {
                                    continue;
                                };
                                let provider = addon.provider.clone();
                                let key = transfer_key(&provider, &ext_id);
                                let key_for_progress = key.clone();
                                let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
                                let result = ops::install_or_update_addon_with_progress(
                                    paths.clone(),
                                    inst_id,
                                    Some(addon.id),
                                    provider,
                                    ext_id,
                                    ch,
                                    |stage| {
                                        let _ = output.try_send(AddonTransferEvent::Progress {
                                            key: key_for_progress.clone(),
                                            stage,
                                        });
                                    },
                                )
                                .await;
                                let _ = output
                                    .send(AddonTransferEvent::Finished { key, result })
                                    .await;
                            }
                        },
                    ),
                    Message::AddonTransferEvent,
                )
            }
            Message::UpdateAddon(addon) => {
                let Some(ext_id) = addon.external_id.clone() else {
                    return Task::none();
                };
                let inst_id = addon.installation_id;
                let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
                self.spawn_single_addon_transfer(inst_id, Some(addon.id), addon.provider, ext_id, ch)
            }
            Message::StartManualUpdate(addon) => {
                let Some(ext_id) = addon.external_id.clone() else {
                    return Task::none();
                };
                let inst_id = addon.installation_id;
                let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
                self.spawn_manual_addon_transfer(inst_id, Some(addon.id), addon.provider, ext_id, ch)
            }
            Message::StartManualRemoteInstall(provider, external_id) => {
                let Some(inst_id) = self.active_installation_id else {
                    self.banner = Some((
                        "Select or detect a WoW installation first.".to_string(),
                        true,
                    ));
                    return Task::none();
                };
                let ch = ReleaseChannel::from_str_lossy(&self.settings.default_release_channel);
                self.spawn_manual_addon_transfer(inst_id, None, provider, external_id, ch)
            }
            Message::CancelManualTransfer(key) => {
                if let Some(flag) = self.manual_watch_cancels.remove(&key) {
                    flag.store(true, Ordering::SeqCst);
                }
                self.addon_transfers.remove(&key);
                self.last_status_note = "Manual download watch cancelled.".to_string();
                Task::none()
            }
            Message::ToggleIgnoreAddon(addon) => {
                let new_ignored = !addon.is_ignored;
                let update_avail = addon.latest_file_id.is_some()
                    && addon.installed_file_id.is_some()
                    && addon.latest_file_id > addon.installed_file_id;
                let status = ops::compute_addon_status(
                    new_ignored,
                    addon.external_id.as_deref(),
                    update_avail,
                );
                let paths = self.paths.clone();
                let inst_id = addon.installation_id;
                if let Ok(db) = Database::open(&paths.db_path) {
                    let _ = db.update_addon_preferences(
                        addon.id,
                        &addon.release_channel,
                        addon.auto_update,
                        new_ignored,
                        &status,
                    );
                }
                Task::perform(
                    async move { ops::load_snapshot(&paths, Some(inst_id), false).await },
                    Message::SnapshotLoaded,
                )
            }
            Message::ChangeAddonChannel(addon_id, channel) => {
                let Some(addon) = self.addons.iter().find(|a| a.id == addon_id).cloned() else {
                    return Task::none();
                };
                let paths = self.paths.clone();
                let inst_id = addon.installation_id;
                if let Ok(db) = Database::open(&paths.db_path) {
                    let _ = db.update_addon_preferences(
                        addon.id,
                        channel.as_str(),
                        addon.auto_update,
                        addon.is_ignored,
                        &addon.status,
                    );
                }
                self.busy_text = Some(format!(
                    "Updated {} channel to {} — re-checking...",
                    addon.name,
                    channel.label()
                ));
                Task::perform(
                    async move { ops::check_updates(paths, inst_id).await },
                    Message::SnapshotLoaded,
                )
            }
            Message::ToggleAutoUpdate(addon_id, auto_update) => {
                let Some(addon) = self.addons.iter().find(|a| a.id == addon_id).cloned() else {
                    return Task::none();
                };
                let paths = self.paths.clone();
                let inst_id = addon.installation_id;
                if let Ok(db) = Database::open(&paths.db_path) {
                    let _ = db.update_addon_preferences(
                        addon.id,
                        &addon.release_channel,
                        auto_update,
                        addon.is_ignored,
                        &addon.status,
                    );
                }
                if let Some(ref mut detail) = self.selected_detail
                    && let Some(ref mut inst_addon) = detail.installed_addon
                    && inst_addon.id == addon_id
                {
                    inst_addon.auto_update = auto_update;
                }
                Task::perform(
                    async move { ops::load_snapshot(&paths, Some(inst_id), false).await },
                    Message::SnapshotLoaded,
                )
            }
            Message::RequestUninstall(addon_id) => {
                self.confirm_uninstall_id = Some(addon_id);
                Task::none()
            }
            Message::CancelUninstall => {
                self.confirm_uninstall_id = None;
                Task::none()
            }
            Message::ConfirmUninstall(addon) => {
                self.confirm_uninstall_id = None;
                self.selected_detail = None;
                self.busy_text = Some(format!("Uninstalling {}...", addon.name));
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::uninstall_addon(paths, addon.installation_id, addon.id).await },
                    Message::SnapshotLoaded,
                )
            }
            Message::OpenActiveAddonsFolder => {
                if let Some(inst) = self.active_installation() {
                    let _ = open::that(&inst.addons_path);
                }
                Task::none()
            }
            Message::OpenInstalledDetail(addon_id) => {
                if let Some(addon) = self.addons.iter().find(|a| a.id == addon_id).cloned() {
                    let screenshots = addon.screenshots();
                    self.selected_detail = Some(AddonDetailData {
                        provider: addon.provider.clone(),
                        external_id: addon.external_id.clone(),
                        name: addon.name.clone(),
                        author: addon.author.clone(),
                        version_label: addon
                            .installed_version
                            .clone()
                            .or_else(|| addon.latest_version.clone()),
                        summary: addon.summary.clone(),
                        description: None,
                        changelog: None,
                        thumbnail_url: addon.thumbnail_url.clone(),
                        website_url: addon.website_url.clone(),
                        screenshots,
                        download_count: None,
                        allow_distribution: addon.allow_distribution,
                        installed_addon: Some(addon),
                        activities: Vec::new(),
                    });
                    self.detail_tab = DetailTab::Description;
                    self.selected_screenshot_idx = 0;
                    self.detail_loading = true;
                }
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::fetch_installed_addon_detail(paths, addon_id).await },
                    Message::AddonDetailLoaded,
                )
            }
            Message::OpenRemoteDetail(remote) => {
                let version_label = remote.latest_files.first().map(|f| f.display_name.clone());
                let media_urls =
                    collect_detail_media_urls(remote.thumbnail_url.as_ref(), &remote.screenshots);
                self.selected_detail = Some(AddonDetailData {
                    installed_addon: None,
                    provider: remote.provider.clone(),
                    external_id: Some(remote.external_id.clone()),
                    name: remote.name.clone(),
                    author: remote.author.clone(),
                    version_label,
                    summary: remote.summary.clone(),
                    description: None,
                    changelog: None,
                    thumbnail_url: remote.thumbnail_url.clone(),
                    website_url: remote.website_url.clone(),
                    screenshots: remote.screenshots.clone(),
                    download_count: remote.download_count,
                    allow_distribution: remote.allow_distribution,
                    activities: Vec::new(),
                });
                self.detail_tab = DetailTab::Description;
                self.selected_screenshot_idx = 0;
                self.detail_loading = true;

                let paths = self.paths.clone();
                let fetch_detail = Task::perform(
                    async move { ops::fetch_remote_addon_detail(paths, remote).await },
                    Message::AddonDetailLoaded,
                );
                let fetch_imgs = self.queue_image_fetches(media_urls, 1400);
                Task::batch([fetch_detail, fetch_imgs])
            }
            Message::SelectDetailTab(tab) => {
                self.detail_tab = tab;
                if tab == DetailTab::Previews
                    && let Some(ref detail) = self.selected_detail
                {
                    let urls = collect_detail_media_urls(
                        detail.thumbnail_url.as_ref(),
                        &detail.screenshots,
                    );
                    return self.queue_image_fetches(urls, 1400);
                }
                Task::none()
            }
            Message::SelectScreenshot(idx) => {
                self.selected_screenshot_idx = idx;
                if let Some(ref detail) = self.selected_detail
                    && let Some(sc) = detail.screenshots.get(idx)
                {
                    return self.queue_image_fetches(vec![sc.url.clone()], 1400);
                }
                Task::none()
            }
            Message::CloseAddonDetail => {
                self.selected_detail = None;
                self.detail_loading = false;
                Task::none()
            }
            Message::AddonDetailLoaded(result) => {
                self.detail_loading = false;
                match result {
                    Ok(detail) => {
                        let urls = collect_detail_media_urls(
                            detail.thumbnail_url.as_ref(),
                            &detail.screenshots,
                        );
                        if self.selected_screenshot_idx >= detail.screenshots.len() {
                            self.selected_screenshot_idx = 0;
                        }
                        self.selected_detail = Some(detail);
                        self.queue_image_fetches(urls, 1400)
                    }
                    Err(err) => {
                        self.banner = Some((err, true));
                        Task::none()
                    }
                }
            }
            Message::InstallFromDetail(provider, ext_id) => {
                let Some(inst_id) = self.active_installation_id else {
                    self.banner = Some((
                        "Select or detect a WoW installation first.".to_string(),
                        true,
                    ));
                    return Task::none();
                };
                let ch = ReleaseChannel::from_str_lossy(&self.settings.default_release_channel);
                self.spawn_single_addon_transfer(inst_id, None, provider, ext_id, ch)
            }
            Message::OpenExternalUrl(url) => {
                let _ = open::that(url);
                Task::none()
            }
            Message::BrowseProviderChanged(provider) => {
                self.browse_provider = provider;
                self.update(Message::SubmitBrowseSearch)
            }
            Message::BrowseQueryChanged(q) => {
                self.browse_query = q;
                Task::none()
            }
            Message::BrowseSortChanged(sort) => {
                self.browse_sort = sort;
                self.update(Message::SubmitBrowseSearch)
            }
            Message::SubmitBrowseSearch => {
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.browse_searched = true;
                self.busy_text = Some(format!("Searching {} addons...", self.browse_provider));
                let paths = self.paths.clone();
                let inst_id = self.active_installation_id;
                let provider = self.browse_provider.as_str().to_string();
                let q = self.browse_query.clone();
                let sort_field = self.browse_sort.sort_field();
                Task::perform(
                    async move { ops::search_addons(paths, inst_id, provider, q, sort_field).await },
                    Message::BrowseResultsLoaded,
                )
            }
            Message::BrowseResultsLoaded(result) => {
                self.busy_text = None;
                match result {
                    Ok(list) => {
                        let urls: Vec<String> = list
                            .iter()
                            .filter_map(|r| r.thumbnail_url.clone())
                            .collect();
                        self.browse_results = list;
                        self.queue_image_fetches(urls, 96)
                    }
                    Err(err) => {
                        self.banner = Some((err, true));
                        Task::none()
                    }
                }
            }
            Message::InstallRemoteAddon(remote) => {
                let Some(inst_id) = self.active_installation_id else {
                    self.banner = Some((
                        "Select or detect a WoW installation first.".to_string(),
                        true,
                    ));
                    return Task::none();
                };
                let ch = ReleaseChannel::from_str_lossy(&self.settings.default_release_channel);
                self.spawn_single_addon_transfer(
                    inst_id,
                    None,
                    remote.provider,
                    remote.external_id,
                    ch,
                )
            }
            Message::GithubUrlChanged(url) => {
                self.github_url_input = url;
                Task::none()
            }
            Message::InstallGithubUrlClicked => {
                let Some(inst_id) = self.active_installation_id else {
                    self.banner = Some((
                        "Select or detect a WoW installation first.".to_string(),
                        true,
                    ));
                    return Task::none();
                };
                let Some(slug) = GitHubClient::parse_repo_slug(&self.github_url_input) else {
                    self.banner = Some((
                        "Enter a valid GitHub repository URL (https://github.com/owner/repo) or owner/repo."
                            .to_string(),
                        true,
                    ));
                    return Task::none();
                };
                let ch = ReleaseChannel::from_str_lossy(&self.settings.default_release_channel);
                self.spawn_single_addon_transfer(inst_id, None, "github".to_string(), slug, ch)
            }
            Message::ActivityFilterChanged(filter) => {
                self.activity_filter = filter;
                Task::none()
            }
            Message::SettingsApiKeyChanged(val) => {
                self.settings_api_key_input = val;
                Task::none()
            }
            Message::SettingsWagoKeyChanged(val) => {
                self.settings_wago_key_input = val;
                Task::none()
            }
            Message::SettingsGithubTokenChanged(val) => {
                self.settings_github_token_input = val;
                Task::none()
            }
            Message::SettingsWowPathChanged(val) => {
                self.settings_wow_path_input = val;
                Task::none()
            }
            Message::SettingsDefaultChannelChanged(ch) => {
                self.settings_channel_input = ch;
                Task::none()
            }
            Message::SettingsCloseToTrayToggled(enabled) => {
                self.settings.close_to_tray = enabled;
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    let _ = db.set_setting(
                        SETTING_CLOSE_TO_TRAY,
                        Some(if enabled { "true" } else { "false" }),
                    );
                }
                Task::none()
            }
            Message::SettingsShowBgArtToggled(enabled) => {
                self.settings.show_background_art = enabled;
                if enabled {
                    let exp = self.active_expansion_theme();
                    self.ensure_backdrop_decoded(exp);
                }
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    let _ = db.set_setting(
                        SETTING_SHOW_BG_ART,
                        Some(if enabled { "true" } else { "false" }),
                    );
                }
                Task::none()
            }
            Message::SaveSettings => {
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    if !self.settings_api_key_input.trim().is_empty() {
                        let _ = db.set_setting(
                            SETTING_CURSEFORGE_API_KEY,
                            Some(self.settings_api_key_input.trim()),
                        );
                        self.settings_api_key_input.clear();
                    }
                    if !self.settings_wago_key_input.trim().is_empty() {
                        let _ = db.set_setting(
                            SETTING_WAGO_API_KEY,
                            Some(self.settings_wago_key_input.trim()),
                        );
                        self.settings_wago_key_input.clear();
                    }
                    if !self.settings_github_token_input.trim().is_empty() {
                        let _ = db.set_setting(
                            SETTING_GITHUB_TOKEN,
                            Some(self.settings_github_token_input.trim()),
                        );
                        self.settings_github_token_input.clear();
                    }
                    let _ = db.set_setting(
                        SETTING_WOW_BASE_PATH,
                        Some(self.settings_wow_path_input.trim()),
                    );
                    let _ = db.set_setting(
                        SETTING_DEFAULT_CHANNEL,
                        Some(self.settings_channel_input.as_str()),
                    );
                    let _ = db.set_setting(
                        SETTING_CLOSE_TO_TRAY,
                        Some(if self.settings.close_to_tray {
                            "true"
                        } else {
                            "false"
                        }),
                    );
                    let _ = db.set_setting(
                        SETTING_SHOW_BG_ART,
                        Some(if self.settings.show_background_art {
                            "true"
                        } else {
                            "false"
                        }),
                    );
                }
                let paths = self.paths.clone();
                let inst_id = self.active_installation_id;
                Task::perform(
                    async move {
                        let mut snap = ops::load_snapshot(&paths, inst_id, false).await?;
                        snap.message = Some("Settings saved.".to_string());
                        Ok(snap)
                    },
                    Message::SnapshotLoaded,
                )
            }
            Message::TestCurseForge => {
                let candidate_key = if !self.settings_api_key_input.trim().is_empty() {
                    self.settings_api_key_input.trim().to_string()
                } else {
                    self.settings.curseforge_api_key.clone()
                };
                self.busy_text = Some("Testing CurseForge API key...".to_string());
                Task::perform(
                    ops::test_curseforge_key(candidate_key),
                    Message::CurseForgeTested,
                )
            }
            Message::CurseForgeTested(res) | Message::WagoTested(res) => {
                self.busy_text = None;
                match res {
                    Ok(msg) => self.banner = Some((msg, false)),
                    Err(err) => self.banner = Some((err, true)),
                }
                Task::none()
            }
            Message::TestWago => {
                let candidate_key = if !self.settings_wago_key_input.trim().is_empty() {
                    self.settings_wago_key_input.trim().to_string()
                } else {
                    self.settings.wago_api_key.clone()
                };
                self.busy_text = Some("Testing Wago Access Key...".to_string());
                Task::perform(ops::test_wago_key(candidate_key), Message::WagoTested)
            }
            Message::DetectClientsClicked => {
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.busy_text = Some("Detecting World of Warcraft installations...".to_string());
                let paths = self.paths.clone();
                let inst_id = self.active_installation_id;
                Task::perform(ops::detect_clients(paths, inst_id), Message::SnapshotLoaded)
            }
            Message::CreateSandboxClicked => {
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.busy_text = Some("Creating Safe Test Sandbox & scanning...".to_string());
                let paths = self.paths.clone();
                self.page = Page::MyAddons;
                self.selected_detail = None;
                Task::perform(ops::create_sandbox(paths), Message::SnapshotLoaded)
            }
            Message::DismissBanner => {
                self.banner = None;
                Task::none()
            }
            Message::WindowCloseRequested(id) => {
                if self.settings.close_to_tray {
                    iced::window::set_mode(id, iced::window::Mode::Hidden)
                } else {
                    tray::shutdown();
                    iced::exit()
                }
            }
            Message::TrayAction(action) => match action {
                TrayAction::Show => {
                    let restore = restore_window_task();
                    let badge = self.sync_update_badges(true);
                    restore.chain(badge)
                }
                TrayAction::CheckUpdates => {
                    let restore = restore_window_task().chain(self.sync_update_badges(true));
                    let check = self.update(Message::CheckUpdatesClicked);
                    Task::batch([restore, check])
                }
                TrayAction::Quit => {
                    tray::shutdown();
                    iced::exit()
                }
            },
            Message::TaskbarBadgeSynced(applied) => {
                if let Some(count) = applied {
                    self.last_badge_count = Some(count);
                }
                Task::none()
            }
            Message::CheckAppUpdateClicked => self.spawn_app_update_check(true, None),
            Message::AppUpdateEvent(ev) => match ev {
                AppUpdateEvent::Checking { manual } => {
                    if manual || !matches!(self.app_update_state, AppUpdateState::Ready(_)) {
                        self.app_update_state = AppUpdateState::Checking;
                    }
                    Task::none()
                }
                AppUpdateEvent::Downloading {
                    version,
                    downloaded,
                    total,
                } => {
                    self.app_update_state = AppUpdateState::Downloading {
                        version,
                        downloaded,
                        total,
                    };
                    Task::none()
                }
                AppUpdateEvent::Ready { update, manual } => {
                    let msg = format!(
                        "WowRust v{} is ready to install — click to restart & update.",
                        update.version
                    );
                    self.last_status_note = msg.clone();
                    if manual {
                        self.banner = Some((msg, false));
                    }
                    self.app_update_state = AppUpdateState::Ready(update);
                    Task::none()
                }
                AppUpdateEvent::UpToDate {
                    current_version,
                    manual,
                    ..
                } => {
                    if !matches!(self.app_update_state, AppUpdateState::Ready(_)) {
                        self.app_update_state = AppUpdateState::UpToDate;
                    }
                    if manual {
                        let msg = format!("WowRust v{current_version} is up to date.");
                        self.last_status_note = msg.clone();
                        self.banner = Some((msg, false));
                    }
                    Task::none()
                }
                AppUpdateEvent::Error { message, manual } => {
                    if manual {
                        self.banner = Some((format!("App update check failed: {message}"), true));
                    }
                    if !matches!(self.app_update_state, AppUpdateState::Ready(_)) {
                        self.app_update_state = AppUpdateState::Error(message);
                    }
                    Task::none()
                }
            },
            Message::RestartToApplyAppUpdate => {
                if let AppUpdateState::Ready(ref pending) = self.app_update_state {
                    crate::release_single_instance_mutex();
                    match updater::launch_staged_installer(pending) {
                        Ok(()) => {
                            tray::shutdown();
                            iced::exit()
                        }
                        Err(err) => {
                            let _ = crate::reacquire_single_instance_mutex();
                            self.banner = Some((format!("Could not launch updater: {err}"), true));
                            Task::none()
                        }
                    }
                } else {
                    Task::none()
                }
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let exp = self.active_expansion_theme();
        let palette = exp.palette();
        let sidebar = self.view_sidebar(palette);

        let body_content: Element<'_, Message> = if let Some(ref detail) = self.selected_detail {
            self.view_detail_page(detail, palette)
        } else {
            match self.page {
                Page::MyAddons => self.view_my_addons(palette),
                Page::Browse => self.view_browse(palette),
                Page::Activity => self.view_activity(palette),
                Page::Settings => self.view_settings(palette),
            }
        };

        let mut main_col = column![]
            .spacing(12)
            .width(Length::Fill)
            .height(Length::Fill);

        if let Some((ref msg, is_err)) = self.banner {
            main_col = main_col.push(
                container(
                    row![
                        text(msg).size(13).width(Length::Fill),
                        button(text("Dismiss").size(12))
                            .padding([4, 10])
                            .style(theme::secondary_button(palette))
                            .on_press(Message::DismissBanner),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([8, 12])
                .style(theme::banner_style(is_err)),
            );
        }

        main_col = main_col.push(container(body_content).width(Length::Fill).height(Length::Fill));

        let footer_text = self
            .busy_text
            .as_deref()
            .unwrap_or(self.last_status_note.as_str());
        let footer_badge_color = if self.busy_text.is_some() {
            palette.trim
        } else {
            palette.text_muted
        };
        let footer_strip = container(
            row![
                text(if self.busy_text.is_some() {
                    "WORKING"
                } else {
                    "STATUS"
                })
                .size(10)
                .color(footer_badge_color),
                text(footer_text)
                    .size(12)
                    .color(if self.busy_text.is_some() {
                        palette.text_primary
                    } else {
                        palette.text_muted
                    })
                    .width(Length::Fill),
                text(format!(
                    "{} Edition",
                    exp.badge_label(
                        self.active_installation()
                            .map(|i| i.flavor.as_str())
                            .unwrap_or("retail"),
                    )
                ))
                .size(11)
                .color(palette.text_muted),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([6, 12])
        .style(theme::status_footer_box(palette));

        main_col = main_col.push(footer_strip);

        let main_area = container(main_col)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([16, 20]);

        let foreground = row![sidebar, main_area]
            .width(Length::Fill)
            .height(Length::Fill);

        let base_bg = container(space().width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::solid_bg_box(palette.bg_root));

        let scrim = container(space().width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::scrim_overlay(palette));

        if self.settings.show_background_art
            && let Some(bg_handle) = self.bg_handles.get(&exp)
        {
            let bg_img = image(bg_handle.clone())
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(ContentFit::Cover);
            stack![base_bg, bg_img, scrim, foreground]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            stack![base_bg, scrim, foreground]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        }
    }

    fn render_addon_icon<'a>(
        &'a self,
        url: Option<&str>,
        name: &str,
        size: f32,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        if let Some(u) = url
            && let Some(handle) = self.image_handles.get(u.trim())
        {
            return container(
                image(handle.clone())
                    .width(size)
                    .height(size)
                    .content_fit(ContentFit::Cover),
            )
            .width(size)
            .height(size)
            .style(theme::icon_placeholder_box(palette))
            .into();
        }

        let initial = name
            .trim()
            .chars()
            .find(|c| c.is_ascii_alphanumeric())
            .unwrap_or('A')
            .to_ascii_uppercase()
            .to_string();

        container(text(initial).size((size * 0.42).round() as u32))
            .width(size)
            .height(size)
            .center_x(size)
            .center_y(size)
            .style(theme::icon_placeholder_box(palette))
            .into()
    }

    fn render_addon_icon_card<'a>(
        &'a self,
        url: Option<&str>,
        name: &str,
        size: f32,
        highlighted: bool,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        if let Some(u) = url
            && let Some(handle) = self.image_handles.get(u.trim())
        {
            return container(
                image(handle.clone())
                    .width(size)
                    .height(size)
                    .content_fit(ContentFit::Cover),
            )
            .width(size)
            .height(size)
            .style(theme::icon_card_box(palette, highlighted))
            .into();
        }

        let initial = name
            .trim()
            .chars()
            .find(|c| c.is_ascii_alphanumeric())
            .unwrap_or('A')
            .to_ascii_uppercase()
            .to_string();

        container(text(initial).size((size * 0.42).round() as u32))
            .width(size)
            .height(size)
            .center_x(size)
            .center_y(size)
            .style(theme::icon_card_box(palette, highlighted))
            .into()
    }

    fn view_sidebar(&self, palette: ThemePalette) -> Element<'_, Message> {
        let has_cf = !self.settings.curseforge_api_key.trim().is_empty();
        let has_wago = !self.settings.wago_api_key.trim().is_empty();
        let total_count = self.addons.len();
        let updates_count = self.addons.iter().filter(|a| a.has_update()).count();

        let brand = row![
            image(self.logo_handle.clone()).width(36).height(36),
            column![
                text("WowRust").size(19).color(palette.text_primary),
                text(concat!("v", env!("CARGO_PKG_VERSION")))
                    .size(11)
                    .color(palette.text_muted),
            ]
            .spacing(1),
        ]
        .spacing(10)
        .align_y(Vertical::Center);

        let my_addons_label = if total_count > 0 {
            format!("My Addons ({total_count})")
        } else {
            "My Addons".to_string()
        };

        let my_addons_btn: Element<'_, Message> = {
            let active = self.page == Page::MyAddons && self.selected_detail.is_none();
            let icon_col = if active {
                palette.trim
            } else {
                palette.text_muted
            };
            let mut inner = row![
                icons::icon(Icon::Packages, 16.0, icon_col),
                text(my_addons_label).size(14).width(Length::Fill),
            ]
            .spacing(9)
            .align_y(Vertical::Center);
            if updates_count > 0 {
                inner = inner.push(
                    container(text(updates_count.to_string()).size(10))
                        .padding([2, 6])
                        .style(theme::badge_style(palette.trim)),
                );
            }
            let btn = button(inner)
                .width(Length::Fill)
                .padding([10, 13])
                .style(theme::nav_button(palette, active))
                .on_press(Message::Navigate(Page::MyAddons));
            if active {
                ornate::wrap_ornate(btn, OrnateKind::ActiveNav, palette, Length::Fill)
            } else {
                btn.into()
            }
        };

        let nav = column![
            my_addons_btn,
            self.nav_btn("Explore Addons", Icon::Compass, Page::Browse, palette),
            self.nav_btn("Activity Log", Icon::History, Page::Activity, palette),
            self.nav_btn("Settings", Icon::Settings, Page::Settings, palette),
        ]
        .spacing(5);

        let mut clients_col = column![
            text("GAME CLIENTS").size(11).color(palette.text_muted),
        ]
        .spacing(5);

        if self.installations.is_empty() {
            clients_col = clients_col.push(
                text("No WoW client detected")
                    .size(12)
                    .color(palette.text_muted),
            );
        } else {
            for inst in &self.installations {
                let is_active = self.active_installation().is_some_and(|a| a.id == inst.id);
                let icon_handle = self.client_icon_handle(inst);
                let label = format_client_label(inst);
                let inst_clone = inst.clone();
                let mut client_row = row![
                    image(icon_handle).width(22).height(22),
                    text(label).size(12).width(Length::Fill),
                ]
                .spacing(8)
                .align_y(Vertical::Center);
                if is_active {
                    client_row = client_row.push(icons::icon(Icon::Sparkle, 14.0, palette.accent));
                }
                clients_col = clients_col.push(
                    button(client_row)
                        .width(Length::Fill)
                        .padding([8, 10])
                        .style(theme::client_button(palette, is_active))
                        .on_press(Message::SelectInstallation(inst_clone)),
                );
            }
        }

        let resources_col = column![
            text("RESOURCES").size(11).color(palette.text_muted),
            resource_row(
                "CurseForge",
                Icon::CurseForge,
                palette.text_primary,
                has_cf,
                true,
                palette,
            ),
            resource_row("Wago", Icon::Wago, palette.trim, has_wago, true, palette),
            resource_row(
                "GitHub",
                Icon::GitHub,
                palette.text_primary,
                true,
                false,
                palette,
            ),
            resource_row(
                "WoWInterface",
                Icon::WoWInterface,
                palette.trim,
                true,
                false,
                palette,
            ),
        ]
        .spacing(6);

        let folder_path = self
            .active_installation()
            .map(|i| shorten_path(&i.addons_path, 26))
            .unwrap_or_else(|| "No installation selected".to_string());

        let folder_card = container(
            row![
                column![
                    text("WoW AddOns Folder:")
                        .size(10)
                        .color(palette.text_muted),
                    text(folder_path).size(11).color(palette.text_primary),
                ]
                .spacing(2)
                .width(Length::Fill),
                button(
                    row![
                        icons::icon(Icon::FolderOpen, 13.0, palette.text_primary),
                        text("Open").size(11),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([5, 9])
                .style(theme::secondary_button(palette))
                .on_press_maybe(
                    self.active_installation()
                        .is_some()
                        .then_some(Message::OpenActiveAddonsFolder),
                ),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([8, 10])
        .style(theme::card_box(palette));

        let mut sidebar_items = column![brand].spacing(8).height(Length::Fill);

        match &self.app_update_state {
            AppUpdateState::Ready(pending) => {
                let badge_btn = button(
                    row![
                        icons::icon(Icon::Download, 14.0, palette.trim),
                        column![
                            text(format!("WowRust v{} ready", pending.version))
                                .size(11)
                                .color(palette.text_primary),
                            text("Click to restart & update")
                                .size(10)
                                .color(palette.trim),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([7, 10])
                .style(theme::flat_transparent_button(palette))
                .on_press(Message::RestartToApplyAppUpdate);
                sidebar_items = sidebar_items.push(ornate::wrap_ornate(
                    badge_btn,
                    OrnateKind::OrnateButton { disabled: false },
                    palette,
                    Length::Fill,
                ));
            }
            AppUpdateState::Downloading {
                version,
                downloaded,
                total,
            } => {
                let frac = match total {
                    Some(t) if *t > 0 => (*downloaded as f32 / *t as f32).clamp(0.0, 1.0),
                    _ => 0.0,
                };
                let dl_badge = container(
                    column![
                        text(format!("Downloading v{version}...")).size(11).color(palette.trim),
                        progress_bar(0.0..=1.0, frac)
                            .length(Length::Fill)
                            .girth(6)
                            .style(theme::download_progress_bar(palette)),
                    ]
                    .spacing(4),
                )
                .width(Length::Fill)
                .padding([7, 10])
                .style(theme::elevated_box(palette));
                sidebar_items = sidebar_items.push(dl_badge);
            }
            _ => {}
        }

        let sidebar_inner = container(
            sidebar_items
                .push(space().height(4))
                .push(nav)
                .push(space().height(8))
                .push(clients_col)
                .push(space().height(8))
                .push(resources_col)
                .push(space().height(Length::Fill))
                .push(folder_card),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(14);

        ornate::wrap_ornate_sized(
            sidebar_inner,
            OrnateKind::LiquidGlassSidebar,
            palette,
            Length::Fixed(248.0),
            Length::Fill,
        )
    }

    fn nav_btn<'a>(
        &self,
        label: &'a str,
        icon_kind: Icon,
        target: Page,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        let active = self.page == target && self.selected_detail.is_none();
        let icon_col = if active {
            palette.trim
        } else {
            palette.text_muted
        };
        let btn = button(
            row![
                icons::icon(icon_kind, 16.0, icon_col),
                text(label).size(14).width(Length::Fill),
            ]
            .spacing(9)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([10, 13])
        .style(theme::nav_button(palette, active))
        .on_press(Message::Navigate(target));
        if active {
            ornate::wrap_ornate(btn, OrnateKind::ActiveNav, palette, Length::Fill)
        } else {
            btn.into()
        }
    }

    fn view_my_addons(&self, palette: ThemePalette) -> Element<'_, Message> {
        let active = self.active_installation();
        let is_busy = self.busy_text.is_some();

        let mut title_row = row![text("My Addons").size(24).color(palette.text_primary)]
            .spacing(10)
            .align_y(Vertical::Center);
        if let Some(inst) = active {
            let exp_label = format_client_label(inst);
            title_row = title_row.push(
                container(text(exp_label).size(11))
                    .padding([4, 10])
                    .style(theme::badge_style(palette.trim)),
            );
            if inst.is_sandbox {
                title_row = title_row.push(
                    container(text("SANDBOX").size(10))
                        .padding([3, 8])
                        .style(theme::badge_style(theme::ACCENT_GOLD)),
                );
            }
        }

        let eligible_updates = self
            .addons
            .iter()
            .filter(|a| !a.is_ignored && a.allow_distribution && a.status == "update_available")
            .count();

        let actions = row![
            ornate_action_button(
                format!("Update All ({eligible_updates})"),
                Icon::Download,
                is_busy || eligible_updates == 0,
                (!is_busy && eligible_updates > 0).then_some(Message::UpdateAllClicked),
                [9, 16],
                13,
                palette,
            ),
            button(
                row![
                    icons::icon(Icon::Refresh, 14.0, palette.text_primary),
                    text("Check for Updates").size(13),
                ]
                .spacing(7)
                .align_y(Vertical::Center),
            )
            .padding([9, 14])
            .style(theme::secondary_button(palette))
            .on_press_maybe(
                (!is_busy && active.is_some()).then_some(Message::CheckUpdatesClicked)
            ),
            button(
                row![
                    icons::icon(Icon::Scan, 14.0, palette.text_primary),
                    text("Re-Scan").size(13),
                ]
                .spacing(7)
                .align_y(Vertical::Center),
            )
            .padding([9, 14])
            .style(theme::secondary_button(palette))
            .on_press_maybe((!is_busy && active.is_some()).then_some(Message::ScanClicked)),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        let top_bar = row![title_row, space().width(Length::Fill), actions]
            .spacing(12)
            .align_y(Vertical::Center);

        let search_box = container(
            row![
                icons::icon(Icon::Search, 15.0, palette.text_muted),
                text_input(
                    "Search by addon name, author, or folder...",
                    &self.addon_search,
                )
                .on_input(Message::AddonSearchChanged)
                .padding([7, 4])
                .width(Length::Fill)
                .style(theme::transparent_input(palette)),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([2, 10])
        .style(theme::card_box(palette));

        let mut filter_row = row![].spacing(6).align_y(Vertical::Center);
        for f in AddonFilter::ALL {
            let count = self.addons.iter().filter(|a| matches_filter(a, f)).count();
            let active_f = self.addon_filter == f;
            let is_upd = f == AddonFilter::Updates && count > 0;
            filter_row = filter_row.push(
                button(text(format!("{} ({count})", f.label())).size(12))
                    .padding([6, 12])
                    .style(theme::filter_pill_button(palette, active_f, is_upd))
                    .on_press(Message::SetAddonFilter(f)),
            );
        }

        let view_toggle = container(
            row![
                button(
                    row![
                        icons::icon(
                            Icon::Grid,
                            13.0,
                            if self.addon_view_mode == AddonViewMode::Cards {
                                palette.text_primary
                            } else {
                                palette.text_muted
                            },
                        ),
                        text("Cards").size(12),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([5, 10])
                .style(theme::view_toggle_button(
                    palette,
                    self.addon_view_mode == AddonViewMode::Cards,
                ))
                .on_press(Message::SetAddonViewMode(AddonViewMode::Cards)),
                button(
                    row![
                        icons::icon(
                            Icon::List,
                            13.0,
                            if self.addon_view_mode == AddonViewMode::Rows {
                                palette.text_primary
                            } else {
                                palette.text_muted
                            },
                        ),
                        text("Rows").size(12),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([5, 10])
                .style(theme::view_toggle_button(
                    palette,
                    self.addon_view_mode == AddonViewMode::Rows,
                ))
                .on_press(Message::SetAddonViewMode(AddonViewMode::Rows)),
            ]
            .spacing(4),
        )
        .padding(3)
        .style(theme::card_box(palette));

        let controls_row = row![filter_row, space().width(Length::Fill), view_toggle]
            .spacing(10)
            .align_y(Vertical::Center);

        let mut root = column![top_bar, search_box, controls_row]
            .spacing(10)
            .height(Length::Fill);

        if self.settings.curseforge_api_key.trim().is_empty()
            && self.settings.wago_api_key.trim().is_empty()
        {
            root = root.push(
                container(
                    row![
                        text("Add a CurseForge API key or Wago Access Key in Settings to match fingerprints and download updates.")
                            .size(13)
                            .width(Length::Fill),
                        button(text("Open Settings").size(12))
                            .padding([6, 12])
                            .style(theme::primary_glow_button(palette))
                            .on_press(Message::Navigate(Page::Settings)),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding(10)
                .style(theme::banner_style(false)),
            );
        }

        let query_lower = self.addon_search.trim().to_ascii_lowercase();
        let filtered: Vec<&InstalledAddon> = self
            .addons
            .iter()
            .filter(|a| matches_filter(a, self.addon_filter))
            .filter(|a| {
                query_lower.is_empty()
                    || a.name.to_ascii_lowercase().contains(&query_lower)
                    || a.primary_folder.to_ascii_lowercase().contains(&query_lower)
                    || a.folders_json.to_ascii_lowercase().contains(&query_lower)
                    || a.author
                        .as_deref()
                        .is_some_and(|au| au.to_ascii_lowercase().contains(&query_lower))
            })
            .collect();

        let content_elem: Element<'_, Message> = if filtered.is_empty() {
            container(
                column![
                    text(if self.addons.is_empty() {
                        "No addons scanned yet for this installation."
                    } else {
                        "No addons match your current filter."
                    })
                    .size(15)
                    .color(palette.text_muted),
                    button(text("Scan Now").size(13))
                        .padding([8, 14])
                        .style(theme::primary_glow_button(palette))
                        .on_press_maybe(
                            (!is_busy && active.is_some()).then_some(Message::ScanClicked)
                        ),
                ]
                .spacing(10)
                .align_x(Horizontal::Center),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(theme::card_box(palette))
            .into()
        } else {
            let mut list_col = column![].spacing(10).width(Length::Fill);
            match self.addon_view_mode {
                AddonViewMode::Cards => {
                    for pair in filtered.chunks(2) {
                        let left = self.view_addon_card(pair[0], is_busy, palette);
                        let right: Element<'_, Message> = if let Some(second) = pair.get(1) {
                            self.view_addon_card(second, is_busy, palette)
                        } else {
                            space().width(Length::FillPortion(1)).into()
                        };
                        list_col = list_col.push(row![left, right].spacing(10).width(Length::Fill));
                    }
                }
                AddonViewMode::Rows => {
                    for addon in filtered {
                        list_col = list_col.push(self.view_addon_row(addon, is_busy, palette));
                    }
                }
            }
            vertical_scrollable(list_col, palette).into()
        };

        root = root.push(
            container(content_elem)
                .width(Length::Fill)
                .height(Length::Fill),
        );
        root.into()
    }

    fn view_addon_card<'a>(
        &'a self,
        addon: &'a InstalledAddon,
        is_busy: bool,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        let folders = addon.folders();
        let transfer_stage = addon
            .external_id
            .as_deref()
            .and_then(|id| self.addon_transfers.get(&transfer_key(&addon.provider, id)));

        let has_update = addon.has_update();
        let is_manual_update = has_update && !addon.allow_distribution;
        let is_highlighted = has_update || transfer_stage.is_some();

        let icon = self.render_addon_icon_card(
            addon.thumbnail_url.as_deref(),
            &addon.name,
            56.0,
            is_highlighted,
            palette,
        );

        let status_badge = render_status_badge(addon, transfer_stage, palette);

        let title_str = truncate_chars(&addon.name, 30);
        let author_str = match addon.author.as_deref() {
            Some(a) if !a.trim().is_empty() => truncate_chars(a.trim(), 28),
            _ => truncate_chars(&addon.primary_folder, 28),
        };

        let mut folder_pills = row![
            container(
                text(truncate_chars(&addon.primary_folder, 22))
                    .size(10)
                    .wrapping(text::Wrapping::None),
            )
            .padding([2, 7])
            .style(theme::tag_pill_box(palette)),
        ]
        .spacing(5)
        .align_y(Vertical::Center);
        if folders.len() > 1 {
            folder_pills = folder_pills.push(
                container(
                    text(format!("+{} folders", folders.len() - 1))
                        .size(10)
                        .wrapping(text::Wrapping::None),
                )
                .padding([2, 6])
                .style(theme::tag_pill_box(palette)),
            );
        }

        let identity_btn = button(
            row![
                icon,
                column![
                    text(title_str)
                        .size(16)
                        .color(palette.text_primary)
                        .wrapping(text::Wrapping::None),
                    text(author_str)
                        .size(12)
                        .color(palette.text_muted)
                        .wrapping(text::Wrapping::None),
                    folder_pills,
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Vertical::Center),
        )
        .padding(0)
        .width(Length::Fill)
        .style(theme::flat_transparent_button(palette))
        .on_press(Message::OpenInstalledDetail(addon.id));

        let addon_id = addon.id;
        let ch_picker = pick_list(
            ReleaseChannel::ALL.as_slice(),
            Some(ReleaseChannel::from_str_lossy(&addon.release_channel)),
            move |ch| Message::ChangeAddonChannel(addon_id, ch),
        )
        .text_size(11)
        .padding([4, 8])
        .style(theme::dark_pick_list(palette));

        let right_meta = column![status_badge, ch_picker]
            .spacing(7)
            .align_x(Horizontal::Right);

        let top_row = row![identity_btn, right_meta]
            .spacing(10)
            .align_y(Vertical::Top);

        let mut left_meta = row![].spacing(8).align_y(Vertical::Center);
        if addon.external_id.is_some() {
            let pkind = ProviderKind::from_str_lossy(&addon.provider);
            let pcolor = provider_badge_color(pkind, palette);
            left_meta = left_meta.push(
                container(text(pkind.label()).size(10))
                    .padding([2, 7])
                    .style(theme::badge_style(pcolor)),
            );
        }

        let ver_str = if has_update {
            format!(
                "{} -> {}",
                truncate_chars(addon.installed_version.as_deref().unwrap_or("-"), 12),
                truncate_chars(addon.latest_version.as_deref().unwrap_or("-"), 12),
            )
        } else {
            truncate_chars(
                addon
                    .installed_version
                    .as_deref()
                    .or(addon.latest_version.as_deref())
                    .unwrap_or("-"),
                20,
            )
        };
        let ver_color = if has_update {
            if is_manual_update {
                theme::ACCENT_GOLD
            } else {
                palette.trim
            }
        } else {
            palette.text_muted
        };
        left_meta = left_meta.push(
            text(ver_str)
                .size(11)
                .color(ver_color)
                .wrapping(text::Wrapping::None),
        );

        let transfer_key_opt = addon
            .external_id
            .as_deref()
            .map(|id| transfer_key(&addon.provider, id));
        let mut action_btns = row![].spacing(6).align_y(Vertical::Center);
        if let Some(stage) = transfer_stage {
            action_btns = action_btns.push(render_transfer_progress_with_cancel(
                stage,
                transfer_key_opt.as_deref(),
                155.0,
                palette,
            ));
        } else if addon.status == "update_available" && !addon.is_ignored {
            if addon.allow_distribution {
                action_btns = action_btns.push(ornate_action_button(
                    "Update",
                    Icon::Download,
                    is_busy,
                    (!is_busy).then(|| Message::UpdateAddon(addon.clone())),
                    [6, 12],
                    12,
                    palette,
                ));
            } else {
                action_btns = action_btns.push(ornate_action_button(
                    "Download",
                    Icon::Download,
                    is_busy,
                    (!is_busy).then(|| Message::StartManualUpdate(addon.clone())),
                    [6, 12],
                    12,
                    palette,
                ));
            }
        }

        action_btns = action_btns.push(ignore_action_button(addon, [5, 8], 11, palette));

        if self.confirm_uninstall_id == Some(addon.id) {
            action_btns = action_btns
                .push(confirm_remove_button("Confirm", is_busy, addon, [5, 8], 11))
                .push(
                    button(text("Cancel").size(11))
                        .padding([5, 8])
                        .style(theme::secondary_button(palette))
                        .on_press(Message::CancelUninstall),
                );
        } else {
            action_btns = action_btns.push(remove_action_button(addon.id, [5, 8], 11));
        }

        let bottom_row = row![left_meta, space().width(Length::Fill), action_btns]
            .spacing(8)
            .align_y(Vertical::Center);

        let inner = container(
            column![top_row, space().height(Length::Fill), bottom_row]
                .spacing(10)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding([13, 15]);
        let kind = if is_highlighted {
            OrnateKind::UpdateCard {
                is_manual: is_manual_update,
            }
        } else {
            OrnateKind::LiquidGlassCard
        };
        ornate::wrap_ornate_sized(
            inner,
            kind,
            palette,
            Length::FillPortion(1),
            Length::Fixed(138.0),
        )
    }

    fn view_addon_row<'a>(
        &'a self,
        addon: &'a InstalledAddon,
        is_busy: bool,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        let folders = addon.folders();
        let icon = self.render_addon_icon(addon.thumbnail_url.as_deref(), &addon.name, 36.0, palette);

        let mut meta_row = row![text(&addon.name).size(14).color(palette.text_primary)]
            .spacing(6)
            .align_y(Vertical::Center);

        if addon.external_id.is_some() {
            let pkind = ProviderKind::from_str_lossy(&addon.provider);
            let pcolor = provider_badge_color(pkind, palette);
            meta_row = meta_row.push(
                container(text(pkind.short_label()).size(10))
                    .padding([2, 6])
                    .style(theme::badge_style(pcolor)),
            );
        }

        if folders.len() > 1 {
            meta_row = meta_row.push(
                container(text(format!("{} folders", folders.len())).size(10))
                    .padding([2, 6])
                    .style(theme::badge_style(palette.text_muted)),
            );
        }

        let subtitle = match addon.author.as_deref() {
            Some(a) if !a.is_empty() => format!("{} • by {a}", addon.primary_folder),
            _ => addon.primary_folder.clone(),
        };

        let transfer_stage = addon
            .external_id
            .as_deref()
            .and_then(|id| self.addon_transfers.get(&transfer_key(&addon.provider, id)));

        let status_badge = render_status_badge(addon, transfer_stage, palette);

        let ver_text = format!(
            "{} -> {}",
            addon.installed_version.as_deref().unwrap_or("-"),
            addon.latest_version.as_deref().unwrap_or("-")
        );

        let addon_id = addon.id;
        let ch_picker = pick_list(
            ReleaseChannel::ALL.as_slice(),
            Some(ReleaseChannel::from_str_lossy(&addon.release_channel)),
            move |ch| Message::ChangeAddonChannel(addon_id, ch),
        )
        .text_size(12)
        .padding([4, 8])
        .style(theme::dark_pick_list(palette));

        let transfer_key_opt = addon
            .external_id
            .as_deref()
            .map(|id| transfer_key(&addon.provider, id));
        let mut btns = row![].spacing(6).align_y(Vertical::Center);
        if let Some(stage) = transfer_stage {
            btns = btns.push(render_transfer_progress_with_cancel(
                stage,
                transfer_key_opt.as_deref(),
                165.0,
                palette,
            ));
        } else if addon.status == "update_available" && !addon.is_ignored {
            if addon.allow_distribution {
                btns = btns.push(ornate_action_button(
                    "Update",
                    Icon::Download,
                    is_busy,
                    (!is_busy).then(|| Message::UpdateAddon(addon.clone())),
                    [6, 11],
                    12,
                    palette,
                ));
            } else {
                btns = btns.push(ornate_action_button(
                    "Download",
                    Icon::Download,
                    is_busy,
                    (!is_busy).then(|| Message::StartManualUpdate(addon.clone())),
                    [6, 11],
                    12,
                    palette,
                ));
            }
        }

        btns = btns.push(ignore_action_button(addon, [5, 8], 12, palette));

        if self.confirm_uninstall_id == Some(addon.id) {
            btns = btns
                .push(confirm_remove_button("Confirm", is_busy, addon, [5, 8], 12))
                .push(
                    button(text("Cancel").size(12))
                        .padding([5, 8])
                        .style(theme::secondary_button(palette))
                        .on_press(Message::CancelUninstall),
                );
        } else {
            btns = btns.push(remove_action_button(addon.id, [5, 8], 12));
        }

        let has_update = addon.has_update();
        let is_manual_update = has_update && !addon.allow_distribution;
        let is_highlighted = has_update || transfer_stage.is_some();

        let identity_btn = button(
            row![
                icon,
                column![meta_row, text(subtitle).size(11).color(palette.text_muted)].spacing(3),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .padding([2, 4])
        .width(Length::FillPortion(4))
        .style(theme::flat_transparent_button(palette))
        .on_press(Message::OpenInstalledDetail(addon.id));

        let ver_color = if has_update {
            if is_manual_update {
                theme::ACCENT_GOLD
            } else {
                palette.trim
            }
        } else {
            palette.text_muted
        };

        let mut content_row = row![].spacing(10).align_y(Vertical::Center);
        if is_highlighted {
            let bar_color = if is_manual_update || transfer_stage.is_some() {
                theme::ACCENT_GOLD
            } else {
                palette.accent
            };
            content_row = content_row.push(
                container(space().width(4).height(38))
                    .width(4)
                    .style(theme::accent_bar_box(bar_color)),
            );
        }
        content_row = content_row
            .push(identity_btn)
            .push(container(status_badge).width(Length::FillPortion(2)))
            .push(
                text(ver_text)
                    .size(12)
                    .color(ver_color)
                    .width(Length::FillPortion(3)),
            )
            .push(container(ch_picker).width(Length::FillPortion(2)))
            .push(btns);

        let inner = container(content_row)
            .width(Length::Fill)
            .padding([9, 12]);
        let kind = if is_highlighted {
            OrnateKind::UpdateCard {
                is_manual: is_manual_update,
            }
        } else {
            OrnateKind::LiquidGlassCard
        };
        ornate::wrap_ornate(inner, kind, palette, Length::Fill)
    }

    fn view_detail_page<'a>(
        &'a self,
        detail: &'a AddonDetailData,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        let is_busy = self.busy_text.is_some();
        let icon =
            self.render_addon_icon(detail.thumbnail_url.as_deref(), &detail.name, 48.0, palette);

        let subtitle = match (detail.author.as_deref(), detail.version_label.as_deref()) {
            (Some(a), Some(v)) if !a.is_empty() => format!("By {a}  •  {v}"),
            (Some(a), _) if !a.is_empty() => format!("By {a}"),
            (_, Some(v)) => v.to_string(),
            _ => "Local Addon".to_string(),
        };

        let title_meta = column![
            row![
                text(&detail.name).size(20).color(palette.text_primary),
                if let Some(dl) = detail.download_count {
                    container(text(format!("{} downloads", format_downloads_words(dl))).size(11))
                        .padding([2, 8])
                        .style(theme::badge_style(palette.accent))
                } else {
                    container(space().width(0))
                },
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            text(subtitle).size(12).color(palette.text_muted),
        ]
        .spacing(3)
        .width(Length::Fill);

        let header = row![
            icon,
            title_meta,
            button(text("Close").size(13))
                .padding([7, 14])
                .style(theme::secondary_button(palette))
                .on_press(Message::CloseAddonDetail),
        ]
        .spacing(12)
        .align_y(Vertical::Center);

        let preview_label = if detail.screenshots.is_empty() {
            "Previews".to_string()
        } else {
            format!("Previews ({})", detail.screenshots.len())
        };

        let tabs = row![
            button(text("Description").size(13))
                .width(Length::Fill)
                .padding([9, 12])
                .style(theme::tab_button(
                    palette,
                    self.detail_tab == DetailTab::Description,
                ))
                .on_press(Message::SelectDetailTab(DetailTab::Description)),
            button(text("Changelog").size(13))
                .width(Length::Fill)
                .padding([9, 12])
                .style(theme::tab_button(
                    palette,
                    self.detail_tab == DetailTab::Changelog,
                ))
                .on_press(Message::SelectDetailTab(DetailTab::Changelog)),
            button(text(preview_label).size(13))
                .width(Length::Fill)
                .padding([9, 12])
                .style(theme::tab_button(
                    palette,
                    self.detail_tab == DetailTab::Previews,
                ))
                .on_press(Message::SelectDetailTab(DetailTab::Previews)),
        ]
        .spacing(8);

        let tab_body: Element<'_, Message> = match self.detail_tab {
            DetailTab::Description => self.view_detail_description_tab(detail, palette),
            DetailTab::Changelog => self.view_detail_changelog_tab(detail, palette),
            DetailTab::Previews => self.view_detail_previews_tab(detail, palette),
        };

        let mut footer_left = row![].spacing(8).align_y(Vertical::Center);
        if let Some(ref installed) = detail.installed_addon {
            if self.confirm_uninstall_id == Some(installed.id) {
                footer_left = footer_left
                    .push(confirm_remove_button(
                        "Confirm Remove",
                        is_busy,
                        installed,
                        [7, 12],
                        12,
                    ))
                    .push(
                        button(text("Cancel").size(12))
                            .padding([7, 12])
                            .style(theme::secondary_button(palette))
                            .on_press(Message::CancelUninstall),
                    );
            } else {
                footer_left = footer_left.push(remove_action_button(installed.id, [7, 14], 12));
            }
        }

        let mut footer_right = row![].spacing(8).align_y(Vertical::Center);
        if let Some(ref url) = detail.website_url {
            let view_label = format!(
                "View on {}",
                ProviderKind::from_str_lossy(&detail.provider).label()
            );
            footer_right = footer_right.push(
                button(text(view_label).size(12))
                    .padding([7, 14])
                    .style(theme::secondary_button(palette))
                    .on_press(Message::OpenExternalUrl(url.clone())),
            );
        }

        let transfer_key_opt = detail
            .external_id
            .as_deref()
            .map(|id| transfer_key(&detail.provider, id));
        let transfer_stage = transfer_key_opt
            .as_deref()
            .and_then(|k| self.addon_transfers.get(k));

        if let Some(ref installed) = detail.installed_addon {
            if let Some(stage) = transfer_stage {
                footer_right = footer_right.push(render_transfer_progress_with_cancel(
                    stage,
                    transfer_key_opt.as_deref(),
                    220.0,
                    palette,
                ));
            } else if installed.status == "update_available" && installed.allow_distribution {
                footer_right = footer_right.push(ornate_action_button(
                    "Update Now",
                    Icon::Download,
                    is_busy,
                    (!is_busy).then(|| Message::UpdateAddon(installed.clone())),
                    [8, 14],
                    12,
                    palette,
                ));
            } else if installed.status == "update_available" {
                footer_right = footer_right.push(ornate_action_button(
                    "Download Update",
                    Icon::Download,
                    is_busy,
                    (!is_busy).then(|| Message::StartManualUpdate(installed.clone())),
                    [8, 14],
                    12,
                    palette,
                ));
            } else {
                footer_right = footer_right.push(
                    container(
                        text(if installed.status == "unmatched" {
                            "Unmatched"
                        } else {
                            "Up to date"
                        })
                        .size(12),
                    )
                    .padding([7, 14])
                    .style(theme::badge_style(theme::ACCENT_EMERALD)),
                );
            }
        } else if let Some(ref ext_id) = detail.external_id {
            let already = self.addons.iter().any(|a| {
                a.provider == detail.provider && a.external_id.as_deref() == Some(ext_id.as_str())
            });
            if let Some(stage) = transfer_stage {
                footer_right = footer_right.push(render_transfer_progress_with_cancel(
                    stage,
                    transfer_key_opt.as_deref(),
                    220.0,
                    palette,
                ));
            } else if already {
                footer_right = footer_right.push(
                    container(text("Installed").size(12))
                        .padding([7, 14])
                        .style(theme::badge_style(theme::ACCENT_EMERALD)),
                );
            } else if detail.allow_distribution {
                let prov_clone = detail.provider.clone();
                let ext_clone = ext_id.clone();
                footer_right = footer_right.push(ornate_action_button(
                    "Install",
                    Icon::Download,
                    is_busy || self.active_installation_id.is_none(),
                    (!is_busy && self.active_installation_id.is_some()).then(|| {
                        Message::InstallFromDetail(prov_clone.clone(), ext_clone.clone())
                    }),
                    [8, 16],
                    12,
                    palette,
                ));
            } else {
                let prov_clone = detail.provider.clone();
                let ext_clone = ext_id.clone();
                footer_right = footer_right.push(ornate_action_button(
                    "Download",
                    Icon::Download,
                    is_busy || self.active_installation_id.is_none(),
                    (!is_busy && self.active_installation_id.is_some()).then(|| {
                        Message::StartManualRemoteInstall(prov_clone.clone(), ext_clone.clone())
                    }),
                    [8, 16],
                    12,
                    palette,
                ));
            }
        }

        let footer =
            row![footer_left, space().width(Length::Fill), footer_right].align_y(Vertical::Center);

        container(
            column![
                header,
                tabs,
                container(tab_body).height(Length::Fill),
                footer
            ]
            .spacing(14)
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(16)
        .style(theme::card_box(palette))
        .into()
    }

    fn view_detail_description_tab<'a>(
        &'a self,
        detail: &'a AddonDetailData,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        let mut col = column![].spacing(12).width(Length::Fill);

        let desc_text = detail
            .description
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| detail.summary.as_deref().filter(|s| !s.trim().is_empty()))
            .unwrap_or(if self.detail_loading {
                "Loading description..."
            } else {
                "No description provided."
            });

        col = col.push(
            container(text(desc_text).size(13).color(palette.text_primary))
                .width(Length::Fill)
                .padding(14)
                .style(theme::elevated_box(palette)),
        );

        if let Some(ref addon) = detail.installed_addon {
            let folders = addon.folders();
            let fp_text = addon
                .fingerprint
                .map(|v| v.to_string())
                .unwrap_or_else(|| "None".to_string());
            let ext_text = addon.external_id.as_deref().unwrap_or("Unmatched");
            let prov_label = ProviderKind::from_str_lossy(&addon.provider).label();
            let addon_id = addon.id;

            col = col.push(
                container(
                    column![
                        text("Local Installation Details")
                            .size(13)
                            .color(palette.trim),
                        text(format!(
                            "{prov_label} ID: #{ext_text}   •   Fingerprint (u32): {fp_text}"
                        ))
                        .size(12),
                        text(format!(
                            "Installed: {}   •   Latest: {}",
                            addon.installed_version.as_deref().unwrap_or("-"),
                            addon.latest_version.as_deref().unwrap_or("-")
                        ))
                        .size(12),
                        text(format!(
                            "Folders ({}): {}",
                            folders.len(),
                            folders.join(", ")
                        ))
                        .size(12)
                        .color(palette.text_muted),
                        checkbox(addon.auto_update)
                            .label("Auto-update eligible")
                            .on_toggle(move |v| Message::ToggleAutoUpdate(addon_id, v))
                            .size(16),
                    ]
                    .spacing(6),
                )
                .width(Length::Fill)
                .padding(14)
                .style(theme::elevated_box(palette)),
            );
        }

        if !detail.activities.is_empty() {
            let mut act_col = column![text("Recent Activity").size(13).color(palette.trim)].spacing(6);
            for act in detail.activities.iter().take(8) {
                act_col = act_col.push(
                    container(
                        row![
                            text(act.message.as_deref().unwrap_or(&act.action))
                                .size(12)
                                .width(Length::Fill),
                            text(&act.created_at).size(11).color(palette.text_muted),
                        ]
                        .spacing(8),
                    )
                    .width(Length::Fill)
                    .padding(8)
                    .style(theme::elevated_box(palette)),
                );
            }
            col = col.push(act_col);
        }

        vertical_scrollable(col, palette).into()
    }

    fn view_detail_changelog_tab<'a>(
        &'a self,
        detail: &'a AddonDetailData,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        let text_str = detail
            .changelog
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(if self.detail_loading {
                "Fetching latest changelog..."
            } else {
                "No changelog provided for this release."
            });

        container(vertical_scrollable(
            text(text_str).size(13).color(palette.text_primary),
            palette,
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(14)
        .style(theme::elevated_box(palette))
        .into()
    }

    fn view_detail_previews_tab<'a>(
        &'a self,
        detail: &'a AddonDetailData,
        palette: ThemePalette,
    ) -> Element<'a, Message> {
        if detail.screenshots.is_empty() {
            return container(
                text(if self.detail_loading {
                    "Loading screenshots..."
                } else {
                    "No screenshots provided by the author."
                })
                .size(14)
                .color(palette.text_muted),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(theme::elevated_box(palette))
            .into();
        }

        let count = detail.screenshots.len();
        let active_idx = self.selected_screenshot_idx.min(count - 1);
        let active_sc = &detail.screenshots[active_idx];

        let mut thumb_strip = row![].spacing(10).width(Length::Fill);
        for (idx, sc) in detail.screenshots.iter().enumerate() {
            let thumb_src = sc.thumbnail_url.as_deref().unwrap_or(&sc.url);
            let inner: Element<'_, Message> = if let Some(handle) = self
                .image_handles
                .get(thumb_src)
                .or_else(|| self.image_handles.get(&sc.url))
            {
                image(handle.clone())
                    .width(Length::Fill)
                    .height(145)
                    .content_fit(ContentFit::Contain)
                    .into()
            } else {
                container(text("Loading preview...").size(12).color(palette.text_muted))
                    .width(Length::Fill)
                    .height(145)
                    .center_x(Length::Fill)
                    .center_y(145)
                    .into()
            };

            let label = if sc.title.trim().is_empty() {
                format!("Screenshot {}", idx + 1)
            } else {
                sc.title.clone()
            };

            thumb_strip = thumb_strip.push(
                button(
                    column![inner, text(label).size(11).color(palette.text_primary)]
                        .spacing(6)
                        .align_x(Horizontal::Center),
                )
                .width(220)
                .padding(8)
                .style(theme::preview_thumb_button(palette, idx == active_idx))
                .on_press(Message::SelectScreenshot(idx)),
            );
        }

        let main_preview: Element<'_, Message> = if let Some(handle) =
            self.image_handles.get(&active_sc.url).or_else(|| {
                active_sc
                    .thumbnail_url
                    .as_deref()
                    .and_then(|u| self.image_handles.get(u))
            }) {
            image(handle.clone())
                .width(Length::Fill)
                .height(Length::Fill)
                .content_fit(ContentFit::Contain)
                .into()
        } else {
            container(
                text("Loading full-size screenshot...")
                    .size(14)
                    .color(palette.text_muted),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into()
        };

        let caption = if !active_sc.description.trim().is_empty() {
            format!("{} — {}", active_sc.title, active_sc.description)
        } else if !active_sc.title.trim().is_empty() {
            active_sc.title.clone()
        } else {
            format!("Screenshot {} of {count}", active_idx + 1)
        };

        let controls = row![
            button(text("< Prev").size(12))
                .padding([5, 10])
                .style(theme::secondary_button(palette))
                .on_press_maybe(
                    (active_idx > 0).then(|| Message::SelectScreenshot(active_idx - 1))
                ),
            button(text("Next >").size(12))
                .padding([5, 10])
                .style(theme::secondary_button(palette))
                .on_press_maybe(
                    (active_idx + 1 < count).then(|| Message::SelectScreenshot(active_idx + 1))
                ),
            text(caption)
                .size(12)
                .color(palette.text_muted)
                .width(Length::Fill),
            button(text("Open Full Image").size(12))
                .padding([5, 12])
                .style(theme::secondary_button(palette))
                .on_press(Message::OpenExternalUrl(active_sc.url.clone())),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        column![
            container(
                scrollable(thumb_strip)
                    .width(Length::Fill)
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new()
                            .width(10)
                            .scroller_width(8)
                            .spacing(6),
                    ))
                    .style(theme::dark_scrollable(palette)),
            )
            .width(Length::Fill)
            .padding(6)
            .style(theme::elevated_box(palette)),
            controls,
            container(main_preview)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(10)
                .style(theme::elevated_box(palette)),
        ]
        .spacing(10)
        .height(Length::Fill)
        .into()
    }

    fn view_browse(&self, palette: ThemePalette) -> Element<'_, Message> {
        let is_busy = self.busy_text.is_some();
        let active = self.active_installation();
        let installed_keys: HashSet<String> = self
            .addons
            .iter()
            .filter_map(|a| {
                a.external_id
                    .as_deref()
                    .map(|id| transfer_key(&a.provider, id))
            })
            .collect();

        let mut header_row = row![text("Explore Addons").size(24).color(palette.text_primary)]
            .spacing(10)
            .align_y(Vertical::Center);
        if let Some(inst) = active {
            header_row = header_row.push(
                container(text(format_client_label(inst)).size(11))
                    .padding([4, 10])
                    .style(theme::badge_style(palette.trim)),
            );
        }

        let gh_transfer_stage = GitHubClient::parse_repo_slug(&self.github_url_input)
            .and_then(|slug| self.addon_transfers.get(&transfer_key("github", &slug)));

        let gh_action: Element<'_, Message> = if let Some(stage) = gh_transfer_stage {
            render_transfer_progress(stage, 165.0, palette)
        } else {
            button(text("Install GitHub").size(12))
                .padding([8, 14])
                .style(theme::secondary_button(palette))
                .on_press_maybe(
                    (!is_busy && active.is_some() && !self.github_url_input.trim().is_empty())
                        .then_some(Message::InstallGithubUrlClicked),
                )
                .into()
        };

        let search_bar = container(
            column![
                header_row,
                row![
                    text_input(
                        "Search CurseForge, Wago, or WoWInterface addons (e.g. HandyNotes, Details, Plumber)...",
                        &self.browse_query
                    )
                    .on_input(Message::BrowseQueryChanged)
                    .on_submit(Message::SubmitBrowseSearch)
                    .padding(9)
                    .width(Length::Fill)
                    .style(theme::dark_input(palette)),
                    pick_list(
                        BrowseProvider::ALL.as_slice(),
                        Some(self.browse_provider),
                        Message::BrowseProviderChanged,
                    )
                    .padding([8, 10])
                    .style(theme::dark_pick_list(palette)),
                    pick_list(
                        BrowseSort::ALL.as_slice(),
                        Some(self.browse_sort),
                        Message::BrowseSortChanged,
                    )
                    .padding([8, 10])
                    .style(theme::dark_pick_list(palette)),
                    button(text("Search").size(13))
                        .padding([9, 16])
                        .style(theme::primary_glow_button(palette))
                        .on_press_maybe((!is_busy).then_some(Message::SubmitBrowseSearch)),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                row![
                    text_input(
                        "Or paste a GitHub repo URL (e.g. https://github.com/owner/repo)...",
                        &self.github_url_input
                    )
                    .on_input(Message::GithubUrlChanged)
                    .on_submit(Message::InstallGithubUrlClicked)
                    .padding(7)
                    .width(Length::Fill)
                    .style(theme::dark_input(palette)),
                    gh_action,
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(14)
        .style(theme::card_box(palette));

        let results_elem: Element<'_, Message> = if self.browse_results.is_empty() {
            container(
                text(if self.browse_searched {
                    "No addons found. Try a different search term, switch provider, or check Settings."
                } else {
                    "Search CurseForge, Wago, or WoWInterface — or paste a GitHub repo URL to install addons."
                })
                .size(14)
                .color(palette.text_muted),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(theme::card_box(palette))
            .into()
        } else {
            let table_header = container(
                row![
                    text("Addon")
                        .size(12)
                        .color(palette.text_muted)
                        .width(Length::FillPortion(5)),
                    text("Downloads")
                        .size(12)
                        .color(palette.text_muted)
                        .width(Length::FillPortion(2)),
                    text("Action")
                        .size(12)
                        .color(palette.text_muted)
                        .width(Length::FillPortion(3)),
                ]
                .spacing(12)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([6, 12]);

            let mut list_col = column![].spacing(6).width(Length::Fill);
            for remote in &self.browse_results {
                let row_key = transfer_key(&remote.provider, &remote.external_id);
                let is_installed = installed_keys.contains(&row_key);
                let dl_text = remote
                    .download_count
                    .map(format_downloads_words)
                    .unwrap_or_else(|| "-".to_string());
                let latest = remote
                    .latest_files
                    .first()
                    .map(|f| f.display_name.as_str())
                    .unwrap_or("-");
                let icon = self.render_addon_icon(
                    remote.thumbnail_url.as_deref(),
                    &remote.name,
                    38.0,
                    palette,
                );

                let install_btn: Element<'_, Message> = if let Some(stage) =
                    self.addon_transfers.get(&row_key)
                {
                    render_transfer_progress_with_cancel(stage, Some(&row_key), 165.0, palette)
                } else if is_installed {
                    container(text("Installed").size(12))
                        .padding([6, 12])
                        .style(theme::badge_style(theme::ACCENT_EMERALD))
                        .into()
                } else if !remote.allow_distribution {
                    button(
                        row![
                            icons::icon(Icon::Download, 12.0, palette.text_primary),
                            text("Download").size(12),
                        ]
                        .spacing(5)
                        .align_y(Vertical::Center),
                    )
                    .padding([6, 12])
                    .style(theme::secondary_button(palette))
                    .on_press_maybe(
                        (!is_busy && active.is_some()).then(|| {
                            Message::StartManualRemoteInstall(
                                remote.provider.clone(),
                                remote.external_id.clone(),
                            )
                        }),
                    )
                    .into()
                } else {
                    button(text("Install").size(12))
                        .padding([6, 14])
                        .style(theme::primary_glow_button(palette))
                        .on_press_maybe(
                            (!is_busy && active.is_some())
                                .then(|| Message::InstallRemoteAddon(remote.clone())),
                        )
                        .into()
                };

                let action_col = row![
                    button(text("Preview").size(12))
                        .padding([6, 10])
                        .style(theme::secondary_button(palette))
                        .on_press(Message::OpenRemoteDetail(remote.clone())),
                    install_btn,
                ]
                .spacing(6)
                .align_y(Vertical::Center)
                .width(Length::FillPortion(3));

                let subline = format!(
                    "{latest}  •  by {}",
                    remote.author.as_deref().unwrap_or("Unknown")
                );

                let browse_row = container(
                    row![
                        button(
                            row![
                                icon,
                                column![
                                    text(&remote.name).size(15).color(palette.text_primary),
                                    text(subline).size(11).color(palette.text_muted),
                                    text(remote.summary.as_deref().unwrap_or(""))
                                        .size(11)
                                        .color(palette.text_muted),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                            ]
                            .spacing(10)
                            .align_y(Vertical::Center),
                        )
                        .padding([2, 4])
                        .width(Length::FillPortion(5))
                        .style(theme::flat_transparent_button(palette))
                        .on_press(Message::OpenRemoteDetail(remote.clone())),
                        text(dl_text)
                            .size(13)
                            .color(palette.text_primary)
                            .width(Length::FillPortion(2)),
                        action_col,
                    ]
                    .spacing(12)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([10, 12]);
                list_col = list_col.push(ornate::wrap_ornate(
                    browse_row,
                    OrnateKind::LiquidGlassCard,
                    palette,
                    Length::Fill,
                ));
            }

            container(
                column![table_header, vertical_scrollable(list_col, palette)]
                    .spacing(6)
                    .height(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(10)
            .style(theme::card_box(palette))
            .into()
        };

        column![search_bar, results_elem]
            .spacing(12)
            .height(Length::Fill)
            .into()
    }

    fn view_activity(&self, palette: ThemePalette) -> Element<'_, Message> {
        let filters = ["all", "scan", "install", "update", "uninstall", "error"];
        let mut filter_row = row![].spacing(6);
        for f in filters {
            let active = self.activity_filter == f;
            filter_row = filter_row.push(
                button(text(f.to_ascii_uppercase()).size(11))
                    .padding([5, 11])
                    .style(theme::filter_pill_button(palette, active, false))
                    .on_press(Message::ActivityFilterChanged(f.to_string())),
            );
        }

        let header = container(
            row![
                text("Activity Log").size(22).color(palette.text_primary),
                space().width(Length::Fill),
                filter_row,
            ]
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding(14)
        .style(theme::card_box(palette));

        let filtered: Vec<&AddonActivity> = self
            .activities
            .iter()
            .filter(|a| self.activity_filter == "all" || a.action == self.activity_filter)
            .collect();

        let body: Element<'_, Message> = if filtered.is_empty() {
            container(
                text("No activity recorded yet.")
                    .size(14)
                    .color(palette.text_muted),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(theme::card_box(palette))
            .into()
        } else {
            let mut col = column![].spacing(6).width(Length::Fill);
            for act in filtered {
                let badge_color = match act.action.as_str() {
                    "install" | "update" => theme::ACCENT_EMERALD,
                    "error" | "uninstall" => theme::ACCENT_CRIMSON,
                    _ => palette.accent,
                };
                let r = row![
                    container(text(act.action.to_ascii_uppercase()).size(10))
                        .padding([3, 7])
                        .style(theme::badge_style(badge_color)),
                    column![
                        text(format!(
                            "{} — {}",
                            act.installation_name.as_deref().unwrap_or("Client"),
                            act.addon_name.as_deref().unwrap_or("Installation")
                        ))
                        .size(13)
                        .color(palette.text_primary),
                        text(act.message.as_deref().unwrap_or(""))
                            .size(12)
                            .color(palette.text_muted),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    text(&act.created_at).size(11).color(palette.text_muted),
                ]
                .spacing(10)
                .align_y(Vertical::Center);

                col = col.push(
                    container(r)
                        .width(Length::Fill)
                        .padding(10)
                        .style(theme::elevated_box(palette)),
                );
            }
            container(vertical_scrollable(col, palette))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(10)
                .style(theme::card_box(palette))
                .into()
        };

        column![header, body]
            .spacing(12)
            .height(Length::Fill)
            .into()
    }

    fn view_settings(&self, palette: ThemePalette) -> Element<'_, Message> {
        let is_busy = self.busy_text.is_some();
        let api_placeholder = if self.settings.curseforge_api_key.trim().is_empty() {
            "Enter CurseForge API Key ($2a$10$...)"
        } else {
            "CurseForge API Key configured (leave blank to keep current)"
        };
        let wago_placeholder = if self.settings.wago_api_key.trim().is_empty() {
            "Enter Wago Access Key (from addons.wago.io / Patreon account)"
        } else {
            "Wago Access Key configured (leave blank to keep current)"
        };
        let gh_placeholder = if self.settings.github_token.trim().is_empty() {
            "Optional GitHub Token (raises API limit; WoWI & GitHub work without keys)"
        } else {
            "GitHub Token configured (leave blank to keep current)"
        };

        let api_card = container(
            column![
                text("Provider & App Configuration")
                    .size(16)
                    .color(palette.text_primary),
                text("CurseForge, Wago Access Key (addons.wago.io / Patreon), and optional GitHub tokens are stored locally in %LOCALAPPDATA%\\WowRust\\wowrust.db. WoWInterface & GitHub Releases work without API keys.")
                    .size(12)
                    .color(palette.text_muted),
                row![
                    text_input(api_placeholder, &self.settings_api_key_input)
                        .secure(true)
                        .on_input(Message::SettingsApiKeyChanged)
                        .padding(9)
                        .width(Length::Fill)
                        .style(theme::dark_input(palette)),
                    button(text("Test CurseForge").size(13))
                        .padding([9, 14])
                        .style(theme::secondary_button(palette))
                        .on_press_maybe((!is_busy).then_some(Message::TestCurseForge)),
                ]
                .spacing(8),
                row![
                    text_input(wago_placeholder, &self.settings_wago_key_input)
                        .secure(true)
                        .on_input(Message::SettingsWagoKeyChanged)
                        .padding(9)
                        .width(Length::Fill)
                        .style(theme::dark_input(palette)),
                    button(text("Test Wago").size(13))
                        .padding([9, 14])
                        .style(theme::secondary_button(palette))
                        .on_press_maybe((!is_busy).then_some(Message::TestWago)),
                ]
                .spacing(8),
                text_input(gh_placeholder, &self.settings_github_token_input)
                    .secure(true)
                    .on_input(Message::SettingsGithubTokenChanged)
                    .padding(9)
                    .width(Length::Fill)
                    .style(theme::dark_input(palette)),
                row![
                    column![
                        text("World of Warcraft Base Folder").size(12).color(palette.text_muted),
                        text_input(r"C:\Program Files (x86)\World of Warcraft", &self.settings_wow_path_input)
                            .on_input(Message::SettingsWowPathChanged)
                            .padding(8)
                            .style(theme::dark_input(palette)),
                    ]
                    .spacing(4)
                    .width(Length::FillPortion(3)),
                    column![
                        text("Default Channel").size(12).color(palette.text_muted),
                        pick_list(
                            ReleaseChannel::ALL.as_slice(),
                            Some(self.settings_channel_input),
                            Message::SettingsDefaultChannelChanged,
                        )
                        .padding([8, 10])
                        .style(theme::dark_pick_list(palette)),
                    ]
                    .spacing(4)
                    .width(Length::FillPortion(1)),
                ]
                .spacing(10),
                row![
                    checkbox(self.settings.close_to_tray)
                        .label("Minimize to system tray instead of closing when clicking X")
                        .on_toggle(Message::SettingsCloseToTrayToggled)
                        .size(16),
                    space().width(18),
                    checkbox(self.settings.show_background_art)
                        .label("Show atmospheric expansion background art")
                        .on_toggle(Message::SettingsShowBgArtToggled)
                        .size(16),
                ]
                .align_y(Vertical::Center),
                row![
                    button(text("Save Settings").size(13))
                        .padding([9, 16])
                        .style(theme::primary_glow_button(palette))
                        .on_press(Message::SaveSettings),
                ],
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(16)
        .style(theme::card_box(palette));

        let mut installs_col = column![].spacing(6);
        for inst in &self.installations {
            installs_col = installs_col.push(
                container(
                    row![
                        image(self.client_icon_handle(inst)).width(26).height(26),
                        column![
                            row![
                                text(format_client_label(inst))
                                    .size(14)
                                    .color(palette.text_primary),
                                container(text(&inst.flavor).size(10))
                                    .padding([2, 6])
                                    .style(theme::badge_style(if inst.is_sandbox {
                                        theme::ACCENT_GOLD
                                    } else {
                                        palette.accent
                                    })),
                            ]
                            .spacing(8),
                            text(&inst.addons_path).size(11).color(palette.text_muted),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                        text(inst.game_version.as_deref().unwrap_or("-"))
                            .size(12)
                            .color(palette.text_muted),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding(10)
                .style(theme::elevated_box(palette)),
            );
        }

        let update_checking = matches!(
            self.app_update_state,
            AppUpdateState::Checking | AppUpdateState::Downloading { .. }
        );

        let update_status_line: Element<'_, Message> = match &self.app_update_state {
            AppUpdateState::Ready(pending) => row![
                icons::icon(Icon::CircleArrowDown, 14.0, palette.trim),
                text(format!(
                    "WowRust v{} is downloaded and ready to install (restarting now applies it, or it will install automatically on next launch).",
                    pending.version
                ))
                .size(12)
                .color(palette.trim)
                .width(Length::Fill),
            ]
            .spacing(7)
            .align_y(Vertical::Center)
            .into(),
            AppUpdateState::Downloading {
                version,
                downloaded,
                total,
            } => {
                let (pct_text, frac) = match total {
                    Some(t) if *t > 0 => {
                        let f = (*downloaded as f32 / *t as f32).clamp(0.0, 1.0);
                        (format!("Downloading WowRust v{version}... {}%", (f * 100.0).round() as u32), f)
                    }
                    _ => (
                        format!(
                            "Downloading WowRust v{version}... {:.1} MB",
                            *downloaded as f64 / (1024.0 * 1024.0)
                        ),
                        0.2,
                    ),
                };
                column![
                    text(pct_text).size(12).color(palette.trim),
                    progress_bar(0.0..=1.0, frac)
                        .length(Length::Fill)
                        .girth(8)
                        .style(theme::download_progress_bar(palette)),
                ]
                .spacing(5)
                .into()
            }
            AppUpdateState::Checking => text("Checking GitHub Releases for a newer WowRust version...")
                .size(12)
                .color(palette.text_muted)
                .into(),
            AppUpdateState::UpToDate => row![
                icons::icon(Icon::CheckCircle, 14.0, theme::ACCENT_EMERALD),
                text(format!(
                    "You are running the latest version (v{}).",
                    updater::CURRENT_VERSION
                ))
                .size(12)
                .color(theme::ACCENT_EMERALD),
            ]
            .spacing(7)
            .align_y(Vertical::Center)
            .into(),
            AppUpdateState::Error(err) => row![
                icons::icon(Icon::AlertTriangle, 14.0, theme::ACCENT_CRIMSON),
                text(err).size(12).color(palette.text_muted).width(Length::Fill),
            ]
            .spacing(7)
            .align_y(Vertical::Center)
            .into(),
            AppUpdateState::Idle => text(
                "Checks GitHub Releases automatically on launch, downloads updates in the background, and cleans up old temporary update files while keeping your settings and addons.",
            )
            .size(12)
            .color(palette.text_muted)
            .into(),
        };

        let mut app_update_actions = row![
            button(
                row![
                    icons::icon(Icon::Refresh, 14.0, palette.text_primary),
                    text(if update_checking {
                        "Checking..."
                    } else {
                        "Check for Updates"
                    })
                    .size(13),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .padding([8, 14])
            .style(theme::secondary_button(palette))
            .on_press_maybe((!update_checking).then_some(Message::CheckAppUpdateClicked)),
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        if let AppUpdateState::Ready(ref pending) = self.app_update_state {
            app_update_actions = app_update_actions.push(ornate_action_button(
                format!("Restart & Install v{}", pending.version),
                Icon::Download,
                false,
                Some(Message::RestartToApplyAppUpdate),
                [8, 14],
                13,
                palette,
            ));
        }

        app_update_actions = app_update_actions.push(
            button(text("View Releases").size(12))
                .padding([8, 12])
                .style(theme::secondary_button(palette))
                .on_press(Message::OpenExternalUrl(
                    updater::RELEASES_PAGE_URL.to_string(),
                )),
        );

        let app_update_card = container(
            column![
                row![
                    text("Application Updates")
                        .size(16)
                        .color(palette.text_primary),
                    container(text(format!("v{}", updater::CURRENT_VERSION)).size(11))
                        .padding([2, 8])
                        .style(theme::badge_style(palette.trim)),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
                update_status_line,
                app_update_actions,
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(16)
        .style(theme::card_box(palette));

        let clients_card = container(
            column![
                row![
                    text("Detected WoW Installations")
                        .size(16)
                        .color(palette.text_primary),
                    space().width(Length::Fill),
                    button(text("Re-Detect Clients").size(12))
                        .padding([7, 12])
                        .style(theme::secondary_button(palette))
                        .on_press_maybe((!is_busy).then_some(Message::DetectClientsClicked)),
                    button(text("Create Safe Test Sandbox").size(12))
                        .padding([7, 12])
                        .style(theme::primary_glow_button(palette))
                        .on_press_maybe((!is_busy).then_some(Message::CreateSandboxClicked)),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                text(format!(
                    "App Data Folder: {}",
                    self.paths.data_dir.display()
                ))
                .size(11)
                .color(palette.text_muted),
                installs_col,
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(16)
        .style(theme::card_box(palette));

        column![
            text("Settings").size(24).color(palette.text_primary),
            vertical_scrollable(
                column![app_update_card, api_card, clients_card]
                    .spacing(12)
                    .width(Length::Fill),
                palette,
            ),
        ]
        .spacing(12)
        .height(Length::Fill)
        .into()
    }
}

fn ornate_action_button<'a>(
    label: impl Into<String>,
    icon_kind: Icon,
    disabled: bool,
    on_press: Option<Message>,
    padding: [u16; 2],
    text_size: u32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let icon_color = if disabled {
        iced::Color {
            a: 0.55,
            ..palette.text_primary
        }
    } else {
        palette.text_primary
    };
    let btn = button(
        row![
            icons::icon(icon_kind, (text_size + 1) as f32, icon_color),
            text(label.into()).size(text_size),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .padding(padding)
    .style(theme::transparent_hover_button(palette))
    .on_press_maybe(on_press);

    ornate::wrap_ornate(
        btn,
        OrnateKind::OrnateButton { disabled },
        palette,
        Length::Shrink,
    )
}

fn resource_row<'a>(
    name: &'a str,
    icon_kind: Icon,
    icon_color: iced::Color,
    connected: bool,
    requires_key: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let (status_str, status_col) = if connected {
        ("Connected", theme::ACCENT_EMERALD)
    } else if requires_key {
        ("No Key", palette.text_muted)
    } else {
        ("Ready", theme::ACCENT_EMERALD)
    };

    row![
        icons::icon(icon_kind, 15.0, icon_color),
        text(name).size(12).color(palette.text_primary).width(Length::Fill),
        container(text(status_str).size(10))
            .padding([2, 7])
            .style(theme::badge_style(status_col)),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .into()
}

fn provider_badge_color(pkind: ProviderKind, palette: ThemePalette) -> iced::Color {
    match pkind {
        ProviderKind::CurseForge => theme::ACCENT_CRIMSON,
        ProviderKind::Wago => theme::ACCENT_GOLD,
        ProviderKind::WoWInterface => palette.accent,
        ProviderKind::GitHub => theme::ACCENT_EMERALD,
    }
}

fn ignore_action_button<'a>(
    addon: &InstalledAddon,
    padding: [u16; 2],
    text_size: u32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let (icon_kind, label) = if addon.is_ignored {
        (Icon::Eye, "Unignore")
    } else {
        (Icon::EyeOff, "Ignore")
    };
    button(
        row![
            icons::icon(icon_kind, (text_size + 1) as f32, palette.text_primary),
            text(label).size(text_size),
        ]
        .spacing(5)
        .align_y(Vertical::Center),
    )
    .padding(padding)
    .style(theme::secondary_button(palette))
    .on_press(Message::ToggleIgnoreAddon(addon.clone()))
    .into()
}

fn remove_action_button<'a>(
    addon_id: i64,
    padding: [u16; 2],
    text_size: u32,
) -> Element<'a, Message> {
    let tint = iced::Color::from_rgb(0.988, 0.647, 0.647);
    button(
        row![
            icons::icon(Icon::Trash, (text_size + 1) as f32, tint),
            text("Remove").size(text_size),
        ]
        .spacing(5)
        .align_y(Vertical::Center),
    )
    .padding(padding)
    .style(theme::danger_button)
    .on_press(Message::RequestUninstall(addon_id))
    .into()
}

fn confirm_remove_button<'a>(
    label: &'a str,
    is_busy: bool,
    addon: &InstalledAddon,
    padding: [u16; 2],
    text_size: u32,
) -> Element<'a, Message> {
    let tint = iced::Color::from_rgb(0.988, 0.647, 0.647);
    button(
        row![
            icons::icon(Icon::Trash, (text_size + 1) as f32, tint),
            text(label).size(text_size),
        ]
        .spacing(5)
        .align_y(Vertical::Center),
    )
    .padding(padding)
    .style(theme::danger_button)
    .on_press_maybe((!is_busy).then(|| Message::ConfirmUninstall(addon.clone())))
    .into()
}

fn render_status_badge<'a>(
    addon: &'a InstalledAddon,
    transfer_stage: Option<&AddonTransferStage>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let (status_label, status_color, badge_icon, warm_glow) =
        addon_status_appearance(addon, transfer_stage, palette);
    let inner = row![
        icons::icon(badge_icon, 12.0, status_color),
        text(status_label)
            .size(11)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(5)
    .align_y(Vertical::Center);

    if !addon.allow_distribution
        && addon.status == "update_available"
        && transfer_stage.is_none()
        && addon.external_id.is_some()
    {
        button(inner)
            .padding([3, 9])
            .style(theme::secondary_button(palette))
            .on_press(Message::StartManualUpdate(addon.clone()))
            .into()
    } else {
        container(inner)
            .padding([3, 9])
            .style(theme::status_badge_style(status_color, warm_glow))
            .into()
    }
}

fn addon_status_appearance(
    addon: &InstalledAddon,
    transfer_stage: Option<&AddonTransferStage>,
    palette: ThemePalette,
) -> (&'static str, iced::Color, Icon, bool) {
    if let Some(stage) = transfer_stage {
        match stage {
            AddonTransferStage::Queued => ("Queued", palette.trim, Icon::Download, true),
            AddonTransferStage::Preparing => ("Preparing", palette.trim, Icon::Download, true),
            AddonTransferStage::WaitingForDownload { .. } => {
                ("Waiting File", palette.trim, Icon::Download, true)
            }
            AddonTransferStage::Downloading { .. } => {
                ("Downloading", palette.trim, Icon::Download, true)
            }
            AddonTransferStage::Extracting => {
                ("Installing", theme::ACCENT_EMERALD, Icon::Download, false)
            }
        }
    } else if addon.is_ignored {
        ("Ignored", palette.text_muted, Icon::EyeOff, false)
    } else if !addon.allow_distribution && addon.status == "update_available" {
        (
            "Manual Update",
            theme::ACCENT_GOLD,
            Icon::CircleArrowDown,
            true,
        )
    } else if addon.status == "up_to_date" {
        (
            "Up to Date",
            theme::ACCENT_EMERALD,
            Icon::CheckCircle,
            false,
        )
    } else if !addon.allow_distribution {
        (
            "Manual Download",
            theme::ACCENT_GOLD,
            Icon::AlertTriangle,
            false,
        )
    } else {
        match addon.status.as_str() {
            "update_available" => (
                "Update Available",
                palette.trim,
                Icon::CircleArrowDown,
                true,
            ),
            "unmatched" => (
                "Unmatched",
                theme::ACCENT_CRIMSON,
                Icon::AlertTriangle,
                false,
            ),
            _ => ("Error", theme::ACCENT_CRIMSON, Icon::AlertTriangle, false),
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let trimmed: String = collected
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        format!("{}…", trimmed.trim_end())
    } else {
        collected
    }
}

fn format_client_label(inst: &WowInstallation) -> String {
    let base = match inst.flavor.as_str() {
        "retail" => "Retail (Midnight)",
        "forever" => "WoW: Forever",
        "classic_era" => "Classic Era",
        "classic" => "Classic",
        "xptr" => "PTR",
        "beta" => "Beta",
        _ => inst.name.as_str(),
    };
    let with_ver = match inst.game_version.as_deref() {
        Some(ver) if !ver.trim().is_empty() => format!("{base} • {ver}"),
        _ => base.to_string(),
    };
    if inst.is_sandbox {
        format!("{with_ver} [Sandbox]")
    } else {
        with_ver
    }
}

fn shorten_path(path: &str, max_chars: usize) -> String {
    let total = path.chars().count();
    if total <= max_chars {
        return path.to_string();
    }
    let tail: String = path.chars().skip(total - (max_chars - 3)).collect();
    format!("...{tail}")
}

fn transfer_key(provider: &str, external_id: &str) -> String {
    format!(
        "{}:{}",
        ProviderKind::from_str_lossy(provider).as_str(),
        external_id
    )
}

fn vertical_scrollable<'a>(
    content: impl Into<Element<'a, Message>>,
    palette: ThemePalette,
) -> scrollable::Scrollable<'a, Message> {
    scrollable(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .direction(scrollable::Direction::Vertical(
            scrollable::Scrollbar::new()
                .width(12)
                .margin(2)
                .scroller_width(10)
                .spacing(8),
        ))
        .style(theme::dark_scrollable(palette))
}

fn render_transfer_progress<'a>(
    stage: &AddonTransferStage,
    width: f32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    container(
        column![
            text(stage.label())
                .size(11)
                .color(palette.trim)
                .wrapping(text::Wrapping::None),
            progress_bar(0.0..=1.0, stage.fraction())
                .length(Length::Fill)
                .girth(8)
                .style(theme::download_progress_bar(palette)),
        ]
        .spacing(4)
        .width(Length::Fill),
    )
    .width(width)
    .padding([2, 4])
    .into()
}

fn render_transfer_progress_with_cancel<'a>(
    stage: &AddonTransferStage,
    key: Option<&str>,
    width: f32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    if matches!(stage, AddonTransferStage::WaitingForDownload { .. })
        && let Some(k) = key
    {
        let cancel_key = k.to_string();
        return row![
            render_transfer_progress(stage, (width - 54.0).max(95.0), palette),
            button(text("Cancel").size(10))
                .padding([4, 7])
                .style(theme::secondary_button(palette))
                .on_press(Message::CancelManualTransfer(cancel_key)),
        ]
        .spacing(4)
        .align_y(Vertical::Center)
        .into();
    }
    render_transfer_progress(stage, width, palette)
}

fn restore_window_task() -> Task<Message> {
    iced::window::oldest().then(|maybe_id| match maybe_id {
        Some(id) => Task::batch([
            iced::window::set_mode(id, iced::window::Mode::Windowed),
            iced::window::minimize(id, false),
            iced::window::gain_focus(id),
        ]),
        None => Task::none(),
    })
}

fn collect_detail_media_urls(
    thumbnail_url: Option<&String>,
    screenshots: &[crate::providers::AddonScreenshot],
) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(u) = thumbnail_url {
        urls.push(u.clone());
    }
    for sc in screenshots {
        if let Some(ref thumb) = sc.thumbnail_url {
            urls.push(thumb.clone());
        }
        urls.push(sc.url.clone());
    }
    urls
}

fn matches_filter(addon: &InstalledAddon, filter: AddonFilter) -> bool {
    match filter {
        AddonFilter::All => true,
        AddonFilter::Updates => !addon.is_ignored && addon.status == "update_available",
        AddonFilter::UpToDate => !addon.is_ignored && addon.status == "up_to_date",
        AddonFilter::Unmatched => !addon.is_ignored && addon.status == "unmatched",
        AddonFilter::Ignored => addon.is_ignored,
    }
}

pub fn format_downloads_words(count: u64) -> String {
    if count >= 1_000_000 {
        let millions = count as f64 / 1_000_000.0;
        if (millions - millions.round()).abs() < 0.05 {
            format!("{} million", millions.round() as u64)
        } else {
            format!("{millions:.1} million")
        }
    } else if count >= 1_000 {
        let thousands = (count as f64 / 1_000.0).round() as u64;
        format!("{thousands} thousand")
    } else {
        count.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{format_downloads_words, truncate_chars};

    #[test]
    fn formats_download_counts_like_wowup() {
        assert_eq!(format_downloads_words(10_012_000), "10 million");
        assert_eq!(format_downloads_words(10_400_000), "10.4 million");
        assert_eq!(format_downloads_words(790_123), "790 thousand");
        assert_eq!(format_downloads_words(842), "842");
    }

    #[test]
    fn truncates_long_addon_names_cleanly() {
        assert_eq!(truncate_chars("Details! Damage Meter", 30), "Details! Damage Meter");
        assert_eq!(
            truncate_chars("MapWise – Quest Routing, World Maps, Terrain Maps", 20),
            "MapWise – Quest Rou…"
        );
    }
}
