//! `cargo test -p scramble-system --all-features --test secrets -- --ignored`
#![cfg(feature = "secrets")]

use scramble_system::secrets::Secrets;

const PLACE: Secrets = Secrets {
    service: "scramble-system-test",
    key: "",
    file: "",
};

#[test]
#[ignore = "uses the system's own store"]
fn secrets_are_kept_read_and_removed() {
    let name = "round-trip";
    PLACE.delete(name).unwrap();
    assert_eq!(PLACE.get(name).unwrap(), None);
    for secret in ["first", "påsswörd"] {
        PLACE.set(name, secret).unwrap();
        assert_eq!(PLACE.get(name).unwrap().as_deref(), Some(secret));
    }
    PLACE.delete(name).unwrap();
    assert_eq!(PLACE.get(name).unwrap(), None);
    PLACE.delete(name).unwrap();
}
