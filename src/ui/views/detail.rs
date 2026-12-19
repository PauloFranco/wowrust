//! Addon Detail view: header, Description / Changelog / Previews tabs, and install/update/remove footer.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, checkbox, column, container, image, row, scrollable, space, text};
use iced::{ContentFit, Element, Length};

use crate::ops::AddonDetailData;
use crate::providers::ProviderKind;
use crate::ui::app::{App, DetailTab, Message};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::{
    confirm_remove_button, format_downloads_words, remove_action_button, render_addon_icon,
    render_transfer_progress_with_cancel, transfer_key, vertical_scrollable, wc_text_button,
};
use crate::ui::warcraft_assets::WcButtonTone;

pub fn view<'a>(
    app: &'a App,
    detail: &'a AddonDetailData,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let is_busy = app.busy_text.is_some();
    let icon = render_addon_icon(
        app,
        detail.thumbnail_url.as_deref(),
        &detail.name,
        48.0,
        palette,
    );

    let subtitle = match (detail.author.as_deref(), detail.version_label.as_deref()) {
        (Some(a), Some(v)) if !a.is_empty() => format!("By {a}  •  {v}"),
        (Some(a), _) if !a.is_empty() => format!("By {a}"),
        (_, Some(v)) => v.to_string(),
        _ => "Local Addon".to_string(),
    };

    let title_meta = column![
        row![
            text(&detail.name).size(20).color(theme::TEXT_WHITE),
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
        wc_text_button(
            "Close",
            WcButtonTone::Iron,
            false,
            Some(Message::CloseAddonDetail),
            [7, 14],
            13,
        ),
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
                app.detail_tab == DetailTab::Description,
            ))
            .on_press(Message::SelectDetailTab(DetailTab::Description)),
        button(text("Changelog").size(13))
            .width(Length::Fill)
            .padding([9, 12])
            .style(theme::tab_button(
                palette,
                app.detail_tab == DetailTab::Changelog,
            ))
            .on_press(Message::SelectDetailTab(DetailTab::Changelog)),
        button(text(preview_label).size(13))
            .width(Length::Fill)
            .padding([9, 12])
            .style(theme::tab_button(
                palette,
                app.detail_tab == DetailTab::Previews,
            ))
            .on_press(Message::SelectDetailTab(DetailTab::Previews)),
    ]
    .spacing(8);

    let tab_body: Element<'_, Message> = match app.detail_tab {
        DetailTab::Description => view_description_tab(app, detail, palette),
        DetailTab::Changelog => view_changelog_tab(app, detail, palette),
        DetailTab::Previews => view_previews_tab(app, detail, palette),
    };

    let mut footer_left = row![].spacing(8).align_y(Vertical::Center);
    if let Some(ref installed) = detail.installed_addon {
        if app.confirm_uninstall_id == Some(installed.id) {
            footer_left = footer_left
                .push(confirm_remove_button(
                    "Confirm Remove",
                    is_busy,
                    installed,
                    [7, 12],
                    12,
                ))
                .push(wc_text_button(
                    "Cancel",
                    WcButtonTone::Slate,
                    false,
                    Some(Message::CancelUninstall),
                    [7, 12],
                    12,
                ));
        } else {
            footer_left = footer_left.push(remove_action_button(installed.id, [7, 14], 12));
        }

        let is_cf_manual = installed.provider == "curseforge" && !installed.allow_distribution;
        if installed.external_id.is_none() {
            footer_left = footer_left.push(wc_text_button(
                "Match / Link Provider",
                WcButtonTone::Brass,
                is_busy,
                (!is_busy).then(|| Message::OpenLinkModal(Box::new(installed.clone()))),
                [7, 14],
                12,
            ));
        } else {
            footer_left = footer_left.push(wc_text_button(
                "Switch Provider",
                if is_cf_manual {
                    WcButtonTone::Brass
                } else {
                    WcButtonTone::Slate
                },
                is_busy,
                (!is_busy).then(|| Message::OpenSwitchProviderModal(Box::new(installed.clone()))),
                [7, 14],
                12,
            ));
        }
    }

    let mut footer_right = row![].spacing(8).align_y(Vertical::Center);
    if let Some(ref url) = detail.website_url {
        let view_label = format!(
            "View on {}",
            ProviderKind::from_str_lossy(&detail.provider).label()
        );
        footer_right = footer_right.push(wc_text_button(
            view_label,
            WcButtonTone::Brass,
            false,
            Some(Message::OpenExternalUrl(url.clone())),
            [7, 14],
            12,
        ));
    }

    let transfer_key_opt = detail
        .external_id
        .as_deref()
        .map(|id| transfer_key(&detail.provider, id));
    let transfer_stage = transfer_key_opt
        .as_deref()
        .and_then(|k| app.addon_transfers.get(k));

    if let Some(ref installed) = detail.installed_addon {
        if let Some(stage) = transfer_stage {
            footer_right = footer_right.push(render_transfer_progress_with_cancel(
                stage,
                transfer_key_opt.as_deref(),
                220.0,
                palette,
            ));
        } else if installed.status == "update_available" && installed.allow_distribution {
            footer_right = footer_right.push(wc_text_button(
                "Update Now",
                WcButtonTone::Blue,
                is_busy,
                (!is_busy).then(|| Message::UpdateAddon(Box::new(installed.clone()))),
                [8, 14],
                12,
            ));
        } else if installed.status == "update_available" {
            footer_right = footer_right.push(wc_text_button(
                "Download Update",
                WcButtonTone::Blue,
                is_busy,
                (!is_busy).then(|| Message::StartManualUpdate(Box::new(installed.clone()))),
                [8, 14],
                12,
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
        let already = app.addons.iter().any(|a| {
            a.provider == detail.provider && a.external_id.as_deref() == Some(ext_id.as_str())
        });
        let install_disabled = is_busy || app.active_installation_id.is_none();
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
            footer_right = footer_right.push(wc_text_button(
                "Install",
                WcButtonTone::Blue,
                install_disabled,
                (!install_disabled)
                    .then(|| Message::InstallFromDetail(prov_clone.clone(), ext_clone.clone())),
                [8, 16],
                12,
            ));
        } else {
            let prov_clone = detail.provider.clone();
            let ext_clone = ext_id.clone();
            footer_right = footer_right.push(wc_text_button(
                "Download",
                WcButtonTone::Blue,
                install_disabled,
                (!install_disabled).then(|| {
                    Message::StartManualRemoteInstall(prov_clone.clone(), ext_clone.clone())
                }),
                [8, 16],
                12,
            ));
        }
    }

    let footer =
        row![footer_left, space().width(Length::Fill), footer_right].align_y(Vertical::Center);

    ornate::wrap_ornate_sized(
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
        .padding(16),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
        Length::Fill,
    )
}

fn view_description_tab<'a>(
    app: &'a App,
    detail: &'a AddonDetailData,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let mut col = column![].spacing(12).width(Length::Fill);

    let desc_text = detail
        .description
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| detail.summary.as_deref().filter(|s| !s.trim().is_empty()))
        .unwrap_or(if app.detail_loading {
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

        if addon.provider == "curseforge" && !addon.allow_distribution {
            col = col.push(
                container(
                    row![
                        text(
                            "This CurseForge addon requires Manual Download. Switch it to GitHub Releases, WoWInterface, or TukUI/ElvUI for one-click updates."
                        )
                        .size(12)
                        .color(palette.text_primary)
                        .width(Length::Fill),
                        wc_text_button(
                            "Switch Provider",
                            WcButtonTone::Brass,
                            app.busy_text.is_some(),
                            app.busy_text
                                .is_none()
                                .then(|| Message::OpenSwitchProviderModal(Box::new(addon.clone()))),
                            [6, 12],
                            11,
                        ),
                    ]
                    .spacing(10)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([10, 12])
                .style(theme::badge_style(theme::ACCENT_GOLD)),
            );
        }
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

fn view_changelog_tab<'a>(
    app: &'a App,
    detail: &'a AddonDetailData,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let text_str = detail
        .changelog
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(if app.detail_loading {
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

fn view_previews_tab<'a>(
    app: &'a App,
    detail: &'a AddonDetailData,
    palette: ThemePalette,
) -> Element<'a, Message> {
    if detail.screenshots.is_empty() {
        return container(
            text(if app.detail_loading {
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
    let active_idx = app.selected_screenshot_idx.min(count - 1);
    let active_sc = &detail.screenshots[active_idx];

    let mut thumb_strip = row![].spacing(10).width(Length::Fill);
    for (idx, sc) in detail.screenshots.iter().enumerate() {
        let thumb_src = sc.thumbnail_url.as_deref().unwrap_or(&sc.url);
        let inner: Element<'_, Message> = if let Some(handle) = app
            .image_handles
            .get(thumb_src)
            .or_else(|| app.image_handles.get(&sc.url))
        {
            image(handle.clone())
                .width(Length::Fill)
                .height(145)
                .content_fit(ContentFit::Contain)
                .into()
        } else {
            container(
                text("Loading preview...")
                    .size(12)
                    .color(palette.text_muted),
            )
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
        app.image_handles.get(&active_sc.url).or_else(|| {
            active_sc
                .thumbnail_url
                .as_deref()
                .and_then(|u| app.image_handles.get(u))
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
        wc_text_button(
            "< Prev",
            WcButtonTone::Iron,
            active_idx == 0,
            (active_idx > 0).then(|| Message::SelectScreenshot(active_idx - 1)),
            [5, 10],
            12,
        ),
        wc_text_button(
            "Next >",
            WcButtonTone::Iron,
            active_idx + 1 >= count,
            (active_idx + 1 < count).then(|| Message::SelectScreenshot(active_idx + 1)),
            [5, 10],
            12,
        ),
        text(caption)
            .size(12)
            .color(palette.text_muted)
            .width(Length::Fill),
        wc_text_button(
            "Open Full Image",
            WcButtonTone::Brass,
            false,
            Some(Message::OpenExternalUrl(active_sc.url.clone())),
            [5, 12],
            12,
        ),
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
