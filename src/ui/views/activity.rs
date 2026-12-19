//! Activity Log view: action-type filters and chronological addon event history.

use iced::alignment::Vertical;
use iced::widget::{button, column, container, row, space, text};
use iced::{Element, Length};

use crate::db::AddonActivity;
use crate::ui::app::{App, Message};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::vertical_scrollable;

pub fn view(app: &App, palette: ThemePalette) -> Element<'_, Message> {
    let filters = ["all", "scan", "install", "update", "uninstall", "error"];
    let mut filter_row = row![].spacing(6);
    for f in filters {
        let active = app.activity_filter == f;
        filter_row = filter_row.push(
            button(text(f.to_ascii_uppercase()).size(11))
                .padding([5, 11])
                .style(theme::filter_pill_button(palette, active, false))
                .on_press(Message::ActivityFilterChanged(f.to_string())),
        );
    }

    let header = ornate::wrap_ornate(
        container(
            row![
                text("Activity Log").size(22).color(palette.text_primary),
                space().width(Length::Fill),
                filter_row,
            ]
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding(14),
        OrnateKind::WoodBar,
        palette,
        Length::Fill,
    );

    let filtered: Vec<&AddonActivity> = app
        .activities
        .iter()
        .filter(|a| app.activity_filter == "all" || a.action == app.activity_filter)
        .collect();

    let body: Element<'_, Message> = if filtered.is_empty() {
        ornate::wrap_ornate_sized(
            container(
                text("No activity recorded yet.")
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

            col = col.push(ornate::wrap_ornate(
                container(r).width(Length::Fill).padding(10),
                OrnateKind::WoodBar,
                palette,
                Length::Fill,
            ));
        }
        ornate::wrap_ornate_sized(
            container(vertical_scrollable(col, palette))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(10),
            OrnateKind::StonePanel,
            palette,
            Length::Fill,
            Length::Fill,
        )
    };

    column![header, body]
        .spacing(12)
        .height(Length::Fill)
        .into()
}
