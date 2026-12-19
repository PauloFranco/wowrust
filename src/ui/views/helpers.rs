//! Shared view widgets, status badges, progress indicators, and text formatting helpers.

use iced::alignment::Vertical;
use iced::widget::{button, column, container, image, progress_bar, row, scrollable, text};
use iced::{ContentFit, Element, Length};

use crate::db::{InstalledAddon, WowInstallation};
use crate::ops::AddonTransferStage;
use crate::providers::ProviderKind;
use crate::ui::app::{AddonFilter, App, Message};
use crate::ui::icons::{self, Icon};
use crate::ui::ornate;
use crate::ui::theme::{self, ThemePalette};
use crate::ui::warcraft_assets::WcButtonTone;

pub fn render_addon_icon<'a>(
    app: &'a App,
    url: Option<&str>,
    name: &str,
    size: f32,
    palette: ThemePalette,
) -> Element<'a, Message> {
    if let Some(u) = url
        && let Some(handle) = app.image_handles.get(u.trim())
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

pub fn render_addon_icon_card<'a>(
    app: &'a App,
    url: Option<&str>,
    name: &str,
    size: f32,
    highlighted: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    if let Some(u) = url
        && let Some(handle) = app.image_handles.get(u.trim())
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

pub fn wc_hero_button<'a>(
    label: impl Into<String>,
    tone: WcButtonTone,
    disabled: bool,
    on_press: Option<Message>,
    padding: [u16; 2],
    text_size: u32,
) -> Element<'a, Message> {
    ornate::wc_button(
        text(label.into())
            .size(text_size)
            .wrapping(text::Wrapping::None),
        tone,
        disabled,
        true,
        padding,
        on_press,
    )
}

pub fn wc_text_button<'a>(
    label: impl Into<String>,
    tone: WcButtonTone,
    disabled: bool,
    on_press: Option<Message>,
    padding: [u16; 2],
    text_size: u32,
) -> Element<'a, Message> {
    ornate::wc_button(
        text(label.into())
            .size(text_size)
            .wrapping(text::Wrapping::None),
        tone,
        disabled,
        false,
        padding,
        on_press,
    )
}

pub fn provider_badge_color(pkind: ProviderKind, _palette: ThemePalette) -> iced::Color {
    match pkind {
        ProviderKind::CurseForge => theme::ACCENT_CRIMSON,
        ProviderKind::Wago => theme::ACCENT_GOLD,
        ProviderKind::WoWInterface => theme::ACCENT_AZURE,
        ProviderKind::GitHub => theme::ACCENT_EMERALD,
        ProviderKind::TukUi => iced::Color::from_rgb8(0x14, 0xB8, 0xA6),
    }
}

pub fn ignore_action_button<'a>(
    addon: &InstalledAddon,
    padding: [u16; 2],
    text_size: u32,
) -> Element<'a, Message> {
    let label = if addon.is_ignored {
        "Unignore"
    } else {
        "Ignore"
    };
    wc_text_button(
        label,
        WcButtonTone::Slate,
        false,
        Some(Message::ToggleIgnoreAddon(Box::new(addon.clone()))),
        padding,
        text_size,
    )
}

pub fn remove_action_button<'a>(
    addon_id: i64,
    padding: [u16; 2],
    text_size: u32,
) -> Element<'a, Message> {
    wc_text_button(
        "Remove",
        WcButtonTone::Crimson,
        false,
        Some(Message::RequestUninstall(addon_id)),
        padding,
        text_size,
    )
}

pub fn confirm_remove_button<'a>(
    label: &'a str,
    is_busy: bool,
    addon: &InstalledAddon,
    padding: [u16; 2],
    text_size: u32,
) -> Element<'a, Message> {
    wc_text_button(
        label,
        WcButtonTone::Crimson,
        is_busy,
        (!is_busy).then(|| Message::ConfirmUninstall(Box::new(addon.clone()))),
        padding,
        text_size,
    )
}

pub fn render_status_badge<'a>(
    addon: &'a InstalledAddon,
    transfer_stage: Option<&AddonTransferStage>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let (status_label, status_color, badge_icon, warm_glow) =
        addon_status_appearance(addon, transfer_stage, palette);
    let inner = row![
        icons::icon(badge_icon, 12.0, theme::badge_text_color(status_color)),
        text(status_label).size(11).wrapping(text::Wrapping::None),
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
            .style(theme::manual_update_badge_button(status_color))
            .on_press(Message::StartManualUpdate(Box::new(addon.clone())))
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

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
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

pub fn format_client_label(inst: &WowInstallation) -> String {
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

pub fn shorten_path(path: &str, max_chars: usize) -> String {
    let total = path.chars().count();
    if total <= max_chars {
        return path.to_string();
    }
    let tail: String = path.chars().skip(total - (max_chars - 3)).collect();
    format!("...{tail}")
}

pub fn transfer_key(provider: &str, external_id: &str) -> String {
    format!(
        "{}:{}",
        ProviderKind::from_str_lossy(provider).as_str(),
        external_id
    )
}

pub fn vertical_scrollable<'a>(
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

pub fn render_transfer_progress<'a>(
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

pub fn render_transfer_progress_with_cancel<'a>(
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
            wc_text_button(
                "Cancel",
                WcButtonTone::Slate,
                false,
                Some(Message::CancelManualTransfer(cancel_key)),
                [4, 7],
                10,
            ),
        ]
        .spacing(4)
        .align_y(Vertical::Center)
        .into();
    }
    render_transfer_progress(stage, width, palette)
}

pub fn matches_filter(addon: &InstalledAddon, filter: AddonFilter) -> bool {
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
        assert_eq!(
            truncate_chars("Details! Damage Meter", 30),
            "Details! Damage Meter"
        );
        assert_eq!(
            truncate_chars("MapWise – Quest Routing, World Maps, Terrain Maps", 20),
            "MapWise – Quest Rou…"
        );
    }
}
