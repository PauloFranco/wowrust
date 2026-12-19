//! Sidebar navigation, brand plaque, game client switcher, provider statuses, and AddOns folder card.

use iced::alignment::Vertical;
use iced::widget::{button, column, container, image, progress_bar, row, space, text};
use iced::{Element, Length};

use crate::ui::app::{App, AppUpdateState, Message, Page};
use crate::ui::icons::{self, Icon};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::{format_client_label, shorten_path, wc_text_button};
use crate::ui::warcraft_assets::WcButtonTone;

pub fn view(app: &App, palette: ThemePalette) -> Element<'_, Message> {
    let has_cf = !app.settings.curseforge_api_key.trim().is_empty();
    let has_wago = !app.settings.wago_api_key.trim().is_empty();
    let total_count = app.addons.len();
    let updates_count = app.addons.iter().filter(|a| a.has_update()).count();

    let brand = ornate::wrap_ornate(
        container(
            row![
                image(app.logo_handle.clone()).width(36).height(36),
                column![
                    text("WowRust").size(19).color(palette.text_primary),
                    text(concat!("v", env!("CARGO_PKG_VERSION")))
                        .size(11)
                        .color(palette.trim),
                ]
                .spacing(1),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([10, 12]),
        OrnateKind::BrandPlaque,
        palette,
        Length::Fill,
    );

    let my_addons_label = if total_count > 0 {
        format!("My Addons ({total_count})")
    } else {
        "My Addons".to_string()
    };

    let my_addons_btn: Element<'_, Message> = {
        let active = app.page == Page::MyAddons && app.selected_detail.is_none();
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
        nav_btn(app, "Explore Addons", Icon::Compass, Page::Browse, palette),
        nav_btn(app, "Activity Log", Icon::History, Page::Activity, palette),
        nav_btn(app, "Settings", Icon::Settings, Page::Settings, palette),
    ]
    .spacing(5);

    let mut clients_col =
        column![text("GAME CLIENTS").size(11).color(palette.text_muted)].spacing(5);

    if app.installations.is_empty() {
        clients_col = clients_col.push(
            text("No WoW client detected")
                .size(12)
                .color(palette.text_muted),
        );
    } else {
        for inst in &app.installations {
            let is_active = app.active_installation().is_some_and(|a| a.id == inst.id);
            let icon_handle = app.client_icon_handle(inst);
            let label = format_client_label(inst);
            let inst_clone = inst.clone();
            let mut client_row = row![
                image(icon_handle).width(22).height(22),
                text(label).size(12).width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Vertical::Center);
            if is_active {
                client_row =
                    client_row.push(icons::icon(Icon::Sparkle, 14.0, palette.accent_bright));
            }
            let client_elem: Element<'_, Message> = if is_active {
                let client_btn = button(client_row)
                    .width(Length::Fill)
                    .padding([8, 10])
                    .style(theme::nav_button(palette, true))
                    .on_press(Message::SelectInstallation(Box::new(inst_clone)));
                ornate::wrap_ornate(client_btn, OrnateKind::ActiveClient, palette, Length::Fill)
            } else {
                button(client_row)
                    .width(Length::Fill)
                    .padding([8, 10])
                    .style(theme::client_button(palette, false))
                    .on_press(Message::SelectInstallation(Box::new(inst_clone)))
                    .into()
            };
            clients_col = clients_col.push(client_elem);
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

    let folder_path = app
        .active_installation()
        .map(|i| shorten_path(&i.addons_path, 26))
        .unwrap_or_else(|| "No installation selected".to_string());

    let open_disabled = app.active_installation().is_none();
    let folder_card = ornate::wrap_ornate(
        container(
            row![
                column![
                    text("WoW AddOns Folder:")
                        .size(10)
                        .color(palette.text_muted),
                    text(folder_path).size(11).color(palette.text_primary),
                ]
                .spacing(2)
                .width(Length::Fill),
                wc_text_button(
                    "Open",
                    WcButtonTone::Brass,
                    open_disabled,
                    (!open_disabled).then_some(Message::OpenActiveAddonsFolder),
                    [6, 14],
                    11,
                ),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([8, 10]),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

    let mut sidebar_items = column![brand].spacing(8).height(Length::Fill);

    if app.offline.is_offline {
        let offline_banner = container(
            column![
                row![
                    icons::icon(Icon::AlertTriangle, 14.0, theme::ACCENT_GOLD),
                    text("Offline Mode").size(12).color(theme::ACCENT_GOLD),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
                text(app.offline.banner_text())
                    .size(10)
                    .color(palette.text_muted),
                wc_text_button(
                    "Retry Connection",
                    WcButtonTone::Bronze,
                    app.busy_text.is_some(),
                    app.busy_text
                        .is_none()
                        .then_some(Message::RetryOfflineConnection),
                    [5, 8],
                    11,
                ),
            ]
            .spacing(6),
        )
        .width(Length::Fill)
        .padding([8, 10])
        .style(theme::banner_style(false));
        sidebar_items = sidebar_items.push(offline_banner);
    }

    match &app.app_update_state {
        AppUpdateState::Ready(pending) => {
            let hero_tone = WcButtonTone::Blue;
            let badge_btn = ornate::wc_button(
                row![
                    icons::icon(Icon::Download, 14.0, hero_tone.text_color()),
                    column![
                        text(format!("WowRust v{} ready", pending.version))
                            .size(11)
                            .wrapping(text::Wrapping::None),
                        text("Click to restart & update")
                            .size(10)
                            .color(palette.trim)
                            .wrapping(text::Wrapping::None),
                    ]
                    .spacing(1),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                hero_tone,
                false,
                true,
                [7, 10],
                Some(Message::RestartToApplyAppUpdate),
            );
            sidebar_items = sidebar_items.push(container(badge_btn).width(Length::Fill));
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
                    text(format!("Downloading v{version}..."))
                        .size(11)
                        .color(palette.trim),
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
        OrnateKind::WarcraftSidebar,
        palette,
        Length::Fixed(252.0),
        Length::Fill,
    )
}

fn nav_btn<'a>(
    app: &App,
    label: &'a str,
    icon_kind: Icon,
    target: Page,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let active = app.page == target && app.selected_detail.is_none();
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
        text(name)
            .size(12)
            .color(palette.text_primary)
            .width(Length::Fill),
        container(text(status_str).size(10))
            .padding([2, 7])
            .style(theme::badge_style(status_col)),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .into()
}
