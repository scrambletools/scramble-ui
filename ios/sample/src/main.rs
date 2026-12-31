#[cfg(target_os = "ios")]
#[path = "../../../android/sample/src/lib.rs"]
mod sample;

fn main() {
    #[cfg(target_os = "ios")]
    sample::main();
}
