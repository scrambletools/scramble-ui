set -euo pipefail
f=vendor/winit/src/platform_impl/macos
sw_vers
cat >vendor/winit/examples/window.rs.trial <<'R'
extern "C" { fn cursor_trial(); }
fn main() {
    let _event_loop = winit::event_loop::EventLoop::new().unwrap();
    unsafe { cursor_trial() };
    println!("TRIAL PASSED");
}
R
run() { (cd vendor/winit; cp examples/window.rs.trial examples/child_window.rs; cargo run --example child_window "$@"; git checkout -q examples) | tee out.txt; grep -q 'TRIAL PASSED' out.txt; }
names='_wantsKeyDownForEvent|_helpCursor|_zoom(In|Out)Cursor|_windowResize|busyButClickable|HIServices.framework|CGSSetWindow|CGSMain'
app() { (cd vendor/winit; cargo build --release --example window "$@"); strings -a vendor/winit/target/release/examples/window | grep -oE "$names" | sort | uniq -c || true; }
echo "== feature on"
cat .trial/cursor_test.rs >>$f/cursor.rs; run --features macos-public-api
git checkout $f; app --features macos-public-api | tee on.txt; test ! -s on.txt
echo "== feature off"
app; cat .trial/cursor_test.rs >>$f/cursor.rs; run; grep -o 'CURSOR .*' out.txt >off.txt
echo "== main"
git checkout ccc437c -- vendor/winit; cat .trial/cursor_test.rs >>$f/cursor.rs
sed -i '' 's/if !cfg!(feature = "macos-public-api")/if true/' $f/cursor.rs
run; grep -o 'CURSOR .*' out.txt >main.txt
test $(wc -l <main.txt) = 36; diff off.txt main.txt; echo "off equals main"
