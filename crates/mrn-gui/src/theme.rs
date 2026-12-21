//! mrn's look: two palettes (following the system's light or dark mode) and
//! the styles shared by every screen.
//!
//! The accent is a film-can amber; everything else stays quiet so the file
//! names, the thing people come here for, carry the screen.

use iced::border::Radius;
use iced::theme::{Mode, Palette};
use iced::widget::overlay::menu;
use iced::widget::{button, checkbox, container, pick_list, text, text_input};
use iced::{Background, Border, Color, Shadow, Theme, color};

/// The theme for the system's `mode`.
pub fn for_mode(mode: Mode) -> Theme {
    match mode {
        Mode::Light => Theme::custom("mrn light", LIGHT),
        _ => Theme::custom("mrn dark", DARK),
    }
}

const DARK: Palette = Palette {
    background: color!(0x1d2125),
    text: color!(0xe4e2dc),
    primary: color!(0xe2a33c),
    success: color!(0x84c59a),
    warning: color!(0xec9157),
    danger: color!(0xee7470),
};

const LIGHT: Palette = Palette {
    background: color!(0xeceef0),
    text: color!(0x1d2227),
    primary: color!(0x9a5a06),
    success: color!(0x2c7a4b),
    warning: color!(0xa9521a),
    danger: color!(0xb23a38),
};

/// Surfaces and lines that the palette alone doesn't give.
struct Tones {
    /// The sidebar, a step darker than the page.
    sidebar: Color,
    /// Panels and table rows, a step lighter than the page.
    surface: Color,
    /// Hairlines between rows and around panels.
    line: Color,
    /// Secondary text.
    dim: Color,
}

fn tones(theme: &Theme) -> Tones {
    if theme.extended_palette().is_dark {
        Tones {
            sidebar: color!(0x16191c),
            surface: color!(0x252a2f),
            line: color!(0x343a41),
            dim: color!(0x9aa0a6),
        }
    } else {
        Tones {
            sidebar: color!(0xdfe2e6),
            surface: color!(0xf8f9fa),
            line: color!(0xcfd4d9),
            dim: color!(0x5d656d),
        }
    }
}

fn palette(theme: &Theme) -> Palette {
    theme.palette()
}

// ---------------------------------------------------------------- text

pub fn dim(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(tones(theme).dim),
    }
}

pub fn ok(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(palette(theme).success),
    }
}

pub fn warn(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(palette(theme).warning),
    }
}

pub fn bad(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(palette(theme).danger),
    }
}

pub fn amber(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(palette(theme).primary),
    }
}

// ---------------------------------------------------------------- containers

pub fn sidebar(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(tones(theme).sidebar.into()),
        ..container::Style::default()
    }
}

/// A raised area: options, the match picker, settings sections.
pub fn panel(theme: &Theme) -> container::Style {
    let t = tones(theme);
    container::Style {
        background: Some(t.surface.into()),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: Radius::from(6),
        },
        ..container::Style::default()
    }
}

/// The match picker, set apart with an amber edge.
pub fn picker(theme: &Theme) -> container::Style {
    let t = tones(theme);
    container::Style {
        background: Some(t.surface.into()),
        border: Border {
            color: palette(theme).primary,
            width: 1.0,
            radius: Radius::from(6),
        },
        ..container::Style::default()
    }
}

/// One row of the preview table; every other row is shaded.
pub fn table_row(shaded: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let t = tones(theme);
        container::Style {
            background: shaded.then_some(Background::Color(t.surface)),
            ..container::Style::default()
        }
    }
}

/// A thin line under the table header.
pub fn hairline(theme: &Theme) -> container::Style {
    container::Style {
        background: Some(tones(theme).line.into()),
        ..container::Style::default()
    }
}

/// The amber bar beside the current screen in the sidebar.
pub fn marker(on: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: on.then_some(Background::Color(palette(theme).primary)),
        border: Border {
            radius: Radius::from(2),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// What a row's state chip says, in which colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Bad,
    Quiet,
}

fn tone_color(theme: &Theme, tone: Tone) -> Color {
    let p = palette(theme);
    match tone {
        Tone::Ok => p.success,
        Tone::Warn => p.warning,
        Tone::Bad => p.danger,
        Tone::Quiet => tones(theme).dim,
    }
}

/// A small rounded label tinted with its tone.
pub fn chip(tone: Tone) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = tone_color(theme, tone);
        container::Style {
            text_color: Some(c),
            background: Some(Color { a: 0.14, ..c }.into()),
            border: Border {
                radius: Radius::from(9),
                ..Border::default()
            },
            ..container::Style::default()
        }
    }
}

// ---------------------------------------------------------------- buttons

/// A sidebar entry: plain text, amber when current.
pub fn nav(current: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let t = tones(theme);
        let p = palette(theme);
        let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: (hover && !current).then_some(Background::Color(Color { a: 0.06, ..p.text })),
            text_color: if current { p.primary } else { p.text },
            border: Border {
                radius: Radius::from(4),
                ..Border::default()
            },
            shadow: Shadow::default(),
            snap: true,
        }
        .with_dim_when_disabled(status, t.dim)
    }
}

/// The one main action on a screen (Preview, Move 12 files).
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let p = palette(theme);
    let bg = match status {
        button::Status::Hovered => lighten(p.primary, 0.08),
        button::Status::Pressed => lighten(p.primary, -0.06),
        _ => p.primary,
    };
    let on = if theme.extended_palette().is_dark { color!(0x1d2125) } else { Color::WHITE };
    button::Style {
        background: Some(bg.into()),
        text_color: on,
        border: Border {
            radius: Radius::from(5),
            ..Border::default()
        },
        shadow: Shadow::default(),
        snap: true,
    }
    .with_dim_when_disabled(status, tones(theme).dim)
}

/// Everything else: outlined, quiet.
pub fn secondary(theme: &Theme, status: button::Status) -> button::Style {
    let t = tones(theme);
    let p = palette(theme);
    let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hover { Color { a: 0.07, ..p.text } } else { Color::TRANSPARENT }.into()),
        text_color: p.text,
        border: Border {
            color: t.line,
            width: 1.0,
            radius: Radius::from(5),
        },
        shadow: Shadow::default(),
        snap: true,
    }
    .with_dim_when_disabled(status, t.dim)
}

/// A destructive action (Undo a batch).
pub fn danger(theme: &Theme, status: button::Status) -> button::Style {
    let p = palette(theme);
    let mut s = secondary(theme, status);
    if status != button::Status::Disabled {
        s.text_color = p.danger;
        s.border.color = Color { a: 0.6, ..p.danger };
    }
    s
}

/// Text-only, for small row actions ("Match again", "Remove").
pub fn link(theme: &Theme, status: button::Status) -> button::Style {
    let p = palette(theme);
    let t = tones(theme);
    button::Style {
        background: None,
        text_color: match status {
            button::Status::Hovered | button::Status::Pressed => p.primary,
            button::Status::Disabled => Color { a: 0.5, ..t.dim },
            button::Status::Active => t.dim,
        },
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// A candidate in the match picker: the whole card is the button.
pub fn candidate(theme: &Theme, status: button::Status) -> button::Style {
    let t = tones(theme);
    let p = palette(theme);
    let hover = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: Some(if hover { Color { a: 0.10, ..p.primary } } else { Color::TRANSPARENT }.into()),
        text_color: p.text,
        border: Border {
            color: if hover { p.primary } else { t.line },
            width: 1.0,
            radius: Radius::from(5),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

trait DimWhenDisabled {
    fn with_dim_when_disabled(self, status: button::Status, dim: Color) -> Self;
}

impl DimWhenDisabled for button::Style {
    fn with_dim_when_disabled(mut self, status: button::Status, dim: Color) -> Self {
        if status == button::Status::Disabled {
            self.text_color = Color { a: 0.6, ..dim };
            self.background = self.background.map(|b| match b {
                Background::Color(c) => Background::Color(Color { a: c.a * 0.35, ..c }),
                other => other,
            });
        }
        self
    }
}

fn lighten(c: Color, by: f32) -> Color {
    Color {
        r: (c.r + by).clamp(0.0, 1.0),
        g: (c.g + by).clamp(0.0, 1.0),
        b: (c.b + by).clamp(0.0, 1.0),
        a: c.a,
    }
}

// ---------------------------------------------------------------- inputs

/// Text fields: the page colour, set in with a hairline; amber when focused.
pub fn input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let t = tones(theme);
    let p = palette(theme);
    let field = if theme.extended_palette().is_dark { color!(0x191c20) } else { Color::WHITE };
    let edge = match status {
        text_input::Status::Focused { .. } => p.primary,
        text_input::Status::Hovered => t.dim,
        _ => t.line,
    };
    text_input::Style {
        background: if status == text_input::Status::Disabled { Color { a: 0.4, ..field } } else { field }.into(),
        border: Border {
            color: edge,
            width: 1.0,
            radius: Radius::from(5),
        },
        icon: t.dim,
        placeholder: Color { a: 0.75, ..t.dim },
        value: if status == text_input::Status::Disabled { t.dim } else { p.text },
        selection: Color { a: 0.35, ..p.primary },
    }
}

/// Drop-down lists, drawn like the text fields.
pub fn select(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let t = tones(theme);
    let p = palette(theme);
    let field = if theme.extended_palette().is_dark { color!(0x191c20) } else { Color::WHITE };
    pick_list::Style {
        text_color: p.text,
        placeholder_color: t.dim,
        handle_color: t.dim,
        background: field.into(),
        border: Border {
            color: match status {
                pick_list::Status::Active => t.line,
                pick_list::Status::Hovered => t.dim,
                pick_list::Status::Opened { .. } => p.primary,
            },
            width: 1.0,
            radius: Radius::from(5),
        },
    }
}

pub fn menu(theme: &Theme) -> menu::Style {
    let t = tones(theme);
    let p = palette(theme);
    let field = if theme.extended_palette().is_dark { color!(0x191c20) } else { Color::WHITE };
    menu::Style {
        background: field.into(),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: Radius::from(5),
        },
        text_color: p.text,
        selected_text_color: p.text,
        selected_background: Color { a: 0.18, ..p.primary }.into(),
        shadow: Shadow::default(),
    }
}

/// Checkboxes: amber when on, a hairline box when off.
pub fn check(theme: &Theme, status: checkbox::Status) -> checkbox::Style {
    let t = tones(theme);
    let p = palette(theme);
    let field = if theme.extended_palette().is_dark { color!(0x191c20) } else { Color::WHITE };
    let on = if theme.extended_palette().is_dark { color!(0x1d2125) } else { Color::WHITE };
    let (checked, hovered, disabled) = match status {
        checkbox::Status::Active { is_checked } => (is_checked, false, false),
        checkbox::Status::Hovered { is_checked } => (is_checked, true, false),
        checkbox::Status::Disabled { is_checked } => (is_checked, false, true),
    };
    let fade = |c: Color| if disabled { Color { a: c.a * 0.45, ..c } } else { c };
    checkbox::Style {
        background: fade(if checked { p.primary } else { field }).into(),
        icon_color: on,
        border: Border {
            color: fade(if checked { p.primary } else if hovered { t.dim } else { t.line }),
            width: 1.0,
            radius: Radius::from(4),
        },
        text_color: disabled.then_some(t.dim),
    }
}
