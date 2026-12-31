//! Keeps the screen on until it reads a line, and says whether the app may use the camera and the like.

use scramble_system::awake::{Awake, hold};
use scramble_system::permissions::{Permission, state};

fn main() {
    let held = hold(Awake::Screen, "tools.scramble.sample", "Testing the screen");
    println!("held {}", held.is_ok());
    let _ = std::io::stdin().read_line(&mut String::new());
    drop(held);
    for one in [
        Permission::Camera,
        Permission::Microphone,
        Permission::Notifications,
    ] {
        println!("{one:?} {:?}", state(&[one]));
    }
    let _ = std::io::stdin().read_line(&mut String::new());
}
