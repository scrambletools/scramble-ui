set -euo pipefail
f=vendor/winit/src/platform_impl/macos
sw_vers
run() { (cd vendor/winit; cargo test --lib "$@" -- --nocapture --test-threads=1 trial) | tee out.txt; grep -q '1 passed' out.txt; }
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
