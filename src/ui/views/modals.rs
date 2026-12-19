//! Warcraft-styled modals for Match/Link Provider, Switch Provider, and Install from URL.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, row, space, text, text_input};
use iced::{Color, Element, Length};

use crate::db::InstalledAddon;
use crate::ops::matching::CURSEFORGE_CONSOLE_URL;
use crate::providers::url_parser::parse_addon_url;
use crate::providers::{ProviderKind, RemoteAddon};
use crate::ui::app::{App, Message};
use crate::ui::icons::{self, Icon};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::{
    format_downloads_words, provider_badge_color, render_addon_icon, truncate_chars,
    vertical_scrollable, wc_hero_button, wc_text_button,
};
use crate::ui::warcraft_assets::WcButtonTone;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkProviderFilter {
    All,
    TukUi,
    WoWInterface,
    CurseForge,
    GitHub,
}

impl LinkProviderFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::TukUi,
        Self::WoWInterface,
        Self::CurseForge,
        Self::GitHub,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All Free & Configured",
            Self::TukUi => "TukUI / ElvUI",
            Self::WoWInterface => "WoWInterface",
            Self::CurseForge => "CurseForge",
            Self::GitHub => "GitHub",
        }
    }

    pub fn to_provider_kind(self) -> Option<ProviderKind> {
        match self {
            Self::All => None,
            Self::TukUi => Some(ProviderKind::TukUi),
            Self::WoWInterface => Some(ProviderKind::WoWInterface),
            Self::CurseForge => Some(ProviderKind::CurseForge),
            Self::GitHub => Some(ProviderKind::GitHub),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LinkModalState {
    pub addon: InstalledAddon,
    pub is_switch: bool,
    pub query: String,
    pub provider_filter: LinkProviderFilter,
    pub url_input: String,
    pub candidates: Vec<RemoteAddon>,
    pub loading: bool,
    pub submitting: bool,
    pub searched: bool,
    pub error: Option<String>,
}

impl LinkModalState {
    pub fn new(addon: InstalledAddon, is_switch: bool) -> Self {
        let query = addon.name.clone();
        Self {
            addon,
            is_switch,
            query,
            provider_filter: LinkProviderFilter::All,
            url_input: String::new(),
            candidates: Vec::new(),
            loading: false,
            submitting: false,
            searched: false,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct InstallUrlModalState {
    pub url_input: String,
    pub error: Option<String>,
    pub submitting: bool,
}

pub fn modal_backdrop<'a>(dialog: Element<'a, Message>, max_width: f32) -> Element<'a, Message> {
    let centered = container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .max_width(max_width);

    container(centered)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(28)
        .style(theme::solid_bg_box(Color::from_rgba(
            0.02, 0.01, 0.04, 0.80,
        )))
        .into()
}

pub fn render_url_preview<'a>(
    input: &str,
    has_cf_key: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return text("Paste a URL from GitHub, WoWInterface, TukUI/ElvUI, or CurseForge.")
            .size(11)
            .color(palette.text_muted)
            .into();
    }

    match parse_addon_url(trimmed) {
        Ok(parsed) => {
            let pcolor = provider_badge_color(parsed.provider, palette);
            let mut row_el = row![
                container(
                    row![
                        icons::icon(Icon::CheckCircle, 12.0, theme::badge_text_color(pcolor)),
                        text(parsed.display_label).size(11),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([3, 9])
                .style(theme::status_badge_style(pcolor, true)),
            ]
            .spacing(8)
            .align_y(Vertical::Center);

            if parsed.provider == ProviderKind::CurseForge && !has_cf_key {
                row_el = row_el.push(
                    container(
                        row![
                            icons::icon(
                                Icon::AlertTriangle,
                                12.0,
                                theme::badge_text_color(theme::ACCENT_GOLD),
                            ),
                            text("BYOK key needed").size(11),
                        ]
                        .spacing(4)
                        .align_y(Vertical::Center),
                    )
                    .padding([3, 8])
                    .style(theme::badge_style(theme::ACCENT_GOLD)),
                );
            } else if parsed.provider != ProviderKind::CurseForge {
                row_el = row_el.push(
                    text("Free • No API key needed")
                        .size(11)
                        .color(theme::ACCENT_EMERALD),
                );
            }

            row_el.into()
        }
        Err(msg) => row![
            icons::icon(Icon::AlertTriangle, 12.0, theme::ACCENT_CRIMSON),
            text(msg).size(11).color(theme::ACCENT_CRIMSON),
        ]
        .spacing(6)
        .align_y(Vertical::Center)
        .into(),
    }
}

pub fn view_link_modal<'a>(
    app: &'a App,
    state: &'a LinkModalState,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let has_cf_key = !app.settings.curseforge_api_key.trim().is_empty();
    let title = if state.is_switch {
        "Switch Provider"
    } else {
        "Match / Link Provider"
    };
    let current_info = if state.addon.external_id.is_some() {
        format!(
            "Folder: {}  •  Currently linked to {} (#{})",
            state.addon.primary_folder,
            ProviderKind::from_str_lossy(&state.addon.provider).label(),
            state.addon.external_id.as_deref().unwrap_or("-")
        )
    } else {
        format!(
            "Folder: {}  •  Currently unmatched",
            state.addon.primary_folder
        )
    };

    let header = row![
        column![
            text(format!("{title}: {}", state.addon.name))
                .size(20)
                .color(theme::TEXT_WHITE),
            text(current_info).size(12).color(palette.text_muted),
        ]
        .spacing(3)
        .width(Length::Fill),
        wc_text_button(
            "Close",
            WcButtonTone::Iron,
            state.submitting,
            (!state.submitting).then_some(Message::CloseLinkModal),
            [6, 12],
            12,
        ),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let mut body = column![header].spacing(12).width(Length::Fill);

    if state.is_switch && state.addon.provider == "curseforge" && !state.addon.allow_distribution {
        body = body.push(
            container(
                row![
                    icons::icon(Icon::AlertTriangle, 16.0, theme::ACCENT_GOLD),
                    text(
                        "This CurseForge addon restricts third-party downloads (Manual Download). Switch it to its free GitHub Releases repo, WoWInterface page, or TukUI/ElvUI package to enable one-click automatic updates."
                    )
                    .size(12)
                    .color(palette.text_primary)
                    .width(Length::Fill),
                ]
                .spacing(9)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([9, 12])
            .style(theme::badge_style(theme::ACCENT_GOLD)),
        );
    }

    if let Some(ref err) = state.error {
        body = body.push(
            container(text(err).size(12).color(palette.text_primary))
                .width(Length::Fill)
                .padding([8, 12])
                .style(theme::banner_style(true)),
        );
    }

    // Direct URL section
    let parsed_url_ok = parse_addon_url(&state.url_input).is_ok();
    let link_url_btn_label = if state.is_switch {
        "Switch to URL"
    } else {
        "Link URL"
    };
    let url_disabled = state.submitting || !parsed_url_ok;
    let direct_url_box = container(
        column![
            text("Paste Direct Addon URL").size(13).color(palette.trim),
            row![
                text_input(
                    "https://github.com/owner/repo, WoWInterface, TukUI, or CurseForge URL...",
                    &state.url_input,
                )
                .on_input(Message::LinkModalUrlChanged)
                .on_submit(Message::SubmitLinkModalUrl)
                .padding(8)
                .width(Length::Fill)
                .style(theme::dark_input(palette)),
                wc_text_button(
                    link_url_btn_label,
                    WcButtonTone::Blue,
                    url_disabled,
                    (!url_disabled).then_some(Message::SubmitLinkModalUrl),
                    [8, 14],
                    12,
                ),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
            render_url_preview(&state.url_input, has_cf_key, palette),
        ]
        .spacing(7),
    )
    .width(Length::Fill)
    .padding(12)
    .style(theme::elevated_box(palette));
    body = body.push(direct_url_box);

    // Search section
    let mut filter_pills = row![].spacing(6).align_y(Vertical::Center);
    for filter in LinkProviderFilter::ALL {
        let active = state.provider_filter == filter;
        filter_pills = filter_pills.push(
            button(text(filter.label()).size(11))
                .padding([5, 10])
                .style(theme::filter_pill_button(palette, active, false))
                .on_press(Message::LinkModalFilterChanged(filter)),
        );
    }

    let search_disabled = state.loading || state.submitting || state.query.trim().is_empty();
    let search_section_header = column![
        text("Or Search Providers").size(13).color(palette.trim),
        row![
            text_input(
                "Search by addon name (or GitHub owner/repo)...",
                &state.query,
            )
            .on_input(Message::LinkModalQueryChanged)
            .on_submit(Message::SearchLinkCandidates)
            .padding(8)
            .width(Length::Fill)
            .style(theme::dark_input(palette)),
            wc_text_button(
                if state.loading {
                    "Searching..."
                } else {
                    "Search"
                },
                WcButtonTone::Bronze,
                search_disabled,
                (!search_disabled).then_some(Message::SearchLinkCandidates),
                [8, 16],
                12,
            ),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        filter_pills,
    ]
    .spacing(8);

    let candidates_elem: Element<'_, Message> = if state.loading {
        container(
            text("Searching free and configured providers...")
                .size(13)
                .color(palette.text_muted),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else if state.provider_filter == LinkProviderFilter::CurseForge && !has_cf_key {
        container(
            column![
                text("CurseForge API key not configured (optional BYOK).")
                    .size(13)
                    .color(palette.text_primary),
                text(
                    "Get a free personal key at console.curseforge.com — or switch to TukUI/ElvUI, WoWInterface, or GitHub for free zero-key matching."
                )
                .size(12)
                .color(palette.text_muted),
                wc_text_button(
                    "Open console.curseforge.com",
                    WcButtonTone::Brass,
                    false,
                    Some(Message::OpenExternalUrl(CURSEFORGE_CONSOLE_URL.to_string())),
                    [6, 12],
                    12,
                ),
            ]
            .spacing(8)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else if state.candidates.is_empty() {
        container(
            text(if state.searched {
                "No matching candidates found. Try a shorter search term, switch provider filter, or paste a direct URL above."
            } else {
                "Click Search to look up matching addons across TukUI/ElvUI, WoWInterface, and configured providers."
            })
            .size(13)
            .color(palette.text_muted),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        let mut list = column![].spacing(6).width(Length::Fill);
        let btn_label = if state.is_switch { "Switch" } else { "Link" };
        for cand in &state.candidates {
            let pkind = ProviderKind::from_str_lossy(&cand.provider);
            let pcolor = provider_badge_color(pkind, palette);
            let ver = cand
                .latest_files
                .first()
                .map(|f| f.display_name.as_str())
                .unwrap_or("-");
            let dl_str = cand
                .download_count
                .map(format_downloads_words)
                .unwrap_or_else(|| "-".to_string());
            let author_str = cand.author.as_deref().unwrap_or("Unknown");
            let is_current = state.addon.external_id.as_deref() == Some(cand.external_id.as_str())
                && state.addon.provider == cand.provider;

            let action: Element<'_, Message> = if is_current {
                container(text("Current").size(11))
                    .padding([5, 10])
                    .style(theme::badge_style(theme::ACCENT_EMERALD))
                    .into()
            } else {
                wc_text_button(
                    btn_label,
                    WcButtonTone::Blue,
                    state.submitting,
                    (!state.submitting).then(|| {
                        Message::SelectLinkCandidate(
                            cand.provider.clone(),
                            cand.external_id.clone(),
                        )
                    }),
                    [6, 14],
                    12,
                )
            };

            let mut badges = row![
                container(text(pkind.label()).size(10))
                    .padding([2, 6])
                    .style(theme::badge_style(pcolor)),
            ]
            .spacing(6)
            .align_y(Vertical::Center);
            if !cand.allow_distribution {
                badges = badges.push(
                    container(text("Manual Download").size(10))
                        .padding([2, 6])
                        .style(theme::badge_style(theme::ACCENT_GOLD)),
                );
            }

            let row_card = container(
                row![
                    render_addon_icon(
                        app,
                        cand.thumbnail_url.as_deref(),
                        &cand.name,
                        34.0,
                        palette,
                    ),
                    column![
                        row![
                            text(truncate_chars(&cand.name, 42))
                                .size(13)
                                .color(theme::TEXT_WHITE),
                            badges,
                        ]
                        .spacing(8)
                        .align_y(Vertical::Center),
                        text(format!(
                            "by {author_str}  •  Latest: {ver}  •  {dl_str} downloads"
                        ))
                        .size(11)
                        .color(palette.text_muted),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                    action,
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([8, 10])
            .style(theme::card_box(palette));

            list = list.push(row_card);
        }
        vertical_scrollable(list, palette).into()
    };

    let search_box = container(
        column![
            search_section_header,
            container(candidates_elem)
                .width(Length::Fill)
                .height(Length::Fixed(240.0)),
        ]
        .spacing(10),
    )
    .width(Length::Fill)
    .padding(12)
    .style(theme::elevated_box(palette));

    body = body.push(search_box);

    let dialog = ornate::wrap_ornate(
        container(body).width(Length::Fill).padding(18),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

    modal_backdrop(dialog, 820.0)
}

pub fn view_install_url_modal<'a>(
    app: &'a App,
    state: &'a InstallUrlModalState,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let has_cf_key = !app.settings.curseforge_api_key.trim().is_empty();
    let parsed = parse_addon_url(&state.url_input);
    let parsed_cf_without_key = matches!(
        &parsed,
        Ok(p) if p.provider == ProviderKind::CurseForge && !has_cf_key
    );
    let can_install = !state.submitting
        && app.active_installation_id.is_some()
        && parsed.is_ok()
        && !parsed_cf_without_key;

    let header =
        row![
            column![
            text("Install Addon from URL")
                .size(20)
                .color(theme::TEXT_WHITE),
            text("Install directly from GitHub Releases, WoWInterface, TukUI/ElvUI, or CurseForge.")
                .size(12)
                .color(palette.text_muted),
        ]
            .spacing(3)
            .width(Length::Fill),
            wc_text_button(
                "Close",
                WcButtonTone::Iron,
                state.submitting,
                (!state.submitting).then_some(Message::CloseInstallUrlModal),
                [6, 12],
                12,
            ),
        ]
        .spacing(12)
        .align_y(Vertical::Center);

    let mut body = column![header].spacing(12).width(Length::Fill);

    if let Some(ref err) = state.error {
        body = body.push(
            container(text(err).size(12).color(palette.text_primary))
                .width(Length::Fill)
                .padding([8, 12])
                .style(theme::banner_style(true)),
        );
    }

    let input_box = container(
        column![
            text("Addon URL").size(13).color(palette.trim),
            text_input("https://github.com/owner/repo", &state.url_input,)
                .on_input(Message::InstallUrlModalChanged)
                .on_submit(Message::SubmitInstallUrlModal)
                .padding(10)
                .width(Length::Fill)
                .style(theme::dark_input(palette)),
            render_url_preview(&state.url_input, has_cf_key, palette),
        ]
        .spacing(8),
    )
    .width(Length::Fill)
    .padding(12)
    .style(theme::elevated_box(palette));
    body = body.push(input_box);

    if parsed_cf_without_key {
        body = body.push(
            container(
                row![
                    icons::icon(Icon::AlertTriangle, 15.0, theme::ACCENT_GOLD),
                    text(
                        "CurseForge URLs use your own free CurseForge API key (BYOK). Add one in Settings to install from CurseForge."
                    )
                    .size(12)
                    .color(palette.text_primary)
                    .width(Length::Fill),
                    wc_text_button(
                        "Get Free Key",
                        WcButtonTone::Brass,
                        false,
                        Some(Message::OpenExternalUrl(CURSEFORGE_CONSOLE_URL.to_string())),
                        [5, 10],
                        11,
                    ),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([8, 12])
            .style(theme::badge_style(theme::ACCENT_GOLD)),
        );
    }

    let examples = container(
        column![
            text("Supported URL Formats").size(12).color(palette.trim),
            example_row(
                "GitHub (Free)",
                "https://github.com/owner/repo",
                provider_badge_color(ProviderKind::GitHub, palette),
                palette,
            ),
            example_row(
                "WoWInterface (Free)",
                "https://www.wowinterface.com/downloads/info12345-Addon.html",
                provider_badge_color(ProviderKind::WoWInterface, palette),
                palette,
            ),
            example_row(
                "TukUI / ElvUI (Free)",
                "https://tukui.org/elvui",
                provider_badge_color(ProviderKind::TukUi, palette),
                palette,
            ),
            example_row(
                "CurseForge (BYOK Key)",
                "https://www.curseforge.com/wow/addons/addon-slug",
                provider_badge_color(ProviderKind::CurseForge, palette),
                palette,
            ),
        ]
        .spacing(6),
    )
    .width(Length::Fill)
    .padding(12)
    .style(theme::card_box(palette));
    body = body.push(examples);

    let footer = row![
        space().width(Length::Fill),
        wc_text_button(
            "Cancel",
            WcButtonTone::Slate,
            state.submitting,
            (!state.submitting).then_some(Message::CloseInstallUrlModal),
            [8, 14],
            12,
        ),
        wc_hero_button(
            if state.submitting {
                "Resolving..."
            } else {
                "Install Addon"
            },
            WcButtonTone::Blue,
            !can_install,
            can_install.then_some(Message::SubmitInstallUrlModal),
            [8, 18],
            12,
        ),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    body = body.push(footer);

    let dialog = ornate::wrap_ornate(
        container(body).width(Length::Fill).padding(18),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

    modal_backdrop(dialog, 680.0)
}

fn example_row<'a>(
    label: &'a str,
    url: &'a str,
    color: Color,
    palette: ThemePalette,
) -> Element<'a, Message> {
    row![
        container(text(label).size(10))
            .width(Length::Fixed(135.0))
            .padding([2, 7])
            .style(theme::badge_style(color)),
        text(url).size(11).color(palette.text_muted),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .into()
}
