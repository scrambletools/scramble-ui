//! cargo test -p scramble-control --features chat --test keychain -- --ignored

use scramble_control::chat::keys;

#[test]
#[ignore = "uses the system keychain"]
fn keys_are_kept_read_and_removed() {
    let (service, id) = ("scramble-control-test", "keychain-round-trip");
    keys::delete(service, id).unwrap();
    assert_eq!(keys::get(service, id).unwrap(), None);
    keys::set(service, id, "first").unwrap();
    assert_eq!(keys::get(service, id).unwrap().as_deref(), Some("first"));
    keys::set(service, id, "second").unwrap();
    assert_eq!(keys::get(service, id).unwrap().as_deref(), Some("second"));
    keys::delete(service, id).unwrap();
    assert_eq!(keys::get(service, id).unwrap(), None);
    keys::delete(service, id).unwrap();
}
