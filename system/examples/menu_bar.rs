//! Shows menus on a Mac, says what the person chooses, and then has other words in them.

#[cfg(target_os = "macos")]
fn main() {
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use scramble_system::menu_bar::{
        About, Choice, Item, Key, Kind, Menu, System, keys, on_chosen, show,
    };

    fn menus(more: bool) -> Vec<Menu> {
        let about = About {
            name: Some("Sample".into()),
            version: Some("4.5.6".into()),
            copyright: Some("Nobody's".into()),
        };
        let mut files = vec![Choice::new("recent:/a & b", "a & b").into()];
        if more {
            files.push(Choice::new("recent:/c", "c").into());
        }
        vec![
            Menu::new(
                "Sample",
                vec![
                    Item::About("About Sample".into(), about),
                    Item::Line,
                    Menu::new("Services", vec![]).kind(Kind::Services).into(),
                    Item::System(System::HideOthers, "Hide Others".into()),
                    Choice::new("end", "Quit Sample")
                        .key(Key::command('q'))
                        .into(),
                ],
            ),
            Menu::new(
                if more { "Files" } else { "File" },
                vec![
                    Choice::new("open", if more { "Open Again" } else { "Open" })
                        .key(Key::command('o').shift())
                        .into(),
                    Choice::new("off", "Off").enabled_if(more).into(),
                    Choice::new("checked", "Checked")
                        .checked_if(more)
                        .key(keys::function(5).map(Key::new))
                        .into(),
                    Menu::new("Recent", files).into(),
                ],
            ),
            Menu::new("View", vec![Choice::new("log", "Log").into()]),
            Menu::new(
                "Window",
                vec![Item::System(System::Minimize, "Minimize".into())],
            )
            .kind(Kind::Window),
            Menu::new("Help", vec![Choice::new("site", "Website").into()]).kind(Kind::Help),
        ]
    }

    on_chosen(|id| {
        println!("{id}");
        if id == "end" {
            std::process::exit(0);
        }
        show(&menus(true));
    });
    show(&menus(false));
    let app = NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap());
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    println!("shown");
    app.run();
}

#[cfg(not(target_os = "macos"))]
fn main() {}
