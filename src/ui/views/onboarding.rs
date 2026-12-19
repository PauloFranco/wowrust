//! Guided BYOK-first First-Run Onboarding flow for WowRust.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{button, column, container, image, row, space, text, text_input};
use iced::{ContentFit, Element, Length};

use crate::ops::matching::CURSEFORGE_CONSOLE_URL;
use crate::providers::ProviderKind;
use crate::ui::app::{App, Message};
use crate::ui::icons::{self, Icon};
use crate::ui::ornate::{self, OrnateKind};
use crate::ui::theme::{self, ThemePalette};
use crate::ui::views::helpers::{
    format_client_label, provider_badge_color, shorten_path, vertical_scrollable, wc_hero_button,
    wc_text_button,
};
use crate::ui::views::modals::modal_backdrop;
use crate::ui::warcraft_assets::WcButtonTone;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardingStep {
    Installations,
    FreeProviders,
    ApiKeys,
}

impl OnboardingStep {
    pub const ALL: [Self; 3] = [Self::Installations, Self::FreeProviders, Self::ApiKeys];

    pub fn label(self) -> &'static str {
        match self {
            Self::Installations => "1. WoW Clients",
            Self::FreeProviders => "2. Free Providers",
            Self::ApiKeys => "3. Optional Keys",
        }
    }

    pub fn next(self) -> Option<Self> {
        match self {
            Self::Installations => Some(Self::FreeProviders),
            Self::FreeProviders => Some(Self::ApiKeys),
            Self::ApiKeys => None,
        }
    }

    pub fn prev(self) -> Option<Self> {
        match self {
            Self::Installations => None,
            Self::FreeProviders => Some(Self::Installations),
            Self::ApiKeys => Some(Self::FreeProviders),
        }
    }
}

#[derive(Debug, Clone)]
pub struct OnboardingState {
    pub step: OnboardingStep,
    pub cf_api_key_input: String,
    pub wago_key_input: String,
    pub testing_cf: bool,
    pub testing_wago: bool,
    pub status_message: Option<(String, bool)>,
}

impl OnboardingState {
    pub fn new() -> Self {
        Self {
            step: OnboardingStep::Installations,
            cf_api_key_input: String::new(),
            wago_key_input: String::new(),
            testing_cf: false,
            testing_wago: false,
            status_message: None,
        }
    }
}

impl Default for OnboardingState {
    fn default() -> Self {
        Self::new()
    }
}

pub fn view<'a>(
    app: &'a App,
    state: &'a OnboardingState,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let header = row![
        image(app.logo_handle.clone())
            .width(42.0)
            .height(42.0)
            .content_fit(ContentFit::Contain),
        column![
            text("Welcome to WowRust").size(22).color(theme::TEXT_WHITE),
            text("Fast, native World of Warcraft addon management — free out of the box.")
                .size(12)
                .color(palette.text_muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        wc_text_button(
            "Skip Setup",
            WcButtonTone::Iron,
            false,
            Some(Message::SkipOnboarding),
            [6, 12],
            12,
        ),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let mut stepper = row![].spacing(8).width(Length::Fill);
    for step in OnboardingStep::ALL {
        let active = state.step == step;
        stepper = stepper.push(
            button(
                container(text(step.label()).size(12))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            )
            .width(Length::Fill)
            .padding([8, 10])
            .style(theme::filter_pill_button(palette, active, active))
            .on_press(Message::OnboardingStepSelected(step)),
        );
    }

    let step_body: Element<'_, Message> = match state.step {
        OnboardingStep::Installations => view_installations_step(app, palette),
        OnboardingStep::FreeProviders => view_free_providers_step(palette),
        OnboardingStep::ApiKeys => view_api_keys_step(app, state, palette),
    };

    let mut content = column![header, stepper].spacing(14).width(Length::Fill);

    if let Some((ref msg, is_err)) = state.status_message {
        content = content.push(
            container(text(msg).size(12).color(palette.text_primary))
                .width(Length::Fill)
                .padding([8, 12])
                .style(theme::banner_style(is_err)),
        );
    }

    content = content.push(
        container(step_body)
            .width(Length::Fill)
            .height(Length::Fixed(310.0)),
    );

    let mut footer = row![].spacing(8).align_y(Vertical::Center);
    if let Some(prev) = state.step.prev() {
        footer = footer.push(wc_text_button(
            "Back",
            WcButtonTone::Slate,
            false,
            Some(Message::OnboardingStepSelected(prev)),
            [8, 14],
            12,
        ));
    }
    footer = footer.push(space().width(Length::Fill));

    match state.step.next() {
        Some(next) => {
            footer = footer.push(wc_text_button(
                "Skip — Use Free Providers",
                WcButtonTone::Slate,
                false,
                Some(Message::SkipOnboarding),
                [8, 14],
                12,
            ));
            footer = footer.push(wc_hero_button(
                "Next",
                WcButtonTone::Blue,
                false,
                Some(Message::OnboardingStepSelected(next)),
                [8, 22],
                12,
            ));
        }
        None => {
            footer = footer.push(wc_text_button(
                "Skip — Use Free Providers",
                WcButtonTone::Slate,
                false,
                Some(Message::SkipOnboarding),
                [8, 14],
                12,
            ));
            footer = footer.push(wc_hero_button(
                "Finish & Scan Addons",
                WcButtonTone::Blue,
                false,
                Some(Message::FinishOnboarding),
                [8, 18],
                12,
            ));
        }
    }

    content = content.push(footer);

    let dialog = ornate::wrap_ornate(
        container(content).width(Length::Fill).padding(20),
        OrnateKind::StonePanel,
        palette,
        Length::Fill,
    );

    modal_backdrop(dialog, 760.0)
}

fn view_installations_step<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let is_busy = app.busy_text.is_some();
    let title_row = row![
        column![
            text("Detected WoW Installations")
                .size(16)
                .color(palette.trim),
            text(
                "WowRust automatically scans common Battle.net install locations for your clients."
            )
            .size(12)
            .color(palette.text_muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        wc_text_button(
            "Detect Again",
            WcButtonTone::Bronze,
            is_busy,
            (!is_busy).then_some(Message::DetectClientsClicked),
            [6, 12],
            12,
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let list_elem: Element<'_, Message> = if app.installations.is_empty() {
        container(
            column![
                icons::icon(Icon::AlertTriangle, 28.0, theme::ACCENT_GOLD),
                text("No World of Warcraft installations detected yet.")
                    .size(14)
                    .color(theme::TEXT_WHITE),
                text(
                    "Finish setup and open Settings to add a custom WoW folder path (e.g. D:\\Games\\World of Warcraft)."
                )
                .size(12)
                .color(palette.text_muted),
            ]
            .spacing(8)
            .align_x(Horizontal::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::card_box(palette))
        .into()
    } else {
        let mut list = column![].spacing(8).width(Length::Fill);
        for inst in &app.installations {
            let icon = app.client_icon_handle(inst);
            let flavor_badge = match inst.flavor.as_str() {
                "forever" => ("Forever", iced::Color::from_rgb8(0x0D, 0x94, 0x88)),
                "classic_era" => ("Classic Era", theme::ACCENT_AZURE),
                "classic" => ("Classic", theme::ACCENT_AZURE),
                "xptr" => ("PTR", theme::ACCENT_GOLD),
                "beta" => ("Beta", theme::ACCENT_GOLD),
                _ => ("Retail", iced::Color::from_rgb8(0x93, 0x33, 0xEA)),
            };
            list = list.push(
                container(
                    row![
                        image(icon)
                            .width(34.0)
                            .height(34.0)
                            .content_fit(ContentFit::Contain),
                        column![
                            row![
                                text(format_client_label(inst))
                                    .size(14)
                                    .color(theme::TEXT_WHITE),
                                container(text(flavor_badge.0).size(10))
                                    .padding([2, 7])
                                    .style(theme::badge_style(flavor_badge.1)),
                            ]
                            .spacing(8)
                            .align_y(Vertical::Center),
                            text(shorten_path(&inst.root_path, 62))
                                .size(11)
                                .color(palette.text_muted),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                        icons::icon(Icon::CheckCircle, 18.0, theme::ACCENT_EMERALD),
                    ]
                    .spacing(12)
                    .align_y(Vertical::Center),
                )
                .width(Length::Fill)
                .padding([10, 12])
                .style(theme::card_box(palette)),
            );
        }
        vertical_scrollable(list, palette).into()
    };

    container(
        column![title_row, list_elem]
            .spacing(12)
            .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(14)
    .style(theme::elevated_box(palette))
    .into()
}

fn view_free_providers_step<'a>(palette: ThemePalette) -> Element<'a, Message> {
    let cards = column![
        provider_info_card(
            Icon::GitHub,
            "GitHub Releases",
            "Install and auto-update addons directly from any GitHub repository URL or release page.",
            provider_badge_color(ProviderKind::GitHub, palette),
            palette,
        ),
        provider_info_card(
            Icon::WoWInterface,
            "WoWInterface",
            "Browse the full WoWInterface catalog, match installed folders, and install directly by link.",
            provider_badge_color(ProviderKind::WoWInterface, palette),
            palette,
        ),
        provider_info_card(
            Icon::Sparkle,
            "TukUI / ElvUI",
            "One-click official updates for ElvUI, TukUI, and community TukUI addons with zero configuration.",
            provider_badge_color(ProviderKind::TukUi, palette),
            palette,
        ),
    ]
    .spacing(10);

    container(
        column![
            row![
                text("Free Out of the Box")
                    .size(16)
                    .color(palette.trim),
                container(
                    row![
                        icons::icon(
                            Icon::CheckCircle,
                            12.0,
                            theme::badge_text_color(theme::ACCENT_EMERALD),
                        ),
                        text("Zero API Keys Required").size(11),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .padding([3, 9])
                .style(theme::status_badge_style(theme::ACCENT_EMERALD, false)),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            text(
                "These three providers work immediately with no accounts, no proxies, and no API keys needed. You can also paste any supported URL using Install from URL."
            )
            .size(12)
            .color(palette.text_muted),
            cards,
        ]
        .spacing(12),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(14)
    .style(theme::elevated_box(palette))
    .into()
}

fn provider_info_card<'a>(
    icon_kind: Icon,
    title: &'a str,
    description: &'a str,
    accent: iced::Color,
    palette: ThemePalette,
) -> Element<'a, Message> {
    container(
        row![
            container(icons::icon(icon_kind, 20.0, accent))
                .width(40.0)
                .height(40.0)
                .center_x(40.0)
                .center_y(40.0)
                .style(theme::badge_style(accent)),
            column![
                row![
                    text(title).size(14).color(theme::TEXT_WHITE),
                    container(text("FREE • NO KEY").size(10))
                        .padding([2, 6])
                        .style(theme::badge_style(theme::ACCENT_EMERALD)),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                text(description).size(12).color(palette.text_muted),
            ]
            .spacing(3)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding([10, 12])
    .style(theme::card_box(palette))
    .into()
}

fn view_api_keys_step<'a>(
    app: &'a App,
    state: &'a OnboardingState,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let has_cf = !app.settings.curseforge_api_key.trim().is_empty();
    let has_wago = !app.settings.wago_api_key.trim().is_empty();

    let cf_can_save = !state.cf_api_key_input.trim().is_empty();
    let cf_can_test = !state.testing_cf && (cf_can_save || has_cf);
    let cf_card = container(
        column![
            row![
                icons::icon(
                    Icon::CurseForge,
                    16.0,
                    provider_badge_color(ProviderKind::CurseForge, palette),
                ),
                text("CurseForge API Key (Optional • BYOK)")
                    .size(14)
                    .color(theme::TEXT_WHITE),
                if has_cf {
                    container(text("Configured").size(10))
                        .padding([2, 6])
                        .style(theme::badge_style(theme::ACCENT_EMERALD))
                } else {
                    container(text("Optional").size(10))
                        .padding([2, 6])
                        .style(theme::tag_pill_box(palette))
                },
                space().width(Length::Fill),
                wc_text_button(
                    "Get Free Key (console.curseforge.com)",
                    WcButtonTone::Brass,
                    false,
                    Some(Message::OpenExternalUrl(CURSEFORGE_CONSOLE_URL.to_string())),
                    [5, 10],
                    11,
                ),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
            text(
                "Create a free personal key at console.curseforge.com (Organization -> API Keys -> Copy). Keys stay strictly local on your PC — no proxy server."
            )
            .size(11)
            .color(palette.text_muted),
            row![
                text_input("Paste CurseForge API key (optional)...", &state.cf_api_key_input)
                    .on_input(Message::OnboardingCfKeyChanged)
                    .secure(true)
                    .padding(7)
                    .width(Length::Fill)
                    .style(theme::dark_input(palette)),
                wc_text_button(
                    "Save",
                    WcButtonTone::Blue,
                    !cf_can_save,
                    cf_can_save.then_some(Message::OnboardingSaveCfKey),
                    [7, 12],
                    11,
                ),
                wc_text_button(
                    if state.testing_cf { "Testing..." } else { "Test" },
                    WcButtonTone::Bronze,
                    !cf_can_test,
                    cf_can_test.then_some(Message::OnboardingTestCfKey),
                    [7, 12],
                    11,
                ),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        ]
        .spacing(7),
    )
    .width(Length::Fill)
    .padding(12)
    .style(theme::card_box(palette));

    let wago_can_save = !state.wago_key_input.trim().is_empty();
    let wago_can_test = !state.testing_wago && (wago_can_save || has_wago);
    let wago_card = container(
        column![
            row![
                icons::icon(
                    Icon::Wago,
                    16.0,
                    provider_badge_color(ProviderKind::Wago, palette),
                ),
                text("Wago Access Key (Optional)")
                    .size(14)
                    .color(theme::TEXT_WHITE),
                if has_wago {
                    container(text("Configured").size(10))
                        .padding([2, 6])
                        .style(theme::badge_style(theme::ACCENT_EMERALD))
                } else {
                    container(text("Optional").size(10))
                        .padding([2, 6])
                        .style(theme::tag_pill_box(palette))
                },
            ]
            .spacing(8)
            .align_y(Vertical::Center),
            text(
                "Only needed if you want to browse or update Wago Addons. You can add or update keys anytime in Settings."
            )
            .size(11)
            .color(palette.text_muted),
            row![
                text_input("Paste Wago Access Key (optional)...", &state.wago_key_input)
                    .on_input(Message::OnboardingWagoKeyChanged)
                    .secure(true)
                    .padding(7)
                    .width(Length::Fill)
                    .style(theme::dark_input(palette)),
                wc_text_button(
                    "Save",
                    WcButtonTone::Blue,
                    !wago_can_save,
                    wago_can_save.then_some(Message::OnboardingSaveWagoKey),
                    [7, 12],
                    11,
                ),
                wc_text_button(
                    if state.testing_wago { "Testing..." } else { "Test" },
                    WcButtonTone::Bronze,
                    !wago_can_test,
                    wago_can_test.then_some(Message::OnboardingTestWagoKey),
                    [7, 12],
                    11,
                ),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        ]
        .spacing(7),
    )
    .width(Length::Fill)
    .padding(12)
    .style(theme::card_box(palette));

    container(
        column![
            text("Optional API Keys (Bring Your Own Key)")
                .size(16)
                .color(palette.trim),
            text("API keys are never required. Skip this step to use GitHub, WoWInterface, and TukUI/ElvUI right away.")
                .size(12)
                .color(palette.text_muted),
            cf_card,
            wago_card,
        ]
        .spacing(10),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .padding(14)
    .style(theme::elevated_box(palette))
    .into()
}
