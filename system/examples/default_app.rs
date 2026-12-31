//! Asks to open `.scrambletest` files, and says at the start and after each line how many types are the app's.
use scramble_system::default_app::Opener;

fn main() {
    let opener = Opener {
        entry: "tools.scramble.test",
        registered: "Scramble test",
        mime_types: vec!["application/x-scrambletest"],
        content_types: vec!["tools.scramble.test.kind"],
        extensions: vec!["scrambletest"],
    };
    println!("{:?}", opener.share());
    println!("{:?}", futures_executor::block_on(opener.ask()));
    for _ in std::io::stdin().lines() {
        println!("{:?}", opener.share());
    }
}
