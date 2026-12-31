//! What a screen reader is told of the shared controls.

use iced::widget::{checkbox, column, container, slider, text, text_input, toggler};
use iced::{Element, Font, Size, Theme};
use iced_test::core::renderer::Headless;
use iced_test::runtime::user_interface::{Cache, UserInterface};
use scramble_ui::spoken::{Heard, Listener, Meaning, Role, Said, spoken};
use scramble_ui::{Icon, component, dropdown, icon_button};

const SCREEN: Size = Size::new(400.0, 300.0);

fn hear(view: Element<'_, ()>) -> Heard {
    let mut renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
        Font::DEFAULT,
        16.0.into(),
        Some("tiny-skia"),
    ))
    .expect("a renderer");
    let mut interface: UserInterface<'_, (), Theme, iced::Renderer> =
        UserInterface::build(view, SCREEN, Cache::default(), &mut renderer);
    let mut listener = Listener::default();
    interface.operate(&renderer, &mut listener);
    listener.finish()
}

fn told(view: Element<'_, ()>) -> Vec<(Role, String)> {
    let said = hear(view).said.into_iter();
    said.map(|said| (said.role, said.label)).collect()
}

fn only(view: Element<'_, ()>) -> Said {
    let mut heard = hear(view);
    assert_eq!(heard.said.len(), 1, "{:?}", heard.said);
    heard.said.remove(0)
}

fn is(role: Role, label: &str) -> (Role, String) {
    (role, label.to_owned())
}

#[test]
fn an_icon_button_is_called_what_its_tooltip_says() {
    let said = only(component::tool(Icon::Close, "Close", Some(())));
    assert_eq!((said.role, said.label.as_str()), (Role::Button, "Close"));
    assert!(said.enabled);
    assert_eq!(said.selected, None);
    assert!(!only(component::tool(Icon::Close, "Close", None)).enabled);
    let said = only(component::toggle_tool(Icon::Close, "Bold", true, ()));
    assert_eq!(said.selected, Some(true));
}

#[test]
fn a_button_with_text_keeps_it_beside_a_tooltip() {
    let button = scramble_ui::button(scramble_ui::button::Kind::Text, "Save").on_press(());
    assert_eq!(
        told(component::tip(button, "Ctrl+S")),
        [is(Role::Button, "Save")]
    );
}

#[test]
fn an_unnamed_button_is_still_there() {
    assert_eq!(
        told(icon_button(Icon::Close).on_press(()).into()),
        [is(Role::Button, "")]
    );
    let named = icon_button(Icon::Close).named("Close").on_press(());
    assert_eq!(told(named.into()), [is(Role::Button, "Close")]);
}

#[test]
fn controls_say_what_they_are_and_how_they_are_set() {
    let said = only(checkbox(true).label("Wi-Fi").on_toggle(|_| ()).into());
    assert_eq!((said.role, said.selected), (Role::Checkbox, Some(true)));
    let said = only(toggler(false).label("Sound").into());
    assert_eq!(
        (said.role, said.selected, said.enabled),
        (Role::Switch, Some(false), false)
    );
    let said = only(text_input("Name", "Ada").on_input(|_| ()).into());
    assert_eq!(
        (said.role, said.label.as_str(), said.value.as_str()),
        (Role::Field, "Name", "Ada")
    );
    let paper = dropdown::pick(["A4", "Letter"], Some("A4"), |_| ()).tip("Paper");
    let said = only(paper.into());
    assert_eq!(
        (said.role, said.label.as_str(), said.value.as_str()),
        (Role::Choice, "Paper", "A4")
    );
    assert_eq!(said.open, Some(false));
}

#[test]
fn a_password_is_not_told() {
    let said = only(
        text_input("Password", "hunter2")
            .secure(true)
            .on_input(|_| ())
            .into(),
    );
    assert_eq!((said.role, said.value.as_str()), (Role::Password, ""));
}

#[test]
fn a_name_given_around_a_control_is_its_name() {
    let volume = slider(0..=10, 4u8, |_| ());
    let said = only(spoken(Meaning::new(Role::Slider).label("Volume"), volume));
    let level = said.level.expect("a level");
    assert_eq!(
        (said.label.as_str(), level.at, level.to),
        ("Volume", 4.0, 10.0)
    );
    let close = icon_button(Icon::Close).on_press(());
    let said = only(spoken(
        Meaning::button("Close"),
        container(close).padding(20),
    ));
    assert_eq!((said.label.as_str(), said.bounds.x), ("Close", 20.0));
}

#[test]
fn a_button_inside_a_row_that_is_one_is_told_of_too() {
    let row = scramble_ui::row![
        text("notes.txt"),
        component::tool(Icon::Close, "Delete", Some(())),
    ];
    let row = scramble_ui::button::custom(scramble_ui::button::Kind::Row, row).on_press(());
    assert_eq!(
        told(row.into()),
        [is(Role::Button, "notes.txt"), is(Role::Button, "Delete")]
    );
}

#[test]
fn a_dialog_is_all_there_is_while_it_is_open() {
    let page = column![text("Page"), icon_button(Icon::Close).on_press(())];
    let actions = vec![
        scramble_ui::button(scramble_ui::button::Kind::Text, "Cancel")
            .on_press(())
            .into(),
    ];
    let dialog = component::dialog(page, None, "Sure?", "It goes away.", actions);
    assert_eq!(
        told(dialog),
        [
            is(Role::Heading, "Sure?"),
            is(Role::Text, "It goes away."),
            is(Role::Button, "Cancel")
        ]
    );
}

#[test]
fn what_is_scrolled_away_is_told_at_the_edge_and_can_be_brought_back() {
    let rows = (0..30)
        .map(|row| component::list_row(None, format!("Row {row}"), 0.0, false, Some(())).into());
    let mut heard = hear(
        component::scroll(iced::widget::Column::with_children(rows))
            .height(200)
            .into(),
    );
    assert_eq!(heard.said.len(), 30);
    heard.recognize(&[], &mut 0);
    let (first, last) = (heard.said[0].id, heard.said[29].id);
    assert!(heard.middle(first, SCREEN).is_some() && heard.reveal(first).is_some());
    assert!(heard.middle(last, SCREEN).is_none() && heard.reveal(last).is_some());
    assert_eq!(heard.placed(29, SCREEN).y, 199.0);
}

#[test]
fn a_thing_keeps_its_id_when_it_moves_or_changes_its_words() {
    let mut next = 0;
    let mut before = hear(column![text("One"), text("Two")].into());
    before.recognize(&[], &mut next);
    let mut after = hear(column![text("New"), text("One"), text("Two")].into());
    after.recognize(&before.said, &mut next);
    assert_eq!(after.said[1].id, before.said[0].id);
    assert_eq!(after.said[2].id, before.said[1].id);
    assert_eq!(next, 3);
}

#[test]
fn settings_are_called_what_their_titles_say() {
    use scramble_ui::settings::{Amount, slider_row, switch_row};
    let row = switch_row("Animations", "Things slide in", true, |_| ());
    assert_eq!(
        told(row),
        [
            is(Role::Text, "Animations"),
            is(Role::Text, "Things slide in"),
            is(Role::Switch, "Animations"),
        ]
    );
    let amount = Amount {
        title: "Corners".into(),
        note: String::new(),
        shown: "8 px".into(),
        value: 8.0,
        range: 0.0..=32.0,
        step: 1.0,
    };
    let said = hear(slider_row(amount, |_| (), ())).said.pop();
    let said = said.expect("a slider");
    assert_eq!(
        (said.role, said.label.as_str(), said.value.as_str()),
        (Role::Slider, "Corners", "8 px")
    );
}
