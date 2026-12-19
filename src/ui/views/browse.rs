//! Explore / Browse Addons page: multi-provider search, GitHub repo URL install, and results list.

use std::collections::HashSet;

use iced::alignment::Vertical;
use iced::widget::{button, column, container, pick_list, row, space, text, text_input};
use iced::{Element, Length};

use crate::providers::github::GitHubClient;
use crate::ui::app::{App, BrowseProvider, BrowseSort, Message};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::{
    format_downloads_words, render_addon_icon, render_transfer_progress,
    render_transfer_progress_with_cancel, transfer_key, vertical_scrollable, wc_text_button,
};
use crate::ui::warcraft_assets::WcButtonTone;

pub fn view(app: &App, palette: ThemePalette) -> Element<'_, Message> {
    let is_busy = app.busy_text.is_some();
    let active = app.active_installation();
    let installed_keys: HashSet<String> = app
        .addons
        .iter()
        .filter_map(|a| {
            a.external_id
                .as_deref()
                .map(|id| transfer_key(&a.provider, id))
        })
        .collect();

    let header_row = row![
        text("Explore Addons").size(24).color(palette.text_primary),
        space().width(Length::Fill),
        wc_text_button(
            "Install from URL",
            WcButtonTone::Brass,
            active.is_none(),
            active.is_some().then_some(Message::OpenInstallUrlModal),
            [7, 14],
            12,
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let gh_transfer_stage = GitHubClient::parse_repo_slug(&app.github_url_input)
        .and_then(|slug| app.addon_transfers.get(&transfer_key("github", &slug)));

    let gh_action: Element<'_, Message> = if let Some(stage) = gh_transfer_stage {
        render_transfer_progress(stage, 165.0, palette)
    } else {
        let gh_disabled = is_busy || active.is_none() || app.github_url_input.trim().is_empty();
        wc_text_button(
            "Install GitHub",
            WcButtonTone::Blue,
            gh_disabled,
            (!gh_disabled).then_some(Message::InstallGithubUrlClicked),
            [8, 14],
            12,
        )
    };

    let search_bar = ornate::wrap_ornate(
        container(
            column![
                header_row,
                row![
                    text_input(
                        "Search CurseForge, Wago, WoWInterface, or TukUI addons (e.g. HandyNotes, Details, ElvUI)...",
                        &app.browse_query
                    )
                    .on_input(Message::BrowseQueryChanged)
                    .on_submit(Message::SubmitBrowseSearch)
                    .padding(9)
                    .width(Length::Fill)
                    .style(theme::dark_input(palette)),
                    pick_list(
                        BrowseProvider::ALL.as_slice(),
                        Some(app.browse_provider),
                        Message::BrowseProviderChanged,
                    )
                    .padding([8, 10])
                    .style(theme::dark_pick_list(palette)),
                    pick_list(
                        BrowseSort::ALL.as_slice(),
                        Some(app.browse_sort),
                        Message::BrowseSortChanged,
                    )
                    .padding([8, 10])
                    .style(theme::dark_pick_list(palette)),
                    wc_text_button(
                        "Search",
                        WcButtonTone::Blue,
                        is_busy,
                        (!is_busy).then_some(Message::SubmitBrowseSearch),
                        [9, 16],
                        13,
                    ),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                row![
                    text_input(
                        "Or paste a GitHub repo URL (e.g. https://github.com/owner/repo)...",
                        &app.github_url_input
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
        .padding(14),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

    let results_elem: Element<'_, Message> = if app.browse_results.is_empty() {
        ornate::wrap_ornate_sized(
            container(
                text(if app.browse_searched {
                    "No addons found. Try a different search term, switch provider, or check Settings."
                } else {
                    "Search CurseForge, Wago, WoWInterface, or TukUI — or paste a GitHub repo URL to install addons."
                })
                .size(14)
                .color(palette.text_muted),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
            OrnateKind::StonePanel,
            palette,
            Length::Fill,
            Length::Fill,
        )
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
        for remote in &app.browse_results {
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
            let icon = render_addon_icon(
                app,
                remote.thumbnail_url.as_deref(),
                &remote.name,
                38.0,
                palette,
            );

            let install_btn: Element<'_, Message> = if let Some(stage) =
                app.addon_transfers.get(&row_key)
            {
                render_transfer_progress_with_cancel(stage, Some(&row_key), 165.0, palette)
            } else if is_installed {
                container(text("Installed").size(12))
                    .padding([6, 12])
                    .style(theme::badge_style(theme::ACCENT_EMERALD))
                    .into()
            } else if !remote.allow_distribution {
                let dl_disabled = is_busy || active.is_none();
                wc_text_button(
                    "Download",
                    WcButtonTone::Blue,
                    dl_disabled,
                    (!dl_disabled).then(|| {
                        Message::StartManualRemoteInstall(
                            remote.provider.clone(),
                            remote.external_id.clone(),
                        )
                    }),
                    [6, 12],
                    12,
                )
            } else {
                let inst_disabled = is_busy || active.is_none();
                wc_text_button(
                    "Install",
                    WcButtonTone::Blue,
                    inst_disabled,
                    (!inst_disabled).then(|| Message::InstallRemoteAddon(Box::new(remote.clone()))),
                    [6, 14],
                    12,
                )
            };

            let action_col = row![
                wc_text_button(
                    "Preview",
                    WcButtonTone::Slate,
                    false,
                    Some(Message::OpenRemoteDetail(Box::new(remote.clone()))),
                    [6, 10],
                    12,
                ),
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
                                text(&remote.name).size(15).color(theme::TEXT_WHITE),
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
                    .on_press(Message::OpenRemoteDetail(Box::new(remote.clone()))),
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
                OrnateKind::WoodCard,
                palette,
                Length::Fill,
            ));
        }

        ornate::wrap_ornate_sized(
            container(
                column![table_header, vertical_scrollable(list_col, palette)]
                    .spacing(6)
                    .height(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(10),
            OrnateKind::StonePanel,
            palette,
            Length::Fill,
            Length::Fill,
        )
    };

    column![search_bar, results_elem]
        .spacing(12)
        .height(Length::Fill)
        .into()
}
