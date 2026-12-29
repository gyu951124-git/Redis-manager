use crate::model::Kind;
use iced::widget::button::{Status as ButtonStatus, Style as ButtonStyle};
use iced::{
    Background, Border, Color, Theme,
    widget::{container, svg, text_editor, text_input},
};

pub const BG: Color = Color::from_rgb8(23, 25, 28);
pub const SIDEBAR: Color = Color::from_rgb8(25, 28, 31);
pub const SURFACE: Color = Color::from_rgb8(31, 34, 38);
pub const FIELD: Color = Color::from_rgb8(35, 39, 44);
pub const LINE: Color = Color::from_rgb8(54, 59, 66);
pub const TEXT: Color = Color::from_rgb8(236, 239, 242);
pub const MUTED: Color = Color::from_rgb8(158, 166, 176);
pub const ACCENT: Color = Color::from_rgb8(94, 226, 179);
pub const SELECTED: Color = Color::from_rgb8(37, 66, 56);
pub const DANGER: Color = Color::from_rgb8(247, 126, 137);
pub const AMBER: Color = Color::from_rgb8(234, 190, 99);
pub const UI_FONT: iced::Font = iced::Font::with_name("Malgun Gothic");
pub const DATA_FONT: iced::Font = UI_FONT;
pub const DATA_TEXT_SIZE: f32 = 14.0;

pub fn theme() -> Theme {
    Theme::custom(
        "Redis Dark",
        iced::theme::Palette {
            background: BG,
            text: TEXT,
            primary: ACCENT,
            success: ACCENT,
            danger: DANGER,
            warning: AMBER,
        },
    )
}

pub fn panel(_: &Theme) -> container::Style {
    container::Style {
        background: Some(SIDEBAR.into()),
        text_color: Some(TEXT),
        ..Default::default()
    }
}
pub fn surface(_: &Theme) -> container::Style {
    container::Style {
        background: Some(SURFACE.into()),
        text_color: Some(TEXT),
        ..Default::default()
    }
}
pub fn card(_: &Theme) -> container::Style {
    container::Style {
        background: Some(SURFACE.into()),
        border: Border {
            color: LINE,
            width: 1.0,
            radius: 7.0.into(),
        },
        text_color: Some(TEXT),
        ..Default::default()
    }
}
pub fn modal(_: &Theme) -> container::Style {
    container::Style {
        background: Some(SURFACE.into()),
        border: Border {
            color: LINE,
            width: 1.0,
            radius: 12.0.into(),
        },
        text_color: Some(TEXT),
        // tiny-skia draws blurred shadows outside the partial-redraw clip.
        // Keep this surface shadow-free so focus/cursor repaints stay local.
        ..Default::default()
    }
}

#[derive(Clone, Copy)]
pub enum Button {
    Primary,
    Secondary,
    Ghost,
    Danger,
    Selected,
    Tab(bool),
}
pub fn button(kind: Button, status: ButtonStatus) -> ButtonStyle {
    let hovered = matches!(status, ButtonStatus::Hovered | ButtonStatus::Pressed);
    let disabled = matches!(status, ButtonStatus::Disabled);
    let (background, text_color, border) = match kind {
        Button::Primary => (
            Some(if hovered {
                Color::from_rgb8(124, 237, 195)
            } else {
                ACCENT
            }),
            Color::from_rgb8(14, 42, 33),
            Border::default(),
        ),
        Button::Secondary => (
            Some(if hovered {
                Color::from_rgb8(48, 54, 60)
            } else {
                FIELD
            }),
            TEXT,
            Border {
                color: LINE,
                width: 1.0,
                radius: 6.0.into(),
            },
        ),
        Button::Ghost => (
            hovered.then_some(FIELD),
            if hovered { TEXT } else { MUTED },
            Border::default(),
        ),
        Button::Danger => (
            Some(if hovered {
                Color::from_rgb8(89, 42, 49)
            } else {
                Color::from_rgb8(58, 34, 39)
            }),
            DANGER,
            Border {
                color: DANGER.scale_alpha(0.3),
                width: 1.0,
                radius: 6.0.into(),
            },
        ),
        Button::Selected => (
            Some(SELECTED),
            TEXT,
            Border {
                color: ACCENT.scale_alpha(0.3),
                width: 1.0,
                radius: 6.0.into(),
            },
        ),
        Button::Tab(active) => (
            if active {
                Some(SELECTED)
            } else {
                hovered.then_some(FIELD)
            },
            if active { ACCENT } else { MUTED },
            Border::default(),
        ),
    };
    ButtonStyle {
        background: background
            .map(|c| Background::Color(if disabled { c.scale_alpha(0.3) } else { c })),
        text_color: if disabled {
            MUTED.scale_alpha(0.5)
        } else {
            text_color
        },
        border: Border {
            radius: 6.0.into(),
            ..border
        },
        ..Default::default()
    }
}

pub fn input(_: &Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: FIELD.into(),
        border: Border {
            color: if matches!(status, text_input::Status::Focused { .. }) {
                ACCENT
            } else {
                LINE
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: MUTED,
        placeholder: MUTED.scale_alpha(0.65),
        value: TEXT,
        selection: SELECTED,
    }
}
pub fn editor(_: &Theme, status: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: BG.into(),
        border: Border {
            color: if matches!(status, text_editor::Status::Focused { .. }) {
                ACCENT.scale_alpha(0.5)
            } else {
                LINE
            },
            width: 1.0,
            radius: 6.0.into(),
        },
        placeholder: MUTED,
        value: TEXT,
        selection: Color::from_rgb8(53, 84, 108),
    }
}
pub fn badge(kind: Kind) -> Color {
    match kind {
        Kind::String => Color::from_rgb8(133, 206, 236),
        Kind::Hash => Color::from_rgb8(194, 153, 222),
        Kind::List => Color::from_rgb8(133, 190, 219),
        Kind::Set => Color::from_rgb8(149, 202, 157),
        Kind::ZSet => AMBER,
        Kind::Stream => Color::from_rgb8(239, 166, 131),
        Kind::Other => MUTED,
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Database,
    Search,
    Plus,
    Refresh,
    Star,
    Clock,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Key,
    Copy,
    Settings,
    Save,
    Undo,
    Trash,
    Close,
    Play,
    Edit,
    Check,
    Link,
}

pub fn icon<'a>(icon: Icon, color: Color, size: f32) -> svg::Svg<'a, Theme> {
    let path = match icon {
        Icon::Database => {
            r#"<ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14c0 1.7 3.6 3 8 3s8-1.3 8-3V5M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3M4 18c0 1.7 3.6 3 8 3s8-1.3 8-3"/>"#
        }
        Icon::Search => r#"<circle cx="10.5" cy="10.5" r="7"/><path d="m16 16 5 5"/>"#,
        Icon::Plus => r#"<path d="M12 4v16M4 12h16"/>"#,
        Icon::Refresh => r#"<path d="M20 8a8.5 8.5 0 1 0 .4 7M20 3v5h-5"/>"#,
        Icon::Star => {
            r#"<path d="m12 3 2.8 5.6 6.2.9-4.5 4.4 1.1 6.2-5.6-3-5.6 3 1.1-6.2L3 9.5l6.2-.9Z"/>"#
        }
        Icon::Clock => r#"<circle cx="12" cy="12" r="9"/><path d="M12 6v6l4 2"/>"#,
        Icon::ChevronDown => r#"<path d="m6 9 6 6 6-6"/>"#,
        Icon::ChevronRight => r#"<path d="m9 6 6 6-6 6"/>"#,
        Icon::ChevronLeft => r#"<path d="m15 6-6 6 6 6"/>"#,
        Icon::Key => r#"<circle cx="15" cy="8" r="5"/><path d="m11.5 11.5-8 8v2h3v-3h3v-3h3"/>"#,
        Icon::Copy => {
            r#"<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M16 8V3H3v13h5"/>"#
        }
        Icon::Settings => {
            r#"<path d="m10 3-1 3-3 1-3 3 2 2-1 4 3 2 3-1 2 4 3-1 1-3 4-1 1-4-3-2 1-3-3-2-3 1Z"/><circle cx="12" cy="12" r="3"/>"#
        }
        Icon::Save => r#"<path d="M4 3h13l4 4v14H3V3ZM7 3v6h10V3M7 21v-8h10v8"/>"#,
        Icon::Undo => r#"<path d="m8 5-5 5 5 5M3 10h11a6 6 0 0 1 0 12"/>"#,
        Icon::Trash => r#"<path d="M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7"/>"#,
        Icon::Close => r#"<path d="m6 6 12 12M18 6 6 18"/>"#,
        Icon::Play => r#"<path d="m8 4 12 8-12 8Z"/>"#,
        Icon::Edit => r#"<path d="m15 4 5 5M4 16 17 3l4 4L8 20l-5 1Z"/>"#,
        Icon::Check => r#"<path d="m4 12 5 5L20 6"/>"#,
        Icon::Link => {
            r#"<path d="m10 8 3-3a5 5 0 0 1 7 7l-3 3M14 16l-3 3a5 5 0 0 1-7-7l3-3M8 16l8-8"/>"#
        }
    };
    let color = format!(
        "#{:02x}{:02x}{:02x}",
        (color.r * 255.0) as u8,
        (color.g * 255.0) as u8,
        (color.b * 255.0) as u8
    );
    let content = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="{color}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"#
    );
    svg(svg::Handle::from_memory(content.into_bytes()))
        .width(size)
        .height(size)
}
