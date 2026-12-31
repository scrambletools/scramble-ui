//! `open link ADDRESS`, `open path PATH` or `open show PATH`.

use futures_executor::block_on;
use scramble_system::links;

fn main() -> Result<(), String> {
    let mut words = std::env::args().skip(1);
    let how = words.next().unwrap_or_default();
    let what = words.next().unwrap_or_default();
    match how.as_str() {
        "link" => block_on(links::open(what)),
        "path" => block_on(links::open_path(what.into())),
        "show" => block_on(links::show(what.into())),
        _ => Err("link, path or show?".to_owned()),
    }
}
