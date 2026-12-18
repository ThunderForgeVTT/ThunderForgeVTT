//! The adapter's contract: the binding holds, rotation rewraps. The crypto
//! itself is `mbr-seal`'s, with its own known-answer tests.

use mbr_seal::{ExposeSecret as _, KeyRing, MasterKey};

use super::*;

fn sealer() -> MbrSealer {
    MbrSealer::with_key(1, [1u8; 32])
}

fn binding(user: Uuid, kind: &str) -> Binding<'_> {
    Binding::credential(kind, user)
}

#[test]
fn a_sealed_value_opens_for_its_binding_and_hides_the_value() {
    let s = sealer();
    let user = Uuid::now_v7();
    let blob = s
        .seal(
            &binding(user, "dndbeyond_session"),
            &SecretString::from("cobalt-cookie-value"),
        )
        .unwrap();
    assert!(!blob.windows(6).any(|w| w == b"cobalt"));
    let back = s.open(&binding(user, "dndbeyond_session"), &blob).unwrap();
    assert_eq!(back.expose_secret(), "cobalt-cookie-value");
}

#[test]
fn a_blob_moved_to_another_user_kind_or_table_is_tampered() {
    let s = sealer();
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let blob = s
        .seal(&binding(a, "dndbeyond_session"), &SecretString::from("x"))
        .unwrap();
    assert_eq!(
        s.open(&binding(b, "dndbeyond_session"), &blob).unwrap_err(),
        SealError::Tampered
    );
    assert_eq!(
        s.open(&binding(a, "other_kind"), &blob).unwrap_err(),
        SealError::Tampered
    );
    let other_table = Binding {
        table: "elsewhere",
        kind: "dndbeyond_session",
        user_id: a,
    };
    assert_eq!(
        s.open(&other_table, &blob).unwrap_err(),
        SealError::Tampered
    );
}

#[test]
fn a_flipped_byte_is_refused_and_garbage_is_malformed() {
    let s = sealer();
    let user = Uuid::now_v7();
    let b = binding(user, "dndbeyond_session");
    let mut blob = s.seal(&b, &SecretString::from("value")).unwrap();
    let last = blob.len() - 1;
    blob[last] ^= 1;
    assert_eq!(s.open(&b, &blob).unwrap_err(), SealError::Tampered);
    assert_eq!(s.open(&b, b"v1.abc.def").unwrap_err(), SealError::Malformed);
}

#[test]
fn rotation_rewraps_and_old_values_keep_opening() {
    let old = sealer();
    let user = Uuid::now_v7();
    let b = binding(user, "dndbeyond_session");
    let blob = old.seal(&b, &SecretString::from("keep me")).unwrap();
    assert_eq!(old.key_version(&blob).unwrap(), 1);

    let new = MbrSealer::new(
        KeyRing::new(2, MasterKey::from_bytes([2u8; 32]))
            .with_retired(1, MasterKey::from_bytes([1u8; 32]))
            .unwrap(),
    );
    assert_eq!(new.primary_version(), 2);
    assert_eq!(new.open(&b, &blob).unwrap().expose_secret(), "keep me");
    let rewrapped = new.rewrap(&b, &blob).unwrap();
    assert_eq!(new.key_version(&rewrapped).unwrap(), 2);
    assert_eq!(new.open(&b, &rewrapped).unwrap().expose_secret(), "keep me");

    let only_new = MbrSealer::with_key(2, [2u8; 32]);
    assert_eq!(
        only_new.open(&b, &blob).unwrap_err(),
        SealError::UnknownKeyVersion(1)
    );
}

#[test]
fn debug_never_carries_the_key() {
    let shown = format!("{:?}", sealer());
    assert!(
        !shown.contains("0101") && !shown.contains("[1, 1"),
        "{shown}"
    );
}

#[test]
fn the_hint_shows_at_most_four() {
    let hint = masked_hint(&SecretString::from("a".repeat(40) + "WXYZ"));
    assert!(hint.ends_with("WXYZ"), "{hint}");
    assert!(!hint.contains("aaaa"));
}
