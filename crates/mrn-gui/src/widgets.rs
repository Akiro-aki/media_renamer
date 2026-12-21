//! Small shared view helpers.

use iced::font::Weight;
use iced::widget::{container, row, text};
use iced::{Element, Font};

use crate::theme::{self, Tone};

pub const BOLD: Font = Font {
    weight: Weight::Semibold,
    ..Font::DEFAULT
};

/// Secondary (dimmed) small text.
pub fn dim<'a, M: 'a>(s: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(s).size(13).style(theme::dim).into()
}

/// A screen's title.
pub fn title<'a, M: 'a>(s: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(s).size(22).font(BOLD).into()
}

/// A section heading inside a screen.
pub fn heading<'a, M: 'a>(s: impl text::IntoFragment<'a>) -> Element<'a, M> {
    text(s).size(15).font(BOLD).into()
}

/// A raised box around a group of controls.
pub fn panel<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(content)
        .padding(14)
        .width(iced::Fill)
        .style(theme::panel)
        .into()
}

/// A small tinted label: a row's state, a batch's status.
pub fn chip<'a, M: 'a>(label: impl text::IntoFragment<'a>, tone: Tone) -> Element<'a, M> {
    container(text(label).size(12))
        .padding([1, 8])
        .style(theme::chip(tone))
        .into()
}

/// A target path with its folders quiet and the file name strong, so the
/// eye finds where each file lands.
pub fn path<'a, M: 'a>(p: &str, size: u16) -> Element<'a, M> {
    let (folders, name) = match p.rfind('/') {
        Some(i) => (p[..=i].to_string(), p[i + 1..].to_string()),
        None => (String::new(), p.to_string()),
    };
    // Wraps as a whole: a long name moves under its folders.
    row![
        text(folders).size(f32::from(size)).style(theme::dim),
        text(name).size(f32::from(size)).font(BOLD),
    ]
    .wrap()
    .into()
}

/// Shorten to `max` characters with an ellipsis.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// A text field in mrn's style.
pub fn input<'a, M: Clone + 'a>(placeholder: &str, value: &str) -> iced::widget::TextInput<'a, M> {
    iced::widget::text_input(placeholder, value).style(theme::input).padding([6, 10])
}

/// A drop-down list in mrn's style.
pub fn select<'a, T, L, V, M>(
    options: L,
    selected: Option<V>,
    on_select: impl Fn(T) -> M + 'a,
) -> iced::widget::PickList<'a, T, L, V, M>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    V: std::borrow::Borrow<T> + 'a,
    M: Clone + 'a,
{
    iced::widget::pick_list(options, selected, on_select)
        .style(theme::select)
        .menu_style(theme::menu)
        .padding([6, 10])
}

/// A checkbox in mrn's style.
pub fn check<'a, M: 'a>(on: bool) -> iced::widget::Checkbox<'a, M> {
    iced::widget::checkbox(on).style(theme::check)
}
