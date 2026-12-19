//! Settings view: app self-updater, provider API credentials, WoW path/channel/tray preferences, and detected clients.

use iced::alignment::Vertical;
use iced::widget::{
    checkbox, column, container, image, pick_list, progress_bar, row, space, text, text_input,
};
use iced::{Element, Length};

use crate::db::BackgroundCheckInterval;
use crate::providers::ReleaseChannel;
use crate::ui::app::{App, AppUpdateState, Message};
use crate::ui::icons::{self, Icon};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::{
    format_client_label, vertical_scrollable, wc_hero_button, wc_text_button,
};
use crate::ui::warcraft_assets::WcButtonTone;
use crate::updater;

pub fn view(app: &App, palette: ThemePalette) -> Element<'_, Message> {
    let is_busy = app.busy_text.is_some();
    let api_placeholder = if app.settings.curseforge_api_key.trim().is_empty() {
        "Enter CurseForge API Key ($2a$10$...)"
    } else {
        "CurseForge API Key configured (leave blank to keep current)"
    };
    let wago_placeholder = if app.settings.wago_api_key.trim().is_empty() {
        "Enter Wago Access Key (from addons.wago.io / Patreon account)"
    } else {
        "Wago Access Key configured (leave blank to keep current)"
    };
    let gh_placeholder = if app.settings.github_token.trim().is_empty() {
        "Optional GitHub Token (raises API limit; WoWI & GitHub work without keys)"
    } else {
        "GitHub Token configured (leave blank to keep current)"
    };

    let api_card = ornate::wrap_ornate(
        container(
            column![
                text("Provider & App Configuration")
                    .size(16)
                    .color(palette.text_primary),
                text("CurseForge, Wago Access Key (addons.wago.io / Patreon), and optional GitHub tokens are stored locally in %LOCALAPPDATA%\\WowRust\\wowrust.db. WoWInterface & GitHub Releases work without API keys.")
                    .size(12)
                    .color(palette.text_muted),
                row![
                    text_input(api_placeholder, &app.settings_api_key_input)
                        .secure(true)
                        .on_input(Message::SettingsApiKeyChanged)
                        .padding(9)
                        .width(Length::Fill)
                        .style(theme::dark_input(palette)),
                    wc_text_button(
                        "Test CurseForge",
                        WcButtonTone::Iron,
                        is_busy,
                        (!is_busy).then_some(Message::TestCurseForge),
                        [9, 14],
                        13,
                    ),
                ]
                .spacing(8),
                row![
                    text_input(wago_placeholder, &app.settings_wago_key_input)
                        .secure(true)
                        .on_input(Message::SettingsWagoKeyChanged)
                        .padding(9)
                        .width(Length::Fill)
                        .style(theme::dark_input(palette)),
                    wc_text_button(
                        "Test Wago",
                        WcButtonTone::Iron,
                        is_busy,
                        (!is_busy).then_some(Message::TestWago),
                        [9, 14],
                        13,
                    ),
                ]
                .spacing(8),
                text_input(gh_placeholder, &app.settings_github_token_input)
                    .secure(true)
                    .on_input(Message::SettingsGithubTokenChanged)
                    .padding(9)
                    .width(Length::Fill)
                    .style(theme::dark_input(palette)),
                row![
                    column![
                        text("World of Warcraft Base Folder")
                            .size(12)
                            .color(palette.text_muted),
                        text_input(
                            r"C:\Program Files (x86)\World of Warcraft",
                            &app.settings_wow_path_input
                        )
                        .on_input(Message::SettingsWowPathChanged)
                        .padding(8)
                        .style(theme::dark_input(palette)),
                    ]
                    .spacing(4)
                    .width(Length::FillPortion(3)),
                    column![
                        text("Default Channel")
                            .size(12)
                            .color(palette.text_muted),
                        pick_list(
                            ReleaseChannel::ALL.as_slice(),
                            Some(app.settings_channel_input),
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
                    checkbox(app.settings.close_to_tray)
                        .label("Minimize to system tray instead of closing when clicking X")
                        .on_toggle(Message::SettingsCloseToTrayToggled)
                        .size(16),
                ]
                .align_y(Vertical::Center),
                row![
                    column![
                        text("Background update checks")
                            .size(12)
                            .color(palette.text_muted),
                        pick_list(
                            BackgroundCheckInterval::ALL.as_slice(),
                            Some(BackgroundCheckInterval::from_setting(
                                &app.settings.background_check_interval
                            )),
                            Message::SettingsBackgroundIntervalChanged,
                        )
                        .padding([8, 10])
                        .style(theme::dark_pick_list(palette)),
                    ]
                    .spacing(4)
                    .width(Length::FillPortion(1)),
                    column![
                        text("Default is every 4 hours while WowRust is running, including when minimized to the tray.")
                            .size(12)
                            .color(palette.text_muted),
                    ]
                    .spacing(4)
                    .width(Length::FillPortion(2)),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
                row![
                    checkbox(app.settings.toast_notifications)
                        .label("Show Windows notification when updates arrive")
                        .on_toggle(Message::SettingsToastNotificationsToggled)
                        .size(16),
                ]
                .align_y(Vertical::Center),
                row![
                    checkbox(app.settings.start_with_windows)
                        .label("Start with Windows (current user, no admin required)")
                        .on_toggle(Message::SettingsStartWithWindowsToggled)
                        .size(16),
                ]
                .align_y(Vertical::Center),
                row![
                    wc_text_button(
                        "Export Profile (JSON)",
                        WcButtonTone::Iron,
                        is_busy,
                        (!is_busy).then_some(Message::ExportProfileClicked),
                        [9, 14],
                        13,
                    ),
                    wc_text_button(
                        "Import Profile (JSON)",
                        WcButtonTone::Iron,
                        is_busy,
                        (!is_busy).then_some(Message::ImportProfileClicked),
                        [9, 14],
                        13,
                    ),
                ]
                .spacing(8),
                row![wc_text_button(
                    "Save Settings",
                    WcButtonTone::Blue,
                    false,
                    Some(Message::SaveSettings),
                    [9, 16],
                    13,
                )],
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(16),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

    let mut installs_col = column![].spacing(6);
    let mut active_custom_sources = std::collections::HashSet::new();
    for inst in &app.installations {
        let mut badges = row![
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
        .spacing(8)
        .align_y(Vertical::Center);

        if inst.is_custom {
            badges = badges.push(
                container(text("Custom").size(10))
                    .padding([2, 6])
                    .style(theme::badge_style(theme::ACCENT_GOLD)),
            );
        }

        let mut row_content = row![
            image(app.client_icon_handle(inst)).width(26).height(26),
            column![
                badges,
                text(&inst.addons_path).size(11).color(palette.text_muted),
            ]
            .spacing(3)
            .width(Length::Fill),
            text(inst.game_version.as_deref().unwrap_or("-"))
                .size(12)
                .color(palette.text_muted),
        ]
        .spacing(10)
        .align_y(Vertical::Center);

        if inst.is_custom {
            let source_key = inst
                .custom_source_path
                .clone()
                .unwrap_or_else(|| inst.root_path.clone());
            active_custom_sources.insert(source_key.clone());
            row_content = row_content.push(wc_text_button(
                "Remove",
                WcButtonTone::Iron,
                is_busy,
                (!is_busy).then_some(Message::RemoveCustomWowFolderClicked(source_key)),
                [5, 10],
                11,
            ));
        }

        installs_col = installs_col.push(ornate::wrap_ornate(
            container(row_content).width(Length::Fill).padding(10),
            OrnateKind::WoodBar,
            palette,
            Length::Fill,
        ));
    }

    for custom in &app.custom_wow_paths {
        if active_custom_sources.contains(&custom.path) {
            continue;
        }
        installs_col = installs_col.push(ornate::wrap_ornate(
            container(
                row![
                    icons::icon(Icon::AlertTriangle, 18.0, theme::ACCENT_GOLD),
                    column![
                        row![
                            text(custom.label.as_deref().unwrap_or("Custom WoW Folder"))
                                .size(14)
                                .color(palette.text_primary),
                            container(text("Custom").size(10))
                                .padding([2, 6])
                                .style(theme::badge_style(theme::ACCENT_GOLD)),
                            container(text("Unavailable").size(10))
                                .padding([2, 6])
                                .style(theme::badge_style(theme::ACCENT_CRIMSON)),
                        ]
                        .spacing(8)
                        .align_y(Vertical::Center),
                        text(&custom.path).size(11).color(palette.text_muted),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                    wc_text_button(
                        "Remove",
                        WcButtonTone::Iron,
                        is_busy,
                        (!is_busy)
                            .then_some(Message::RemoveCustomWowFolderClicked(custom.path.clone(),)),
                        [5, 10],
                        11,
                    ),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding(10),
            OrnateKind::WoodBar,
            palette,
            Length::Fill,
        ));
    }

    let update_checking = matches!(
        app.app_update_state,
        AppUpdateState::Checking | AppUpdateState::Downloading { .. }
    );

    let update_status_line: Element<'_, Message> = match &app.app_update_state {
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
                    (
                        format!(
                            "Downloading WowRust v{version}... {}%",
                            (f * 100.0).round() as u32
                        ),
                        f,
                    )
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
        AppUpdateState::Checking => {
            text("Checking GitHub Releases for a newer WowRust version...")
                .size(12)
                .color(palette.text_muted)
                .into()
        }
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
            text(err)
                .size(12)
                .color(palette.text_muted)
                .width(Length::Fill),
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

    let mut app_update_actions = row![wc_text_button(
        if update_checking {
            "Checking..."
        } else {
            "Check for Updates"
        },
        WcButtonTone::Bronze,
        update_checking,
        (!update_checking).then_some(Message::CheckAppUpdateClicked),
        [8, 14],
        13,
    )]
    .spacing(8)
    .align_y(Vertical::Center);

    if let AppUpdateState::Ready(ref pending) = app.app_update_state {
        app_update_actions = app_update_actions.push(wc_hero_button(
            format!("Restart & Install v{}", pending.version),
            WcButtonTone::Blue,
            false,
            Some(Message::RestartToApplyAppUpdate),
            [8, 14],
            13,
        ));
    }

    app_update_actions = app_update_actions.push(wc_text_button(
        "View Releases",
        WcButtonTone::Brass,
        false,
        Some(Message::OpenExternalUrl(
            updater::RELEASES_PAGE_URL.to_string(),
        )),
        [8, 12],
        12,
    ));

    let app_update_card = ornate::wrap_ornate(
        container(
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
        .padding(16),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

    let add_custom_disabled = is_busy || app.custom_wow_path_input.trim().is_empty();
    let browse_disabled = is_busy || app.browsing_custom_folder;

    let clients_card = ornate::wrap_ornate(
        container(
            column![
                row![
                    text("Detected WoW Installations & Diagnostics")
                        .size(16)
                        .color(palette.text_primary),
                    space().width(Length::Fill),
                    wc_text_button(
                        "Open Logs Folder",
                        WcButtonTone::Iron,
                        false,
                        Some(Message::OpenLogsFolder),
                        [7, 12],
                        12,
                    ),
                    wc_text_button(
                        "Re-Detect Clients",
                        WcButtonTone::Bronze,
                        is_busy,
                        (!is_busy).then_some(Message::DetectClientsClicked),
                        [7, 12],
                        12,
                    ),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                text(format!("App Data Folder: {}", app.paths.data_dir.display()))
                    .size(11)
                    .color(palette.text_muted),
                text(format!("Logs Folder: {}", app.paths.logs_dir.display()))
                    .size(11)
                    .color(palette.text_muted),
                column![
                    text("Add Custom WoW Folder (root with .build.info, flavor folder like _retail_, or Interface\\AddOns)")
                        .size(12)
                        .color(palette.text_muted),
                    row![
                        text_input(
                            r"D:\Games\World of Warcraft or _retail_ or Interface\AddOns",
                            &app.custom_wow_path_input,
                        )
                        .on_input(Message::CustomWowPathInputChanged)
                        .padding(8)
                        .width(Length::Fill)
                        .style(theme::dark_input(palette)),
                        wc_text_button(
                            if app.browsing_custom_folder {
                                "Browsing..."
                            } else {
                                "Browse"
                            },
                            WcButtonTone::Iron,
                            browse_disabled,
                            (!browse_disabled).then_some(Message::BrowseCustomWowFolderClicked),
                            [8, 12],
                            12,
                        ),
                        wc_text_button(
                            "Add Folder",
                            WcButtonTone::Blue,
                            add_custom_disabled,
                            (!add_custom_disabled).then_some(Message::AddCustomWowFolderClicked),
                            [8, 14],
                            12,
                        ),
                    ]
                    .spacing(8)
                    .align_y(Vertical::Center),
                    text("Removing a custom folder only removes it from WowRust tracking — game files on disk are never deleted.")
                        .size(11)
                        .color(palette.text_muted),
                ]
                .spacing(5),
                installs_col,
            ]
            .spacing(10),
        )
        .width(Length::Fill)
        .padding(16),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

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
