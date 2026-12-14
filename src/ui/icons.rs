//! Self-contained crisp inline SVG vector icons for sidebar, providers, and action buttons.

use iced::widget::svg;
use iced::{Color, ContentFit, Element};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Packages,
    Compass,
    History,
    Settings,
    CurseForge,
    Wago,
    GitHub,
    WoWInterface,
    Download,
    Refresh,
    Scan,
    Grid,
    List,
    Search,
    FolderOpen,
    Sparkle,
    EyeOff,
    Eye,
    Trash,
    CircleArrowDown,
    CheckCircle,
    AlertTriangle,
}

const SVG_PACKAGES: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2L17 4.7V10.3L12 13L7 10.3V4.7L12 2Z"/><path d="M7 4.7L12 7.4L17 4.7"/><path d="M12 7.4V13"/><path d="M7 11.5L12 14.2V19.8L7 22.5L2 19.8V14.2L7 11.5Z"/><path d="M17 11.5L22 14.2V19.8L17 22.5L12 19.8V14.2L17 11.5Z"/></svg>"##;

const SVG_COMPASS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.2"/><polygon points="15.8 8.2 13.6 13.6 8.2 15.8 10.4 10.4 15.8 8.2" fill="#FFFFFF" fill-opacity="0.22"/></svg>"##;

const SVG_HISTORY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 12a8.5 8.5 0 1 0 2.5-6.05L3.5 8.5"/><path d="M3.5 4v4.5H8"/><path d="M12 7.5V12l3.2 2"/></svg>"##;

const SVG_SETTINGS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3.2"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.08a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>"##;

const SVG_CURSEFORGE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M18.6 7.4h-6.3V5.5H4.2c0 2.5 1.7 4.4 4.1 5v1.9c0 1.4-1.2 2.4-2.5 3.1V18h12.6v-2.4c-1.4-.7-2.6-1.7-2.6-3.1v-1.2c2-.4 3.6-1.7 4-3.9h-1.2zM6.4 18.8h11.2V20H6.4z"/></svg>"##;

const SVG_WAGO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M2.6 5.5h3.2l2.9 8.7L12 6.8l3.3 7.4 2.9-8.7h3.2l-4.7 13.5h-2.5L12 12.1 9.8 19H7.3L2.6 5.5z"/></svg>"##;

const SVG_GITHUB: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M12 2.2A9.8 9.8 0 0 0 8.9 21.3c.5.1.7-.2.7-.5v-1.8c-2.7.6-3.3-1.2-3.3-1.2-.4-1.1-1.1-1.4-1.1-1.4-.9-.6.1-.6.1-.6 1 .1 1.5 1 1.5 1 .9 1.5 2.4 1.1 2.9.8.1-.7.4-1.1.6-1.4-2.2-.2-4.5-1.1-4.5-4.9 0-1.1.4-2 1-2.7-.1-.3-.4-1.3.1-2.6 0 0 .8-.3 2.7 1a9.4 9.4 0 0 1 5 0c1.9-1.3 2.7-1 2.7-1 .5 1.3.2 2.3.1 2.6.6.7 1 1.6 1 2.7 0 3.8-2.3 4.7-4.5 4.9.4.3.7.9.7 1.9v2.8c0 .3.2.6.7.5A9.8 9.8 0 0 0 12 2.2z"/></svg>"##;

const SVG_WOWI: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linejoin="round"><polygon points="12 2.3 20.5 7.2 20.5 16.8 12 21.7 3.5 16.8 3.5 7.2" fill="#FFFFFF" fill-opacity="0.16"/><path d="M7.2 8.5l2.2 7 2.6-5.2 2.6 5.2 2.2-7" stroke-linecap="round"/></svg>"##;

const SVG_DOWNLOAD: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11"/><path d="M7.5 11.5L12 16l4.5-4.5"/><path d="M4.5 17.5v1.8A1.7 1.7 0 0 0 6.2 21h11.6a1.7 1.7 0 0 0 1.7-1.7v-1.8"/></svg>"##;

const SVG_REFRESH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11a8 8 0 0 0-14.5-4.6L3.5 8.5"/><path d="M3.5 4.5v4h4"/><path d="M4 13a8 8 0 0 0 14.5 4.6l2-2.1"/><path d="M20.5 19.5v-4h-4"/></svg>"##;

const SVG_SCAN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 8V5.5A1.5 1.5 0 0 1 5.5 4H8"/><path d="M16 4h2.5A1.5 1.5 0 0 1 20 5.5V8"/><path d="M20 16v2.5a1.5 1.5 0 0 1-1.5 1.5H16"/><path d="M8 20H5.5A1.5 1.5 0 0 1 4 18.5V16"/><line x1="6" y1="12" x2="18" y2="12"/></svg>"##;

const SVG_GRID: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/></svg>"##;

const SVG_LIST: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round"><line x1="4" y1="6.5" x2="20" y2="6.5"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="17.5" x2="20" y2="17.5"/></svg>"##;

const SVG_SEARCH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="10.8" cy="10.8" r="6.8"/><line x1="20.2" y1="20.2" x2="15.8" y2="15.8"/></svg>"##;

const SVG_FOLDER_OPEN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7.5A1.5 1.5 0 0 1 4.5 6h4.6l2 2H19.5A1.5 1.5 0 0 1 21 9.5v8.8a1.7 1.7 0 0 1-1.7 1.7H4.7A1.7 1.7 0 0 1 3 18.3V7.5z"/></svg>"##;

const SVG_SPARKLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M12 1.8l2.2 6.8L21 10.8l-6.8 2.2L12 19.8l-2.2-6.8L3 10.8l6.8-2.2L12 1.8z"/><circle cx="12" cy="10.8" r="2.1" fill="#1E1438"/></svg>"##;

const SVG_EYE_OFF: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9.9 5.1A10.4 10.4 0 0 1 12 4.9c6.2 0 9.8 7.1 9.8 7.1a16.8 16.8 0 0 1-3.9 5.1"/><path d="M14.1 14.1a3 3 0 0 1-4.2-4.2"/><path d="M17.3 17.3A10.4 10.4 0 0 1 12 19.1c-6.2 0-9.8-7.1-9.8-7.1a17.4 17.4 0 0 1 4.5-5.3"/><line x1="3" y1="3" x2="21" y2="21"/></svg>"##;

const SVG_EYE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M2.2 12S5.8 4.9 12 4.9 21.8 12 21.8 12 18.2 19.1 12 19.1 2.2 12 2.2 12z"/><circle cx="12" cy="12" r="3"/></svg>"##;

const SVG_TRASH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polyline points="3.5 6 5.5 6 20.5 6"/><path d="M18.5 6l-1 13.4a1.8 1.8 0 0 1-1.8 1.6H8.3a1.8 1.8 0 0 1-1.8-1.6L5.5 6"/><path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/><line x1="10" y1="10.5" x2="10" y2="16.5"/><line x1="14" y1="10.5" x2="14" y2="16.5"/></svg>"##;

const SVG_CIRCLE_ARROW_DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.2" fill="#FFFFFF" fill-opacity="0.16"/><path d="M12 7.5v8.2"/><path d="M8.5 12.6L12 16.1l3.5-3.5"/></svg>"##;

const SVG_CHECK_CIRCLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9.2" fill="#FFFFFF" fill-opacity="0.16"/><path d="M8.4 12.3l2.5 2.5 4.9-5.2"/></svg>"##;

const SVG_ALERT_TRIANGLE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.4 3.8L2.6 17.5A1.8 1.8 0 0 0 4.2 20.2h15.6a1.8 1.8 0 0 0 1.6-2.7L13.6 3.8a1.8 1.8 0 0 0-3.2 0z" fill="#FFFFFF" fill-opacity="0.16"/><line x1="12" y1="9.2" x2="12" y2="13.8"/><circle cx="12" cy="16.8" r="0.8" fill="#FFFFFF"/></svg>"##;

impl Icon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Packages => SVG_PACKAGES,
            Self::Compass => SVG_COMPASS,
            Self::History => SVG_HISTORY,
            Self::Settings => SVG_SETTINGS,
            Self::CurseForge => SVG_CURSEFORGE,
            Self::Wago => SVG_WAGO,
            Self::GitHub => SVG_GITHUB,
            Self::WoWInterface => SVG_WOWI,
            Self::Download => SVG_DOWNLOAD,
            Self::Refresh => SVG_REFRESH,
            Self::Scan => SVG_SCAN,
            Self::Grid => SVG_GRID,
            Self::List => SVG_LIST,
            Self::Search => SVG_SEARCH,
            Self::FolderOpen => SVG_FOLDER_OPEN,
            Self::Sparkle => SVG_SPARKLE,
            Self::EyeOff => SVG_EYE_OFF,
            Self::Eye => SVG_EYE,
            Self::Trash => SVG_TRASH,
            Self::CircleArrowDown => SVG_CIRCLE_ARROW_DOWN,
            Self::CheckCircle => SVG_CHECK_CIRCLE,
            Self::AlertTriangle => SVG_ALERT_TRIANGLE,
        }
    }
}

pub fn icon<'a, M>(kind: Icon, size: f32, color: Color) -> Element<'a, M> {
    svg(svg::Handle::from_memory(kind.bytes()))
        .width(size)
        .height(size)
        .content_fit(ContentFit::Contain)
        .style(move |_theme, _status| svg::Style { color: Some(color) })
        .into()
}
