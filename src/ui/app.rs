//! Native Iced 0.14 desktop UI state, messages, async task wiring, and shell layout for WowRust.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::alignment::Vertical;
use iced::futures::SinkExt;
use iced::stream;
use iced::widget::{column, container, image, row, stack, text};
use iced::{Element, Length, Padding, Task, Theme};

use crate::autostart;
use crate::db::{
    AddonActivity, AppSettingsSnapshot, BackgroundCheckInterval, CustomWowPath, Database,
    InstalledAddon, SETTING_BACKGROUND_CHECK_INTERVAL, SETTING_CLOSE_TO_TRAY,
    SETTING_CURSEFORGE_API_KEY, SETTING_DEFAULT_CHANNEL, SETTING_GITHUB_TOKEN, SETTING_SHOW_BG_ART,
    SETTING_START_WITH_WINDOWS, SETTING_TOAST_NOTIFICATIONS, SETTING_VIEW_MODE,
    SETTING_WAGO_API_KEY, SETTING_WOW_BASE_PATH, WowInstallation,
};
use crate::images::{self, DecodedImage};
use crate::logging;
use crate::offline::OfflineState;
use crate::ops::{self, AddonDetailData, AddonTransferStage, AppSnapshot, ManualDownloadRequest};
use crate::paths::AppPaths;
use crate::providers::github::GitHubClient;
use crate::providers::{ReleaseChannel, RemoteAddon};
use crate::tray::{self, TrayAction};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ExpansionTheme, ThemePalette};
use crate::ui::views;
use crate::ui::views::helpers::{format_client_label, transfer_key, wc_text_button};
use crate::ui::views::modals::{InstallUrlModalState, LinkModalState, LinkProviderFilter};
use crate::ui::views::onboarding::{OnboardingState, OnboardingStep};
use crate::ui::warcraft_assets::WcButtonTone;
use crate::updater::{self, AppUpdateEvent, PendingUpdate};
use crate::wow::client_icon;

const LOGO_PNG: &[u8] = include_bytes!("../../assets/wowrust.png");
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
    pub(crate) const ALL: [AddonFilter; 5] = [
        AddonFilter::All,
        AddonFilter::Updates,
        AddonFilter::UpToDate,
        AddonFilter::Unmatched,
        AddonFilter::Ignored,
    ];

    pub(crate) fn label(self) -> &'static str {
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
    pub(crate) const ALL: [BrowseSort; 4] = [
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
    TukUi,
}

impl BrowseProvider {
    pub(crate) const ALL: [BrowseProvider; 4] = [
        BrowseProvider::CurseForge,
        BrowseProvider::Wago,
        BrowseProvider::WoWInterface,
        BrowseProvider::TukUi,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::CurseForge => "curseforge",
            Self::Wago => "wago",
            Self::WoWInterface => "wowinterface",
            Self::TukUi => "tukui",
        }
    }
}

impl std::fmt::Display for BrowseProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CurseForge => f.write_str("CurseForge"),
            Self::Wago => f.write_str("Wago"),
            Self::WoWInterface => f.write_str("WoWInterface"),
            Self::TukUi => f.write_str("TukUI"),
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
        result: Box<Result<AppSnapshot, String>>,
    },
}

#[derive(Debug, Clone)]
pub enum Message {
    SnapshotLoaded(Box<Result<AppSnapshot, String>>),
    ImagesLoaded(Vec<DecodedImage>),
    AddonTransferEvent(AddonTransferEvent),
    Navigate(Page),
    SelectInstallation(Box<WowInstallation>),
    SetAddonFilter(AddonFilter),
    SetAddonViewMode(AddonViewMode),
    AddonSearchChanged(String),
    ScanClicked,
    CheckUpdatesClicked,
    UpdateAllClicked,
    UpdateAddon(Box<InstalledAddon>),
    StartManualUpdate(Box<InstalledAddon>),
    StartManualRemoteInstall(String, String),
    CancelManualTransfer(String),
    ToggleIgnoreAddon(Box<InstalledAddon>),
    ChangeAddonChannel(i64, ReleaseChannel),
    ToggleAutoUpdate(i64, bool),
    RequestUninstall(i64),
    ConfirmUninstall(Box<InstalledAddon>),
    CancelUninstall,
    OpenActiveAddonsFolder,

    OpenInstalledDetail(i64),
    OpenRemoteDetail(Box<RemoteAddon>),
    SelectDetailTab(DetailTab),
    SelectScreenshot(usize),
    CloseAddonDetail,
    AddonDetailLoaded(Box<Result<AddonDetailData, String>>),
    InstallFromDetail(String, String),
    OpenExternalUrl(String),

    BrowseProviderChanged(BrowseProvider),
    BrowseQueryChanged(String),
    BrowseSortChanged(BrowseSort),
    SubmitBrowseSearch,
    BrowseResultsLoaded(Result<Vec<RemoteAddon>, String>),
    InstallRemoteAddon(Box<RemoteAddon>),
    GithubUrlChanged(String),
    InstallGithubUrlClicked,

    ActivityFilterChanged(String),

    SettingsApiKeyChanged(String),
    SettingsWagoKeyChanged(String),
    SettingsGithubTokenChanged(String),
    SettingsWowPathChanged(String),
    SettingsDefaultChannelChanged(ReleaseChannel),
    SettingsCloseToTrayToggled(bool),
    SettingsBackgroundIntervalChanged(BackgroundCheckInterval),
    SettingsToastNotificationsToggled(bool),
    SettingsStartWithWindowsToggled(bool),
    ExportProfileClicked,
    ImportProfileClicked,
    ProfileExportFinished(Result<Option<std::path::PathBuf>, String>),
    ProfileImportFinished(Box<Result<Option<AppSnapshot>, String>>),
    BackgroundCheckTick,
    RetryOfflineConnection,
    WindowEvent(iced::window::Id, iced::window::Event),
    SaveSettings,
    TestCurseForge,
    CurseForgeTested(Result<String, String>),
    TestWago,
    WagoTested(Result<String, String>),
    DetectClientsClicked,
    OpenLogsFolder,
    CustomWowPathInputChanged(String),
    BrowseCustomWowFolderClicked,
    CustomWowFolderPicked(Result<Option<String>, String>),
    AddCustomWowFolderClicked,
    RemoveCustomWowFolderClicked(String),
    DismissBanner,
    WindowCloseRequested(iced::window::Id),
    TrayAction(TrayAction),
    TaskbarBadgeSynced(Option<usize>),

    CheckAppUpdateClicked,
    AppUpdateEvent(Box<AppUpdateEvent>),
    RestartToApplyAppUpdate,

    OpenLinkModal(Box<InstalledAddon>),
    OpenSwitchProviderModal(Box<InstalledAddon>),
    CloseLinkModal,
    LinkModalQueryChanged(String),
    LinkModalFilterChanged(LinkProviderFilter),
    LinkModalUrlChanged(String),
    SearchLinkCandidates,
    LinkCandidatesLoaded(Result<Vec<RemoteAddon>, String>),
    SelectLinkCandidate(String, String),
    SubmitLinkModalUrl,
    LinkOperationFinished(Box<Result<AppSnapshot, String>>),

    OpenInstallUrlModal,
    CloseInstallUrlModal,
    InstallUrlModalChanged(String),
    SubmitInstallUrlModal,
    InstallUrlResolved(Box<Result<(crate::providers::ProviderKind, String, RemoteAddon), String>>),

    OpenOnboarding,
    OnboardingStepSelected(OnboardingStep),
    OnboardingCfKeyChanged(String),
    OnboardingWagoKeyChanged(String),
    OnboardingSaveCfKey,
    OnboardingSaveWagoKey,
    OnboardingTestCfKey,
    OnboardingTestWagoKey,
    OnboardingKeyTested(bool, Result<String, String>),
    SkipOnboarding,
    FinishOnboarding,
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
    pub(crate) paths: AppPaths,
    pub(crate) page: Page,
    pub(crate) busy_text: Option<String>,
    pub(crate) last_status_note: String,
    pub(crate) banner: Option<(String, bool)>,

    pub(crate) installations: Vec<WowInstallation>,
    pub(crate) custom_wow_paths: Vec<CustomWowPath>,
    pub(crate) active_installation_id: Option<i64>,
    pub(crate) addons: Vec<InstalledAddon>,
    pub(crate) activities: Vec<AddonActivity>,
    pub(crate) settings: AppSettingsSnapshot,
    pub(crate) wow_running: Vec<String>,

    pub(crate) addon_filter: AddonFilter,
    pub(crate) addon_view_mode: AddonViewMode,
    pub(crate) addon_search: String,
    pub(crate) confirm_uninstall_id: Option<i64>,

    pub(crate) selected_detail: Option<AddonDetailData>,
    pub(crate) detail_tab: DetailTab,
    pub(crate) selected_screenshot_idx: usize,
    pub(crate) detail_loading: bool,

    pub(crate) browse_provider: BrowseProvider,
    pub(crate) browse_query: String,
    pub(crate) browse_sort: BrowseSort,
    pub(crate) browse_results: Vec<RemoteAddon>,
    pub(crate) browse_searched: bool,
    pub(crate) github_url_input: String,

    pub(crate) activity_filter: String,

    pub(crate) settings_api_key_input: String,
    pub(crate) settings_wago_key_input: String,
    pub(crate) settings_github_token_input: String,
    pub(crate) settings_wow_path_input: String,
    pub(crate) settings_channel_input: ReleaseChannel,
    pub(crate) custom_wow_path_input: String,
    pub(crate) browsing_custom_folder: bool,
    pub(crate) logo_handle: image::Handle,

    fallback_client_icons: HashMap<ExpansionTheme, image::Handle>,
    client_icons: HashMap<i64, image::Handle>,

    pub(crate) image_handles: HashMap<String, image::Handle>,
    loading_images: HashSet<String>,
    pub(crate) addon_transfers: HashMap<String, AddonTransferStage>,
    manual_watch_cancels: HashMap<String, Arc<AtomicBool>>,
    startup_check_pending: bool,
    last_badge_count: Option<usize>,
    pub(crate) app_update_state: AppUpdateState,
    pub(crate) offline: OfflineState,
    start_minimized: bool,
    background_check_in_flight: bool,
    notify_on_next_snapshot: bool,
    expect_network_result: bool,
    notified_update_keys: HashSet<String>,
    pub(crate) link_modal: Option<LinkModalState>,
    pub(crate) install_url_modal: Option<InstallUrlModalState>,
    pub(crate) onboarding: Option<OnboardingState>,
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
            format!(
                "WowRust v{} downloaded and ready to install.",
                pending.version
            )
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

        let initial_wow_running = crate::wow::process::running_wow_processes();
        if !initial_wow_running.is_empty() {
            logging::warn(
                "process",
                format!(
                    "World of Warcraft is running on startup: {}",
                    initial_wow_running.join(", ")
                ),
            );
        }

        let mut app = Self {
            paths: paths.clone(),
            page: Page::MyAddons,
            busy_text: Some("Loading local database & WoW clients...".to_string()),
            last_status_note: initial_status,
            banner: None,
            installations: Vec::new(),
            custom_wow_paths: Vec::new(),
            active_installation_id: None,
            addons: Vec::new(),
            activities: Vec::new(),
            settings: AppSettingsSnapshot::default(),
            wow_running: initial_wow_running,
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
            custom_wow_path_input: String::new(),
            browsing_custom_folder: false,
            logo_handle: image::Handle::from_bytes(LOGO_PNG.to_vec()),
            fallback_client_icons,
            client_icons: HashMap::new(),
            image_handles: HashMap::new(),
            loading_images: HashSet::new(),
            addon_transfers: HashMap::new(),
            manual_watch_cancels: HashMap::new(),
            startup_check_pending: true,
            last_badge_count: None,
            app_update_state: initial_update_state,
            offline: OfflineState::online(),
            start_minimized: std::env::args().any(|arg| arg == "--minimized"),
            background_check_in_flight: false,
            notify_on_next_snapshot: false,
            expect_network_result: false,
            notified_update_keys: HashSet::new(),
            link_modal: None,
            install_url_modal: None,
            onboarding: None,
        };

        let snap_task = Task::perform(
            async move { ops::load_snapshot(&paths, None, true).await },
            |res| Message::SnapshotLoaded(Box::new(res)),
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
            |ev| Message::AppUpdateEvent(Box::new(ev)),
        )
    }

    pub(crate) fn active_installation(&self) -> Option<&WowInstallation> {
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
        let mut subs = vec![
            iced::window::close_requests().map(Message::WindowCloseRequested),
            iced::window::events().map(|(id, event)| Message::WindowEvent(id, event)),
            tray::subscription().map(Message::TrayAction),
        ];
        if let Some(interval) =
            BackgroundCheckInterval::from_setting(&self.settings.background_check_interval)
                .duration()
        {
            subs.push(iced::time::every(interval).map(|_| Message::BackgroundCheckTick));
        }
        iced::Subscription::batch(subs)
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

            let handle = if let Some((w, h, rgba)) =
                client_icon::extract_client_icon_rgba(Path::new(search_root), 48)
            {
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

    pub(crate) fn client_icon_handle(&self, inst: &WowInstallation) -> image::Handle {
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
                        .send(AddonTransferEvent::Finished {
                            key,
                            result: Box::new(result),
                        })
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
                        ManualDownloadRequest {
                            paths,
                            installation_id,
                            existing_addon_id,
                            provider,
                            external_id,
                            channel,
                            cancel_flag,
                        },
                        |stage| {
                            let _ = output.try_send(AddonTransferEvent::Progress {
                                key: key_for_progress.clone(),
                                stage,
                            });
                        },
                    )
                    .await;
                    let _ = output
                        .send(AddonTransferEvent::Finished {
                            key,
                            result: Box::new(result),
                        })
                        .await;
                },
            ),
            Message::AddonTransferEvent,
        )
    }

    fn refresh_wow_running(&mut self) {
        let now_running = crate::wow::process::running_wow_processes();
        if now_running != self.wow_running {
            if now_running.is_empty() {
                logging::info("process", "World of Warcraft is no longer running.");
            } else {
                logging::warn(
                    "process",
                    format!(
                        "Detected running World of Warcraft process(es): {}",
                        now_running.join(", ")
                    ),
                );
            }
            self.wow_running = now_running;
        }
    }

    fn apply_snapshot(&mut self, snap: AppSnapshot) -> Task<Message> {
        self.installations = snap.installations;
        self.custom_wow_paths = snap.custom_wow_paths;
        self.active_installation_id = snap.active_installation_id;
        self.addons = snap.addons;
        self.activities = snap.activities;
        self.settings = snap.settings;
        self.settings.start_with_windows = autostart::is_enabled();
        self.refresh_wow_running();

        self.addon_view_mode = AddonViewMode::from_str_lossy(&self.settings.addon_view_mode);
        self.settings_wow_path_input = self.settings.wow_base_path.clone();
        self.settings_channel_input =
            ReleaseChannel::from_str_lossy(&self.settings.default_release_channel);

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

    fn maybe_notify_new_updates(&mut self) {
        if !self.settings.toast_notifications {
            return;
        }
        let updates: Vec<&InstalledAddon> = self.addons.iter().filter(|a| a.has_update()).collect();
        let current: HashSet<String> = updates
            .iter()
            .map(|addon| {
                tray::update_identity_key(
                    &addon.provider,
                    addon
                        .external_id
                        .as_deref()
                        .unwrap_or(&addon.primary_folder),
                    addon.latest_version.as_deref(),
                )
            })
            .collect();
        let has_new = current
            .iter()
            .any(|key| !self.notified_update_keys.contains(key));
        if has_new {
            let names: Vec<String> = updates.iter().map(|addon| addon.name.clone()).collect();
            if let Some((title, body)) =
                tray::format_updates_available_notification(names.len(), &names)
            {
                tray::show_notification(&title, &body);
            }
        }
        self.notified_update_keys = current;
    }

    fn persist_bool_setting(&self, key: &str, enabled: bool) {
        if let Ok(db) = Database::open(&self.paths.db_path) {
            let _ = db.set_setting(key, Some(if enabled { "true" } else { "false" }));
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SnapshotLoaded(result) => {
                self.busy_text = None;
                self.background_check_in_flight = false;
                match *result {
                    Ok(snap) => {
                        if self.expect_network_result {
                            self.offline.observe_success();
                            self.expect_network_result = false;
                        }
                        let snap_task = self.apply_snapshot(snap);
                        if self.notify_on_next_snapshot {
                            self.maybe_notify_new_updates();
                            self.notify_on_next_snapshot = false;
                        }
                        if self.startup_check_pending {
                            self.startup_check_pending = false;
                            let onboarding_done = Database::open(&self.paths.db_path)
                                .ok()
                                .and_then(|db| {
                                    db.get_setting("onboarding_completed").ok().flatten()
                                })
                                .as_deref()
                                == Some("true");
                            let has_keys = !self.settings.curseforge_api_key.trim().is_empty()
                                || !self.settings.wago_api_key.trim().is_empty();
                            if !onboarding_done && !has_keys {
                                self.onboarding = Some(OnboardingState::new());
                                return snap_task;
                            }
                            if let Some(inst_id) = self.active_installation_id {
                                let paths = self.paths.clone();
                                if self.addons.is_empty() {
                                    self.busy_text = Some(
                                        "Scanning AddOns across CurseForge, Wago, WoWInterface, & GitHub..."
                                            .to_string(),
                                    );
                                    self.expect_network_result = true;
                                    let scan_task = Task::perform(
                                        async move { ops::scan_installation(paths, inst_id).await },
                                        |res| Message::SnapshotLoaded(Box::new(res)),
                                    );
                                    return Task::batch([snap_task, scan_task]);
                                } else if self.addons.iter().any(|a| a.external_id.is_some()) {
                                    self.busy_text = Some(
                                        "Checking CurseForge, Wago, WoWInterface, & GitHub for updates..."
                                            .to_string(),
                                    );
                                    self.expect_network_result = true;
                                    self.notify_on_next_snapshot = true;
                                    let check_task = Task::perform(
                                        async move { ops::check_updates(paths, inst_id).await },
                                        |res| Message::SnapshotLoaded(Box::new(res)),
                                    );
                                    return Task::batch([snap_task, check_task]);
                                }
                            }
                        }
                        snap_task
                    }
                    Err(err) => {
                        self.startup_check_pending = false;
                        self.notify_on_next_snapshot = false;
                        self.expect_network_result = false;
                        self.refresh_wow_running();
                        if crate::offline::is_network_unreachable_error(&err) {
                            self.offline.observe_error(&err);
                            self.last_status_note =
                                "Offline mode: addon providers are unreachable.".to_string();
                            logging::warn("offline", format!("Providers unreachable: {err}"));
                        } else {
                            self.offline.observe_error(&err);
                            logging::error("ui", format!("Operation failed: {err}"));
                            self.banner = Some((err, true));
                        }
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
                    match *result {
                        Ok(snap) => {
                            self.offline.observe_success();
                            self.apply_snapshot(snap)
                        }
                        Err(err) if err == "MANUAL_WATCH_CANCELLED" => {
                            self.last_status_note = "Manual download watch cancelled.".to_string();
                            Task::none()
                        }
                        Err(err) => {
                            self.refresh_wow_running();
                            if crate::offline::is_network_unreachable_error(&err) {
                                self.offline.observe_error(&err);
                                self.last_status_note =
                                    "Offline mode: addon providers are unreachable.".to_string();
                                logging::warn("offline", format!("Transfer failed offline: {err}"));
                            } else {
                                self.offline.observe_error(&err);
                                logging::error("ui", format!("Addon transfer failed: {err}"));
                                self.banner = Some((err, true));
                            }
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
                        || self.browse_provider == BrowseProvider::TukUi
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
                let paths = self.paths.clone();
                let id = inst.id;
                self.busy_text = Some(format!("Loading {}...", format_client_label(&inst)));
                Task::perform(
                    async move { ops::load_snapshot(&paths, Some(id), false).await },
                    |res| Message::SnapshotLoaded(Box::new(res)),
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
                self.refresh_wow_running();
                self.busy_text = Some(
                    "Scanning AddOns across CurseForge, Wago, WoWInterface, & GitHub..."
                        .to_string(),
                );
                self.expect_network_result = true;
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::scan_installation(paths, inst_id).await },
                    |res| Message::SnapshotLoaded(Box::new(res)),
                )
            }
            Message::CheckUpdatesClicked => {
                let Some(inst_id) = self.active_installation_id else {
                    return Task::none();
                };
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.refresh_wow_running();
                self.busy_text = Some(
                    "Checking CurseForge, Wago, WoWInterface, & GitHub for updates...".to_string(),
                );
                self.expect_network_result = true;
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::check_updates(paths, inst_id).await },
                    |res| Message::SnapshotLoaded(Box::new(res)),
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
                                !self
                                    .addon_transfers
                                    .contains_key(&transfer_key(&a.provider, id))
                            })
                    })
                    .cloned()
                    .collect();
                if targets.is_empty() {
                    return Task::none();
                }
                self.refresh_wow_running();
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
                        move |mut output: iced::futures::channel::mpsc::Sender<
                            AddonTransferEvent,
                        >| async move {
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
                                    .send(AddonTransferEvent::Finished {
                                        key,
                                        result: Box::new(result),
                                    })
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
                self.refresh_wow_running();
                let inst_id = addon.installation_id;
                let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
                self.spawn_single_addon_transfer(
                    inst_id,
                    Some(addon.id),
                    addon.provider,
                    ext_id,
                    ch,
                )
            }
            Message::StartManualUpdate(addon) => {
                let Some(ext_id) = addon.external_id.clone() else {
                    return Task::none();
                };
                self.refresh_wow_running();
                let inst_id = addon.installation_id;
                let ch = ReleaseChannel::from_str_lossy(&addon.release_channel);
                self.spawn_manual_addon_transfer(
                    inst_id,
                    Some(addon.id),
                    addon.provider,
                    ext_id,
                    ch,
                )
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
                    |res| Message::SnapshotLoaded(Box::new(res)),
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
                    |res| Message::SnapshotLoaded(Box::new(res)),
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
                    |res| Message::SnapshotLoaded(Box::new(res)),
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
                    |res| Message::SnapshotLoaded(Box::new(res)),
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
                    |res| Message::AddonDetailLoaded(Box::new(res)),
                )
            }
            Message::OpenRemoteDetail(remote) => {
                let remote = *remote;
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
                    |res| Message::AddonDetailLoaded(Box::new(res)),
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
                match *result {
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
                        self.offline.observe_success();
                        let urls: Vec<String> = list
                            .iter()
                            .filter_map(|r| r.thumbnail_url.clone())
                            .collect();
                        self.browse_results = list;
                        self.queue_image_fetches(urls, 96)
                    }
                    Err(err) => {
                        if crate::offline::is_network_unreachable_error(&err) {
                            self.offline.observe_error(&err);
                            self.last_status_note =
                                "Offline mode: addon providers are unreachable.".to_string();
                        } else {
                            self.offline.observe_error(&err);
                            self.banner = Some((err, true));
                        }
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
                self.persist_bool_setting(SETTING_CLOSE_TO_TRAY, enabled);
                Task::none()
            }
            Message::SettingsBackgroundIntervalChanged(interval) => {
                self.settings.background_check_interval = interval.as_setting().to_string();
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    let _ = db.set_setting(
                        SETTING_BACKGROUND_CHECK_INTERVAL,
                        Some(interval.as_setting()),
                    );
                }
                Task::none()
            }
            Message::SettingsToastNotificationsToggled(enabled) => {
                self.settings.toast_notifications = enabled;
                self.persist_bool_setting(SETTING_TOAST_NOTIFICATIONS, enabled);
                Task::none()
            }
            Message::SettingsStartWithWindowsToggled(enabled) => {
                let result = if enabled {
                    autostart::enable()
                } else {
                    autostart::disable()
                };
                match result {
                    Ok(()) => {
                        self.settings.start_with_windows = autostart::is_enabled();
                        self.persist_bool_setting(
                            SETTING_START_WITH_WINDOWS,
                            self.settings.start_with_windows,
                        );
                    }
                    Err(err) => {
                        self.settings.start_with_windows = autostart::is_enabled();
                        self.banner = Some((err.to_string(), true));
                    }
                }
                Task::none()
            }
            Message::ExportProfileClicked => {
                let Some(inst_id) = self.active_installation_id else {
                    self.banner = Some((
                        "Select a WoW installation before exporting a profile.".to_string(),
                        true,
                    ));
                    return Task::none();
                };
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.busy_text = Some("Exporting addon profile...".to_string());
                let paths = self.paths.clone();
                Task::perform(
                    ops::export_profile_with_picker(paths, inst_id),
                    Message::ProfileExportFinished,
                )
            }
            Message::ImportProfileClicked => {
                let Some(inst_id) = self.active_installation_id else {
                    self.banner = Some((
                        "Select a WoW installation before importing a profile.".to_string(),
                        true,
                    ));
                    return Task::none();
                };
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.busy_text = Some("Importing addon profile...".to_string());
                self.expect_network_result = true;
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::import_profile_with_picker(paths, inst_id).await },
                    |res| Message::ProfileImportFinished(Box::new(res)),
                )
            }
            Message::ProfileExportFinished(result) => {
                self.busy_text = None;
                match result {
                    Ok(Some(path)) => {
                        let msg = format!("Exported addon profile to '{}'.", path.display());
                        self.last_status_note = msg.clone();
                        self.banner = Some((msg, false));
                    }
                    Ok(None) => {
                        self.last_status_note = "Profile export cancelled.".to_string();
                    }
                    Err(err) => {
                        self.banner = Some((err, true));
                    }
                }
                Task::none()
            }
            Message::ProfileImportFinished(result) => {
                self.busy_text = None;
                match *result {
                    Ok(Some(snap)) => {
                        self.expect_network_result = false;
                        self.offline.observe_success();
                        let summary = snap.message.clone();
                        let task = self.apply_snapshot(snap);
                        if let Some(msg) = summary {
                            self.banner = Some((msg, false));
                        }
                        task
                    }
                    Ok(None) => {
                        self.expect_network_result = false;
                        self.last_status_note = "Profile import cancelled.".to_string();
                        Task::none()
                    }
                    Err(err) => {
                        self.expect_network_result = false;
                        if crate::offline::is_network_unreachable_error(&err) {
                            self.offline.observe_error(&err);
                            self.last_status_note =
                                "Offline mode: addon providers are unreachable.".to_string();
                        } else {
                            self.offline.observe_error(&err);
                            self.banner = Some((err, true));
                        }
                        Task::none()
                    }
                }
            }
            Message::BackgroundCheckTick => {
                let Some(inst_id) = self.active_installation_id else {
                    return Task::none();
                };
                if self.busy_text.is_some() || self.background_check_in_flight {
                    return Task::none();
                }
                if !self.addons.iter().any(|a| a.external_id.is_some()) {
                    return Task::none();
                }
                self.background_check_in_flight = true;
                self.expect_network_result = true;
                self.notify_on_next_snapshot = true;
                let paths = self.paths.clone();
                Task::perform(
                    async move { ops::check_updates(paths, inst_id).await },
                    |res| Message::SnapshotLoaded(Box::new(res)),
                )
            }
            Message::RetryOfflineConnection => {
                if self.busy_text.is_some() || self.background_check_in_flight {
                    return Task::none();
                }
                if self.active_installation_id.is_some() {
                    self.update(Message::CheckUpdatesClicked)
                } else {
                    self.update(Message::DetectClientsClicked)
                }
            }
            Message::WindowEvent(id, event) => {
                if self.start_minimized && matches!(event, iced::window::Event::Opened { .. }) {
                    self.start_minimized = false;
                    return iced::window::set_mode(id, iced::window::Mode::Hidden);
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
                    let _ = db.set_setting(
                        SETTING_BACKGROUND_CHECK_INTERVAL,
                        Some(self.settings.background_check_interval.as_str()),
                    );
                    let _ = db.set_setting(
                        SETTING_TOAST_NOTIFICATIONS,
                        Some(if self.settings.toast_notifications {
                            "true"
                        } else {
                            "false"
                        }),
                    );
                    let _ = db.set_setting(
                        SETTING_START_WITH_WINDOWS,
                        Some(if self.settings.start_with_windows {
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
                    |res| Message::SnapshotLoaded(Box::new(res)),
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
                    Ok(msg) => {
                        self.offline.observe_success();
                        self.banner = Some((msg, false));
                    }
                    Err(err) => {
                        if crate::offline::is_network_unreachable_error(&err) {
                            self.offline.observe_error(&err);
                            self.last_status_note =
                                "Offline mode: addon providers are unreachable.".to_string();
                        } else {
                            self.offline.observe_error(&err);
                            self.banner = Some((err, true));
                        }
                    }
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
                self.expect_network_result = true;
                let paths = self.paths.clone();
                let inst_id = self.active_installation_id;
                Task::perform(ops::detect_clients(paths, inst_id), |res| {
                    Message::SnapshotLoaded(Box::new(res))
                })
            }
            Message::OpenLogsFolder => {
                if let Err(err) = open::that(&self.paths.logs_dir) {
                    logging::warn(
                        "ui",
                        format!(
                            "Failed to open logs folder '{}': {err}",
                            self.paths.logs_dir.display()
                        ),
                    );
                    self.banner = Some((format!("Could not open logs folder: {err}"), true));
                }
                Task::none()
            }
            Message::CustomWowPathInputChanged(val) => {
                self.custom_wow_path_input = val;
                Task::none()
            }
            Message::BrowseCustomWowFolderClicked => {
                if self.browsing_custom_folder {
                    return Task::none();
                }
                self.browsing_custom_folder = true;
                Task::perform(ops::browse_for_wow_folder(), Message::CustomWowFolderPicked)
            }
            Message::CustomWowFolderPicked(res) => {
                self.browsing_custom_folder = false;
                match res {
                    Ok(Some(path)) => {
                        self.custom_wow_path_input = path;
                    }
                    Ok(None) => {}
                    Err(err) => {
                        logging::warn("custom_folder", format!("Folder picker error: {err}"));
                        self.banner = Some((err, true));
                    }
                }
                Task::none()
            }
            Message::AddCustomWowFolderClicked => {
                if self.busy_text.is_some() {
                    return Task::none();
                }
                let raw = self.custom_wow_path_input.trim().to_string();
                if raw.is_empty() {
                    self.banner = Some((
                        "Enter or browse to a World of Warcraft folder path first.".to_string(),
                        true,
                    ));
                    return Task::none();
                }
                self.busy_text = Some("Validating and adding custom WoW folder...".to_string());
                let paths = self.paths.clone();
                let inst_id = self.active_installation_id;
                self.custom_wow_path_input.clear();
                Task::perform(ops::add_custom_wow_folder(paths, raw, inst_id), |res| {
                    Message::SnapshotLoaded(Box::new(res))
                })
            }
            Message::RemoveCustomWowFolderClicked(source_path) => {
                if self.busy_text.is_some() {
                    return Task::none();
                }
                self.busy_text = Some("Removing custom WoW folder from WowRust...".to_string());
                let paths = self.paths.clone();
                let inst_id = self.active_installation_id;
                Task::perform(
                    ops::remove_custom_wow_folder(paths, source_path, inst_id),
                    |res| Message::SnapshotLoaded(Box::new(res)),
                )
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
            Message::AppUpdateEvent(ev) => match *ev {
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
                    if crate::offline::is_network_unreachable_error(&message) {
                        self.offline.observe_error(&message);
                    }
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
            Message::OpenLinkModal(addon) => {
                self.link_modal = Some(LinkModalState::new(*addon, false));
                self.update(Message::SearchLinkCandidates)
            }
            Message::OpenSwitchProviderModal(addon) => {
                self.link_modal = Some(LinkModalState::new(*addon, true));
                self.update(Message::SearchLinkCandidates)
            }
            Message::CloseLinkModal => {
                if self.link_modal.as_ref().is_none_or(|m| !m.submitting) {
                    self.link_modal = None;
                }
                Task::none()
            }
            Message::LinkModalQueryChanged(q) => {
                if let Some(ref mut modal) = self.link_modal {
                    modal.query = q;
                }
                Task::none()
            }
            Message::LinkModalFilterChanged(filter) => {
                if let Some(ref mut modal) = self.link_modal {
                    modal.provider_filter = filter;
                    modal.error = None;
                }
                if filter == LinkProviderFilter::CurseForge
                    && self.settings.curseforge_api_key.trim().is_empty()
                {
                    if let Some(ref mut modal) = self.link_modal {
                        modal.candidates.clear();
                        modal.loading = false;
                    }
                    return Task::none();
                }
                self.update(Message::SearchLinkCandidates)
            }
            Message::LinkModalUrlChanged(url) => {
                if let Some(ref mut modal) = self.link_modal {
                    modal.url_input = url;
                    modal.error = None;
                }
                Task::none()
            }
            Message::SearchLinkCandidates => {
                let (query, provider_filter) = match self.link_modal.as_mut() {
                    Some(modal) if !modal.query.trim().is_empty() => {
                        modal.loading = true;
                        modal.searched = true;
                        modal.error = None;
                        (
                            modal.query.clone(),
                            modal.provider_filter.to_provider_kind(),
                        )
                    }
                    _ => return Task::none(),
                };
                let paths = self.paths.clone();
                let inst_id = self.active_installation_id;
                Task::perform(
                    async move {
                        ops::matching::search_link_candidates(
                            paths,
                            inst_id,
                            provider_filter,
                            query,
                        )
                        .await
                    },
                    Message::LinkCandidatesLoaded,
                )
            }
            Message::LinkCandidatesLoaded(res) => {
                if let Some(ref mut modal) = self.link_modal {
                    modal.loading = false;
                    match res {
                        Ok(list) => {
                            let urls: Vec<String> = list
                                .iter()
                                .filter_map(|r| r.thumbnail_url.clone())
                                .collect();
                            modal.candidates = list;
                            return self.queue_image_fetches(urls, 96);
                        }
                        Err(err) => {
                            modal.candidates.clear();
                            modal.error = Some(err);
                        }
                    }
                }
                Task::none()
            }
            Message::SelectLinkCandidate(provider, ext_id) => {
                let (inst_id, addon_id, is_switch) = match self.link_modal.as_mut() {
                    Some(modal) if !modal.submitting => {
                        modal.submitting = true;
                        modal.error = None;
                        (modal.addon.installation_id, modal.addon.id, modal.is_switch)
                    }
                    _ => return Task::none(),
                };
                let paths = self.paths.clone();
                Task::perform(
                    async move {
                        if is_switch {
                            ops::matching::switch_addon_provider(
                                paths, inst_id, addon_id, provider, ext_id,
                            )
                            .await
                        } else {
                            ops::matching::link_addon_to_provider(
                                paths, inst_id, addon_id, provider, ext_id,
                            )
                            .await
                        }
                    },
                    |res| Message::LinkOperationFinished(Box::new(res)),
                )
            }
            Message::SubmitLinkModalUrl => {
                let (inst_id, addon_id, is_switch, raw_url) = match self.link_modal.as_mut() {
                    Some(modal) if !modal.submitting => {
                        let raw = modal.url_input.trim().to_string();
                        if raw.is_empty() {
                            return Task::none();
                        }
                        modal.submitting = true;
                        modal.error = None;
                        (
                            modal.addon.installation_id,
                            modal.addon.id,
                            modal.is_switch,
                            raw,
                        )
                    }
                    _ => return Task::none(),
                };
                let parsed = match crate::providers::url_parser::parse_addon_url(&raw_url) {
                    Ok(p) => p,
                    Err(err) => {
                        if let Some(ref mut modal) = self.link_modal {
                            modal.submitting = false;
                            modal.error = Some(err);
                        }
                        return Task::none();
                    }
                };
                let paths = self.paths.clone();
                let provider = parsed.provider.as_str().to_string();
                let identifier = parsed.identifier;
                Task::perform(
                    async move {
                        if is_switch {
                            ops::matching::switch_addon_provider(
                                paths, inst_id, addon_id, provider, identifier,
                            )
                            .await
                        } else {
                            ops::matching::link_addon_to_provider(
                                paths, inst_id, addon_id, provider, identifier,
                            )
                            .await
                        }
                    },
                    |res| Message::LinkOperationFinished(Box::new(res)),
                )
            }
            Message::LinkOperationFinished(res) => match *res {
                Ok(snap) => {
                    self.link_modal = None;
                    let note = snap.message.clone();
                    let task = self.apply_snapshot(snap);
                    if let Some(msg) = note {
                        self.banner = Some((msg, false));
                    }
                    task
                }
                Err(err) => {
                    if let Some(ref mut modal) = self.link_modal {
                        modal.submitting = false;
                        modal.error = Some(err);
                    } else {
                        self.banner = Some((err, true));
                    }
                    Task::none()
                }
            },
            Message::OpenInstallUrlModal => {
                self.install_url_modal = Some(InstallUrlModalState::default());
                Task::none()
            }
            Message::CloseInstallUrlModal => {
                if self
                    .install_url_modal
                    .as_ref()
                    .is_none_or(|m| !m.submitting)
                {
                    self.install_url_modal = None;
                }
                Task::none()
            }
            Message::InstallUrlModalChanged(val) => {
                if let Some(ref mut modal) = self.install_url_modal {
                    modal.url_input = val;
                    modal.error = None;
                }
                Task::none()
            }
            Message::SubmitInstallUrlModal => {
                let Some(inst_id) = self.active_installation_id else {
                    if let Some(ref mut modal) = self.install_url_modal {
                        modal.error =
                            Some("Select or detect a WoW installation first.".to_string());
                    }
                    return Task::none();
                };
                let raw_url = match self.install_url_modal.as_mut() {
                    Some(modal) if !modal.submitting => {
                        let raw = modal.url_input.trim().to_string();
                        if raw.is_empty() {
                            return Task::none();
                        }
                        modal.submitting = true;
                        modal.error = None;
                        raw
                    }
                    _ => return Task::none(),
                };
                let paths = self.paths.clone();
                Task::perform(
                    async move {
                        ops::matching::resolve_addon_from_url(&paths, inst_id, &raw_url).await
                    },
                    |res| Message::InstallUrlResolved(Box::new(res)),
                )
            }
            Message::InstallUrlResolved(res) => match *res {
                Ok((provider, external_id, remote)) => {
                    if !remote.allow_distribution {
                        if let Some(ref mut modal) = self.install_url_modal {
                            modal.submitting = false;
                            modal.error = Some(format!(
                                "{} disables third-party downloads on {} (Manual Download). Try its GitHub Releases or WoWInterface URL instead.",
                                remote.name,
                                provider.label()
                            ));
                        }
                        return Task::none();
                    }
                    let Some(inst_id) = self.active_installation_id else {
                        self.install_url_modal = None;
                        return Task::none();
                    };
                    self.install_url_modal = None;
                    let ch = ReleaseChannel::from_str_lossy(&self.settings.default_release_channel);
                    self.spawn_single_addon_transfer(
                        inst_id,
                        None,
                        provider.as_str().to_string(),
                        external_id,
                        ch,
                    )
                }
                Err(err) => {
                    if let Some(ref mut modal) = self.install_url_modal {
                        modal.submitting = false;
                        modal.error = Some(err);
                    } else {
                        self.banner = Some((err, true));
                    }
                    Task::none()
                }
            },
            Message::OpenOnboarding => {
                self.onboarding = Some(OnboardingState::new());
                Task::none()
            }
            Message::OnboardingStepSelected(step) => {
                if let Some(ref mut ob) = self.onboarding {
                    ob.step = step;
                    ob.status_message = None;
                }
                Task::none()
            }
            Message::OnboardingCfKeyChanged(val) => {
                if let Some(ref mut ob) = self.onboarding {
                    ob.cf_api_key_input = val;
                    ob.status_message = None;
                }
                Task::none()
            }
            Message::OnboardingWagoKeyChanged(val) => {
                if let Some(ref mut ob) = self.onboarding {
                    ob.wago_key_input = val;
                    ob.status_message = None;
                }
                Task::none()
            }
            Message::OnboardingSaveCfKey => {
                let key = self
                    .onboarding
                    .as_ref()
                    .map(|ob| ob.cf_api_key_input.trim().to_string())
                    .unwrap_or_default();
                if key.is_empty() {
                    return Task::none();
                }
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    let _ = db.set_setting(SETTING_CURSEFORGE_API_KEY, Some(&key));
                }
                self.settings.curseforge_api_key = key;
                if let Some(ref mut ob) = self.onboarding {
                    ob.cf_api_key_input.clear();
                    ob.status_message =
                        Some(("CurseForge API key saved locally.".to_string(), false));
                }
                Task::none()
            }
            Message::OnboardingSaveWagoKey => {
                let key = self
                    .onboarding
                    .as_ref()
                    .map(|ob| ob.wago_key_input.trim().to_string())
                    .unwrap_or_default();
                if key.is_empty() {
                    return Task::none();
                }
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    let _ = db.set_setting(SETTING_WAGO_API_KEY, Some(&key));
                }
                self.settings.wago_api_key = key;
                if let Some(ref mut ob) = self.onboarding {
                    ob.wago_key_input.clear();
                    ob.status_message = Some(("Wago Access Key saved locally.".to_string(), false));
                }
                Task::none()
            }
            Message::OnboardingTestCfKey => {
                let candidate = self
                    .onboarding
                    .as_ref()
                    .map(|ob| ob.cf_api_key_input.trim().to_string())
                    .filter(|k| !k.is_empty())
                    .unwrap_or_else(|| self.settings.curseforge_api_key.clone());
                if let Some(ref mut ob) = self.onboarding {
                    ob.testing_cf = true;
                    ob.status_message = None;
                }
                Task::perform(ops::test_curseforge_key(candidate), |res| {
                    Message::OnboardingKeyTested(true, res)
                })
            }
            Message::OnboardingTestWagoKey => {
                let candidate = self
                    .onboarding
                    .as_ref()
                    .map(|ob| ob.wago_key_input.trim().to_string())
                    .filter(|k| !k.is_empty())
                    .unwrap_or_else(|| self.settings.wago_api_key.clone());
                if let Some(ref mut ob) = self.onboarding {
                    ob.testing_wago = true;
                    ob.status_message = None;
                }
                Task::perform(ops::test_wago_key(candidate), |res| {
                    Message::OnboardingKeyTested(false, res)
                })
            }
            Message::OnboardingKeyTested(is_cf, res) => {
                if let Some(ref mut ob) = self.onboarding {
                    if is_cf {
                        ob.testing_cf = false;
                    } else {
                        ob.testing_wago = false;
                    }
                    ob.status_message = match res {
                        Ok(msg) => Some((msg, false)),
                        Err(err) => Some((err, true)),
                    };
                }
                Task::none()
            }
            Message::SkipOnboarding | Message::FinishOnboarding => {
                if let Ok(db) = Database::open(&self.paths.db_path) {
                    let _ = db.set_setting("onboarding_completed", Some("true"));
                }
                self.onboarding = None;
                if let Some(inst_id) = self.active_installation_id {
                    let paths = self.paths.clone();
                    if self.addons.is_empty() {
                        self.busy_text = Some(
                            "Scanning AddOns across GitHub, WoWInterface, TukUI & configured providers..."
                                .to_string(),
                        );
                        return Task::perform(
                            async move { ops::scan_installation(paths, inst_id).await },
                            |res| Message::SnapshotLoaded(Box::new(res)),
                        );
                    }
                }
                Task::none()
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let exp = self.active_expansion_theme();
        let palette = exp.palette();
        let sidebar = views::sidebar::view(self, palette);

        let body_content: Element<'_, Message> = if let Some(ref detail) = self.selected_detail {
            views::detail::view(self, detail, palette)
        } else {
            match self.page {
                Page::MyAddons => views::my_addons::view(self, palette),
                Page::Browse => views::browse::view(self, palette),
                Page::Activity => views::activity::view(self, palette),
                Page::Settings => views::settings::view(self, palette),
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
                        wc_text_button(
                            "Dismiss",
                            WcButtonTone::Iron,
                            false,
                            Some(Message::DismissBanner),
                            [4, 10],
                            12,
                        ),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([8, 12])
                .style(theme::banner_style(is_err)),
            );
        }

        main_col = main_col.push(
            container(body_content)
                .width(Length::Fill)
                .height(Length::Fill),
        );

        let footer_text = self
            .busy_text
            .as_deref()
            .unwrap_or(self.last_status_note.as_str());
        let footer_badge_color = if self.busy_text.is_some() {
            palette.accent_bright
        } else {
            palette.trim
        };
        let flavor_str = self
            .active_installation()
            .map(|i| i.flavor.as_str())
            .unwrap_or("retail");
        let footer_strip = ornate::wrap_ornate(
            container(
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
                    text(format!("{} Edition", exp.badge_label(flavor_str)))
                        .size(11)
                        .color(palette.text_muted),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([7, 14]),
            OrnateKind::WoodBar,
            palette,
            Length::Fill,
        );

        main_col = main_col.push(footer_strip);

        let main_area = container(main_col)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top: 28.0,
                right: 20.0,
                bottom: 28.0,
                left: 20.0,
            });

        let main_stone_panel = ornate::wrap_ornate_sized(
            main_area,
            OrnateKind::MainStoneFrame {
                show_atmosphere: true,
            },
            palette,
            Length::Fill,
            Length::Fill,
        );

        let base = container(
            row![sidebar, main_stone_panel]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::solid_bg_box(palette.bg_root));

        let mut layers = stack![base].width(Length::Fill).height(Length::Fill);
        if let Some(ref ob) = self.onboarding {
            layers = layers.push(views::onboarding::view(self, ob, palette));
        } else if let Some(ref modal) = self.link_modal {
            layers = layers.push(views::modals::view_link_modal(self, modal, palette));
        } else if let Some(ref modal) = self.install_url_modal {
            layers = layers.push(views::modals::view_install_url_modal(self, modal, palette));
        }
        layers.into()
    }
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
