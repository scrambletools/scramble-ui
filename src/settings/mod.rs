//! An app's settings: the dialog, its rows, and the choice of light or dark and of a color. The app gives the words.

pub(crate) mod fold;

use std::ops::RangeInclusive;

use iced::widget::{container, mouse_area, opaque, responsive, slider, space, toggler};
use iced::{Center, Color, Element, Fill, Length, Padding, Size, Theme, widget};

use self::fold::Fold;
use crate::appearance::{Appearance, color_to_hex};
use crate::button::{self, Kind};
use crate::component::{self, Backdrop, Tab};
use crate::font::{Type, aligned, measure, styled};
use crate::spoken::{Meaning, Role, heading, spoken};
use crate::{Icon, Scheme, column, dir, labels, row, shape, style};

/// Colors to pick from, after the app's own.
pub const ACCENTS: [Color; 11] = [
    crate::scheme::DEFAULT_SEED,
    Color::from_rgb8(0x00, 0x89, 0x7b),
    Color::from_rgb8(0x43, 0xa0, 0x47),
    Color::from_rgb8(0xf9, 0xa8, 0x25),
    Color::from_rgb8(0xf5, 0x7c, 0x00),
    Color::from_rgb8(0xe5, 0x39, 0x35),
    Color::from_rgb8(0xd8, 0x1b, 0x60),
    Color::from_rgb8(0x8e, 0x24, 0xaa),
    Color::from_rgb8(0x39, 0x49, 0xab),
    Color::from_rgb8(0x6d, 0x4c, 0x41),
    Color::from_rgb8(0x75, 0x75, 0x75),
];

/// The settings over the window, in front of what [`dialog`] is stacked on.
pub struct Dialog<'a, Message> {
    pub title: String,
    pub tabs: Vec<Tab<'a, Message>>,
    pub content: Element<'a, Message>,
    /// Under what scrolls, such as the version as a [`footnote`].
    pub footer: Element<'a, Message>,
    /// For the close button and a click beside the dialog.
    pub on_close: Message,
    /// It keeps this size whatever the tab holds, but always fits the window.
    pub size: Size,
    /// Names what scrolls.
    pub scroll: Option<widget::Id>,
}

pub fn dialog<'a, Message: Clone + 'a>(dialog: Dialog<'a, Message>) -> Element<'a, Message> {
    let header = column![
        row![
            container(heading(styled(dialog.title, Type::HeadlineSmall)))
                .width(Fill)
                .align_x(dir::horizontal_start()),
            component::tip(
                button::icon_button(Icon::Close).on_press(dialog.on_close.clone()),
                labels::get().close,
            ),
        ]
        .align_y(Center),
        component::tabs(dialog.tabs),
    ]
    .spacing(12);
    let mut content = component::scroll(container(dialog.content).padding(sides(16.0, 8.0)));
    if let Some(id) = dialog.scroll {
        content = content.id(id);
    }
    let card = container(column![
        container(header).padding(sides(24.0, 0.0)),
        container(content).height(Fill),
        container(dialog.footer)
            .padding(sides(12.0, 16.0))
            .center_x(Fill),
    ])
    .width(Fill)
    .max_width(dialog.size.width)
    .height(Fill)
    .max_height(dialog.size.height)
    .style(style::dialog);
    let around = container(opaque(card))
        .padding(24)
        .center(Fill)
        .style(style::scrim);
    spoken(
        Meaning::covering(),
        opaque(mouse_area(around).on_press(dialog.on_close)),
    )
}

fn sides(top: f32, bottom: f32) -> Padding {
    Padding {
        top,
        right: 24.0,
        bottom,
        left: 24.0,
    }
}

pub fn note<'a, Message: 'a>(text: impl Into<String>) -> Element<'a, Message> {
    aligned(styled(text.into(), Type::BodyMedium).style(style::on_surface_variant))
}

/// What went wrong, which a screen reader says at once.
pub fn error<'a, Message: 'a>(text: impl Into<String>) -> Element<'a, Message> {
    let text = aligned(styled(text.into(), Type::BodyMedium).style(style::error_text));
    spoken(Meaning::new(Role::Alert), text)
}

pub fn footnote<'a, Message: 'a>(text: impl Into<String>) -> Element<'a, Message> {
    styled(text.into(), Type::BodySmall)
        .style(style::on_surface_variant)
        .into()
}

/// A setting with its title, and a note under it unless that is empty.
pub fn titled<'a, Message: 'a>(
    title: impl Into<String>,
    explanation: impl Into<String>,
) -> Element<'a, Message> {
    let explanation = explanation.into();
    let title = aligned(styled(title.into(), Type::BodyLarge));
    if explanation.is_empty() {
        return title;
    }
    column![title, note(explanation)]
        .spacing(2)
        .width(Fill)
        .into()
}

pub fn switch_row<'a, Message: 'a>(
    title: impl Into<String>,
    explanation: impl Into<String>,
    on: bool,
    toggled: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    switch_row_maybe(title, explanation, on, Some(toggled))
}

/// A switch that can't be moved without `toggled`.
pub fn switch_row_maybe<'a, Message: 'a>(
    title: impl Into<String>,
    explanation: impl Into<String>,
    on: bool,
    toggled: Option<impl Fn(bool) -> Message + 'a>,
) -> Element<'a, Message> {
    let title = title.into();
    let switch = toggler(on)
        .on_toggle_maybe(toggled)
        .size(28)
        .style(style::switch);
    row![
        titled(title.clone(), explanation),
        spoken(Meaning::hint(title), switch),
    ]
    .spacing(16)
    .align_y(Center)
    .into()
}

/// A setting over the field that sets it.
pub fn field_row<'a, Message: 'a>(
    title: impl Into<String>,
    explanation: impl Into<String>,
    field: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![titled(title, explanation), field.into()]
        .spacing(6)
        .into()
}

/// A number to set by sliding.
#[derive(Debug, Clone, PartialEq)]
pub struct Amount {
    pub title: String,
    pub note: String,
    /// The value as the person reads it.
    pub shown: String,
    pub value: f32,
    pub range: RangeInclusive<f32>,
    pub step: f32,
}

pub fn slider_row<'a, Message: Clone + 'a>(
    amount: Amount,
    changed: impl Fn(f32) -> Message + 'a,
    released: Message,
) -> Element<'a, Message> {
    let slider = slider(amount.range, amount.value, changed)
        .step(amount.step)
        .on_release(released)
        .height(style::SLIDER_HEIGHT)
        .style(|theme: &Theme, status| {
            style::slider(Backdrop::ContainerHigh.color(&Scheme::of(theme)))(theme, status)
        });
    let meaning = Meaning::new(Role::Slider)
        .label(amount.title.clone())
        .value(amount.shown.clone());
    let shown = styled(amount.shown, Type::LabelLarge).style(style::on_surface_variant);
    Element::from(Fold::slider([
        titled(amount.title, amount.note),
        shown.into(),
        spoken(meaning, slider),
    ]))
}

/// System, light and dark, called `words` in this order. Where they don't fit, they are icons that say their words in tooltips.
pub fn appearance_row<'a, Message: Clone + 'a>(
    now: Appearance,
    words: [String; 3],
    picked: impl Fn(Appearance) -> Message + 'a,
) -> Element<'a, Message> {
    let around = 2.0 * 16.0 + button::Size::Small.icon() + 8.0;
    let widths = words
        .each_ref()
        .map(|word| measure(word, Type::LabelLarge) + around);
    let room = widths.iter().sum::<f32>() + 2.0 * component::CONNECTED_GAP;
    let choices = [
        (Icon::Settings, Appearance::System),
        (Icon::LightMode, Appearance::Light),
        (Icon::DarkMode, Appearance::Dark),
    ];
    responsive(move |size| {
        let has_room = size.width >= room.ceil();
        let buttons = choices.iter().zip(&words).map(|(&(glyph, value), word)| {
            let button = if has_room {
                button::with_icon(Kind::Tonal, glyph, word.clone())
            } else {
                button::icon_button(glyph).kind(Kind::Tonal)
            };
            let button = button.selected(now == value).on_press(picked(value));
            (button, (!has_room).then(|| word.clone().into()))
        });
        container(component::connected_with_tips(buttons.collect()))
            .width(Fill)
            .align_x(dir::horizontal_start())
            .into()
    })
    .height(Length::Fixed(button::Size::Small.height()))
    .into()
}

/// The app's `own` colors and [`ACCENTS`], with the one in use ringed. The person's pick comes as `#RRGGBB`.
/// Of two that look the same only the first is there.
pub fn accent_row<'a, Message: Clone + 'a>(
    own: &[Color],
    now: Color,
    picked: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let colors = accents(own);
    let chosen = colors.iter().position(|&color| alike(color, now));
    let swatches = colors
        .iter()
        .enumerate()
        .map(|(at, &color)| accent_swatch(color, chosen == Some(at), picked(color_to_hex(color))));
    dir::wrapping(swatches, 3.0)
}

fn accents(own: &[Color]) -> Vec<Color> {
    let mut colors: Vec<Color> = Vec::new();
    for &color in own.iter().chain(&ACCENTS) {
        if !colors.iter().any(|&other| alike(color, other)) {
            colors.push(color);
        }
    }
    colors
}

fn alike(one: Color, other: Color) -> bool {
    let (one, other) = (one.into_rgba8(), other.into_rgba8());
    one.iter()
        .zip(other)
        .all(|(one, other)| one.abs_diff(other) <= 4)
}

fn accent_swatch<'a, Message: Clone + 'a>(
    color: Color,
    chosen: bool,
    message: Message,
) -> Element<'a, Message> {
    let dot = container(space().width(24).height(24)).style(move |theme: &Theme| {
        let scheme = Scheme::of(theme);
        let (ring, width) = if chosen {
            (scheme.on_surface, 3.0)
        } else {
            (scheme.outline_variant, 1.0)
        };
        container::Style {
            background: Some(color.into()),
            border: iced::Border {
                color: ring,
                width,
                radius: shape::FULL.into(),
            },
            ..container::Style::default()
        }
    });
    let swatch = button::custom(Kind::Standard, dot)
        .size(button::Size::ExtraSmall)
        .marked(chosen)
        .width(36)
        .on_press(message);
    component::tip(swatch, color_to_hex(color))
}

#[cfg(test)]
mod tests {
    use iced_test::simulator;

    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Message {
        Switched(bool),
        Slid(f32),
        Released,
        Looks(Appearance),
        Picked(String),
        Tab,
        Closed,
    }

    fn words() -> [String; 3] {
        ["Follow the system", "Light", "Dark"].map(String::from)
    }

    fn page<'a>() -> Element<'a, Message> {
        dialog(Dialog {
            title: "Settings".into(),
            tabs: vec![Tab {
                label: "Look",
                icon: None,
                selected: true,
                on_press: Message::Tab,
            }],
            content: crate::column![
                appearance_row(Appearance::Light, words(), Message::Looks),
                accent_row(&[Color::BLACK], ACCENTS[1], Message::Picked),
                switch_row("Move", "Things slide in", true, Message::Switched),
                error("No room on the disk"),
            ]
            .spacing(12)
            .into(),
            footer: footnote("app 1.2.3"),
            on_close: Message::Closed,
            size: Size::new(520.0, 600.0),
            scroll: None,
        })
    }

    fn at(width: f32, height: f32) -> iced_test::Simulator<'static, Message> {
        let size = Size::new(width, height);
        iced_test::Simulator::with_size(iced::Settings::default(), size, page())
    }

    #[test]
    fn colors_that_look_the_same_are_there_once() {
        assert_eq!(accents(&[]), ACCENTS);
        let teal = Color::from_rgb8(0x00, 0x87, 0x7a);
        let colors = accents(&[teal]);
        assert_eq!(colors.len(), ACCENTS.len());
        assert_eq!(colors[0], teal);
        assert!(!colors.contains(&ACCENTS[1]));
    }

    #[test]
    fn a_click_beside_the_dialog_closes_it() {
        let mut roomy = at(1000.0, 800.0);
        for (x, y) in [(500.0, 400.0), (245.0, 105.0), (30.0, 400.0)] {
            roomy.point_at(iced::Point::new(x, y));
            let _ = roomy.simulate(iced_test::simulator::click());
        }
        let told: Vec<_> = roomy.into_messages().collect();
        assert_eq!(told, [Message::Closed]);
    }

    #[test]
    fn it_fits_a_small_window() {
        let mut small = at(360.0, 300.0);
        assert!(small.find("app 1.2.3").is_ok());
        assert!(small.find("Dark").is_err(), "the words don't fit");
        let mut roomy = at(1000.0, 800.0);
        let _ = roomy.click("Dark").expect("the words fit");
        let told: Vec<_> = roomy.into_messages().collect();
        assert_eq!(told, [Message::Looks(Appearance::Dark)]);
    }

    #[test]
    fn a_slider_tells_its_values_and_its_end() {
        let amount = Amount {
            title: "Corners".into(),
            note: String::new(),
            shown: "8".into(),
            value: 8.0,
            range: 0.0..=32.0,
            step: 1.0,
        };
        let mut row = simulator(slider_row(amount, Message::Slid, Message::Released));
        row.point_at(iced::Point::new(1024.0 - 80.0, 15.0));
        let _ = row.simulate(iced_test::simulator::click());
        let told: Vec<_> = row.into_messages().collect();
        assert_eq!(told, [Message::Slid(16.0), Message::Released]);
    }

    #[test]
    fn a_slider_goes_below_its_title_on_a_phone() {
        let amount = Amount {
            title: "Corners of the dialogs".into(),
            note: String::new(),
            shown: "8".into(),
            value: 8.0,
            range: 0.0..=32.0,
            step: 1.0,
        };
        let size = Size::new(300.0, 200.0);
        let row = slider_row(amount, Message::Slid, Message::Released);
        let mut row = iced_test::Simulator::with_size(iced::Settings::default(), size, row);
        row.point_at(iced::Point::new(150.0, 24.0 + 8.0 + 14.0));
        let _ = row.simulate(iced_test::simulator::click());
        let told: Vec<_> = row.into_messages().collect();
        assert_eq!(told, [Message::Slid(16.0), Message::Released]);
    }
}
