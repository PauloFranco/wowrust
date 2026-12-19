//! My Addons page: search/filter toolbar, Cards & Rows view modes, and individual addon cards/rows.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, pick_list, row, space, text, text_input};
use iced::{Element, Length};

use crate::db::InstalledAddon;
use crate::providers::{ProviderKind, ReleaseChannel};
use crate::ui::app::{AddonFilter, AddonViewMode, App, Message, Page};
use crate::ui::icons::{self, Icon};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::{
    confirm_remove_button, ignore_action_button, matches_filter, provider_badge_color,
    remove_action_button, render_addon_icon, render_addon_icon_card, render_status_badge,
    render_transfer_progress_with_cancel, transfer_key, truncate_chars, vertical_scrollable,
    wc_hero_button, wc_text_button,
};
use crate::ui::warcraft_assets::WcButtonTone;

pub fn view(app: &App, palette: ThemePalette) -> Element<'_, Message> {
    let active = app.active_installation();
    let is_busy = app.busy_text.is_some();

    let eligible_updates = app
        .addons
        .iter()
        .filter(|a| !a.is_ignored && a.allow_distribution && a.status == "update_available")
        .count();

    let update_all_disabled = is_busy || eligible_updates == 0;
    let check_disabled = is_busy || active.is_none();
    let actions = row![
        wc_hero_button(
            format!("UPDATE ALL ({eligible_updates})"),
            WcButtonTone::Blue,
            update_all_disabled,
            (!update_all_disabled).then_some(Message::UpdateAllClicked),
            [9, 19],
            12,
        ),
        wc_text_button(
            "Check for Updates",
            WcButtonTone::Bronze,
            check_disabled,
            (!check_disabled).then_some(Message::CheckUpdatesClicked),
            [9, 17],
            12,
        ),
        wc_text_button(
            "Re-Scan",
            WcButtonTone::Iron,
            check_disabled,
            (!check_disabled).then_some(Message::ScanClicked),
            [9, 17],
            12,
        ),
        wc_text_button(
            "Install from URL",
            WcButtonTone::Brass,
            active.is_none(),
            active.is_some().then_some(Message::OpenInstallUrlModal),
            [9, 14],
            12,
        ),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let search_box = ornate::wrap_ornate(
        container(
            row![
                icons::icon(Icon::Search, 15.0, palette.text_muted),
                text_input(
                    "Search by addon name, author, or folder...",
                    &app.addon_search,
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
        .padding([2, 12]),
        OrnateKind::WoodBar,
        palette,
        Length::Fill,
    );

    let top_bar = row![search_box, actions]
        .spacing(10)
        .align_y(Vertical::Center);

    let mut filter_row = row![].spacing(6).align_y(Vertical::Center);
    for f in AddonFilter::ALL {
        let count = app.addons.iter().filter(|a| matches_filter(a, f)).count();
        let active_f = app.addon_filter == f;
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
                        if app.addon_view_mode == AddonViewMode::Cards {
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
                app.addon_view_mode == AddonViewMode::Cards,
            ))
            .on_press(Message::SetAddonViewMode(AddonViewMode::Cards)),
            button(
                row![
                    icons::icon(
                        Icon::List,
                        13.0,
                        if app.addon_view_mode == AddonViewMode::Rows {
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
                app.addon_view_mode == AddonViewMode::Rows,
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

    let mut root = column![top_bar, controls_row]
        .spacing(10)
        .height(Length::Fill);

    if !app.wow_running.is_empty() {
        let exe_list = app.wow_running.join(", ");
        root = root.push(
            container(
                row![
                    icons::icon(Icon::AlertTriangle, 16.0, theme::ACCENT_GOLD),
                    text(format!(
                        "World of Warcraft is currently running ({exe_list}). Addon installs and updates will require /reload or restarting WoW to take effect."
                    ))
                    .size(12)
                    .color(palette.text_primary)
                    .width(Length::Fill),
                ]
                .spacing(9)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(theme::badge_style(theme::ACCENT_GOLD)),
        );
    }

    if app.settings.curseforge_api_key.trim().is_empty()
        && app.settings.wago_api_key.trim().is_empty()
    {
        root = root.push(
            container(
                row![
                    text("GitHub, WoWInterface & TukUI/ElvUI work free with zero keys. Add an optional CurseForge or Wago key in Settings for more sources.")
                        .size(12)
                        .width(Length::Fill),
                    wc_text_button(
                        "Setup Guide",
                        WcButtonTone::Brass,
                        false,
                        Some(Message::OpenOnboarding),
                        [6, 12],
                        12,
                    ),
                    wc_text_button(
                        "Open Settings",
                        WcButtonTone::Blue,
                        false,
                        Some(Message::Navigate(Page::Settings)),
                        [6, 12],
                        12,
                    ),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding(10)
            .style(theme::banner_style(false)),
        );
    }

    let query_lower = app.addon_search.trim().to_ascii_lowercase();
    let filtered: Vec<&InstalledAddon> = app
        .addons
        .iter()
        .filter(|a| matches_filter(a, app.addon_filter))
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
        let scan_disabled = is_busy || active.is_none();
        ornate::wrap_ornate_sized(
            container(
                column![
                    text(if app.addons.is_empty() {
                        "No addons scanned yet for this installation."
                    } else {
                        "No addons match your current filter."
                    })
                    .size(15)
                    .color(palette.text_muted),
                    wc_text_button(
                        "Scan Now",
                        WcButtonTone::Blue,
                        scan_disabled,
                        (!scan_disabled).then_some(Message::ScanClicked),
                        [8, 14],
                        13,
                    ),
                ]
                .spacing(10)
                .align_x(Horizontal::Center),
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
        let mut list_col = column![].spacing(10).width(Length::Fill);
        match app.addon_view_mode {
            AddonViewMode::Cards => {
                for pair in filtered.chunks(2) {
                    let left = view_addon_card(app, pair[0], is_busy, palette);
                    let right: Element<'_, Message> = if let Some(second) = pair.get(1) {
                        view_addon_card(app, second, is_busy, palette)
                    } else {
                        space().width(Length::FillPortion(1)).into()
                    };
                    list_col = list_col.push(row![left, right].spacing(10).width(Length::Fill));
                }
            }
            AddonViewMode::Rows => {
                for addon in filtered {
                    list_col = list_col.push(view_addon_row(app, addon, is_busy, palette));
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
    app: &'a App,
    addon: &'a InstalledAddon,
    is_busy: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let folders = addon.folders();
    let transfer_stage = addon
        .external_id
        .as_deref()
        .and_then(|id| app.addon_transfers.get(&transfer_key(&addon.provider, id)));

    let has_update = addon.has_update();
    let is_manual_update = has_update && !addon.allow_distribution;
    let is_highlighted = has_update || transfer_stage.is_some();

    let icon = render_addon_icon_card(
        app,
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
                    .color(theme::TEXT_WHITE)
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
            action_btns = action_btns.push(wc_text_button(
                "Update",
                WcButtonTone::Blue,
                is_busy,
                (!is_busy).then(|| Message::UpdateAddon(Box::new(addon.clone()))),
                [7, 14],
                11,
            ));
        } else {
            action_btns = action_btns.push(wc_text_button(
                "Download",
                WcButtonTone::Blue,
                is_busy,
                (!is_busy).then(|| Message::StartManualUpdate(Box::new(addon.clone()))),
                [7, 14],
                11,
            ));
        }
    }

    action_btns = action_btns.push(ignore_action_button(addon, [7, 14], 11));

    if app.confirm_uninstall_id == Some(addon.id) {
        action_btns = action_btns
            .push(confirm_remove_button(
                "Confirm",
                is_busy,
                addon,
                [7, 14],
                11,
            ))
            .push(wc_text_button(
                "Cancel",
                WcButtonTone::Slate,
                false,
                Some(Message::CancelUninstall),
                [7, 14],
                11,
            ));
    } else {
        action_btns = action_btns.push(remove_action_button(addon.id, [7, 14], 11));
    }

    let is_cf_manual = addon.provider == "curseforge" && !addon.allow_distribution;
    let provider_btn = if addon.external_id.is_none() {
        wc_text_button(
            "Match / Link Provider",
            WcButtonTone::Brass,
            is_busy,
            (!is_busy).then(|| Message::OpenLinkModal(Box::new(addon.clone()))),
            [5, 10],
            10,
        )
    } else {
        wc_text_button(
            "Switch Provider",
            if is_cf_manual {
                WcButtonTone::Brass
            } else {
                WcButtonTone::Slate
            },
            is_busy,
            (!is_busy).then(|| Message::OpenSwitchProviderModal(Box::new(addon.clone()))),
            [5, 10],
            10,
        )
    };

    let mid_row = row![left_meta, space().width(Length::Fill), provider_btn]
        .spacing(8)
        .align_y(Vertical::Center);

    let bottom_row = row![space().width(Length::Fill), action_btns]
        .spacing(8)
        .align_y(Vertical::Center);

    let inner = container(
        column![top_row, space().height(Length::Fill), mid_row, bottom_row]
            .spacing(7)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding([12, 15]);
    let kind = if is_highlighted {
        OrnateKind::UpdateCard {
            is_manual: is_manual_update,
        }
    } else {
        OrnateKind::WoodCard
    };
    ornate::wrap_ornate_sized(
        inner,
        kind,
        palette,
        Length::FillPortion(1),
        Length::Fixed(168.0),
    )
}

fn view_addon_row<'a>(
    app: &'a App,
    addon: &'a InstalledAddon,
    is_busy: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let folders = addon.folders();
    let icon = render_addon_icon(
        app,
        addon.thumbnail_url.as_deref(),
        &addon.name,
        36.0,
        palette,
    );

    let mut meta_row = row![text(&addon.name).size(14).color(theme::TEXT_WHITE)]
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
        .and_then(|id| app.addon_transfers.get(&transfer_key(&addon.provider, id)));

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
            btns = btns.push(wc_text_button(
                "Update",
                WcButtonTone::Blue,
                is_busy,
                (!is_busy).then(|| Message::UpdateAddon(Box::new(addon.clone()))),
                [7, 14],
                11,
            ));
        } else {
            btns = btns.push(wc_text_button(
                "Download",
                WcButtonTone::Blue,
                is_busy,
                (!is_busy).then(|| Message::StartManualUpdate(Box::new(addon.clone()))),
                [7, 14],
                11,
            ));
        }
    }

    let is_cf_manual = addon.provider == "curseforge" && !addon.allow_distribution;
    if addon.external_id.is_none() {
        btns = btns.push(wc_text_button(
            "Match / Link",
            WcButtonTone::Brass,
            is_busy,
            (!is_busy).then(|| Message::OpenLinkModal(Box::new(addon.clone()))),
            [7, 11],
            11,
        ));
    } else {
        btns = btns.push(wc_text_button(
            "Switch Provider",
            if is_cf_manual {
                WcButtonTone::Brass
            } else {
                WcButtonTone::Slate
            },
            is_busy,
            (!is_busy).then(|| Message::OpenSwitchProviderModal(Box::new(addon.clone()))),
            [7, 11],
            11,
        ));
    }

    btns = btns.push(ignore_action_button(addon, [7, 14], 11));

    if app.confirm_uninstall_id == Some(addon.id) {
        btns = btns
            .push(confirm_remove_button(
                "Confirm",
                is_busy,
                addon,
                [7, 14],
                11,
            ))
            .push(wc_text_button(
                "Cancel",
                WcButtonTone::Slate,
                false,
                Some(Message::CancelUninstall),
                [7, 14],
                11,
            ));
    } else {
        btns = btns.push(remove_action_button(addon.id, [7, 14], 11));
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

    let inner = container(content_row).width(Length::Fill).padding([9, 12]);
    let kind = if is_highlighted {
        OrnateKind::UpdateCard {
            is_manual: is_manual_update,
        }
    } else {
        OrnateKind::WoodBar
    };
    ornate::wrap_ornate(inner, kind, palette, Length::Fill)
}
