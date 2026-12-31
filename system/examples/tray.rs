//! Shows an icon with a menu, and says what the person chooses.

use scramble_system::tray::{Icon, Item, Picture, Tray};

fn icon(title: &str) -> Icon {
    let picture = |size: u32| Picture {
        width: size,
        height: size,
        pixels: [200, 40, 120, 255].repeat((size * size) as usize),
    };
    Icon {
        id: "tools.scramble.sample".into(),
        title: title.into(),
        tip: format!("{title} here"),
        pictures: vec![picture(16), picture(32)],
        theme_icon: None,
        symbol: std::env::args().nth(1),
        menu: vec![
            Item::new("change", "Change & go on"),
            Item::new("off", "Off").enabled_if(false),
            Item::Line,
            Item::new("end", "End"),
        ],
    }
}

fn main() {
    let (sender, chosen) = std::sync::mpsc::channel();
    let mut tray = Tray::show(icon("Scramble one"), move |what| {
        let _ = sender.send(what);
    })
    .unwrap();
    let said = std::thread::spawn(move || {
        println!("shown");
        for what in chosen {
            println!("{what:?}");
            match what {
                scramble_system::tray::Chosen::Item(id) if id == "end" => break,
                _ => tray.change(icon("Scramble two")),
            }
        }
        drop(tray);
        std::thread::sleep(std::time::Duration::from_secs(1));
        std::process::exit(0);
    });
    #[cfg(target_os = "macos")]
    objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap()).run();
    let _ = said.join();
}
