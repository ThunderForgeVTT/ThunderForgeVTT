use super::*;
use secrecy::ExposeSecret as _;
use std::collections::HashMap;

const KEY1: &str = "0101010101010101010101010101010101010101010101010101010101010101";
const KEY2: &str = "0202020202020202020202020202020202020202020202020202020202020202";

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| map.get(k).cloned()
}

fn sealer(pairs: &[(&str, &str)]) -> StopgapSealer {
    StopgapSealer::new(MasterKeys::from_lookup(env(pairs)).unwrap().unwrap())
}

fn binding(user: Uuid, kind: &str) -> Binding<'_> {
    Binding {
        table: "user_credentials",
        kind,
        user_id: user,
    }
}

#[test]
fn a_sealed_value_opens_for_its_binding() {
    let s = sealer(&[("MASTER_KEY", KEY1)]);
    let user = Uuid::now_v7();
    let blob = s
        .seal(
            &binding(user, "dndbeyond_session"),
            &SecretString::from("cobalt-cookie-value"),
        )
        .unwrap();
    assert!(blob.starts_with(b"tfs0"));
    assert!(!blob.windows(6).any(|w| w == b"cobalt"));
    let back = s.open(&binding(user, "dndbeyond_session"), &blob).unwrap();
    assert_eq!(back.expose_secret(), "cobalt-cookie-value");
}

#[test]
fn two_seals_of_one_value_differ() {
    let s = sealer(&[("MASTER_KEY", KEY1)]);
    let user = Uuid::now_v7();
    let b = binding(user, "dndbeyond_session");
    let one = s.seal(&b, &SecretString::from("same")).unwrap();
    let two = s.seal(&b, &SecretString::from("same")).unwrap();
    assert_ne!(one, two);
}

#[test]
fn a_blob_moved_to_another_user_kind_or_table_is_tampered() {
    let s = sealer(&[("MASTER_KEY", KEY1)]);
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
fn a_flipped_byte_is_tampered() {
    let s = sealer(&[("MASTER_KEY", KEY1)]);
    let user = Uuid::now_v7();
    let b = binding(user, "dndbeyond_session");
    let blob = s.seal(&b, &SecretString::from("value")).unwrap();
    for i in [HEADER_LEN, HEADER_LEN + 20, blob.len() - 1] {
        let mut bad = blob.clone();
        bad[i] ^= 1;
        assert_eq!(
            s.open(&b, &bad).unwrap_err(),
            SealError::Tampered,
            "byte {i}"
        );
    }
}

#[test]
fn unknown_formats_and_versions_are_refused() {
    let s = sealer(&[("MASTER_KEY", KEY1)]);
    let user = Uuid::now_v7();
    let b = binding(user, "dndbeyond_session");
    assert_eq!(s.open(&b, b"").unwrap_err(), SealError::Malformed);
    assert_eq!(s.open(&b, b"v1.abc.def").unwrap_err(), SealError::Malformed);
    let mut blob = s.seal(&b, &SecretString::from("v")).unwrap();
    blob[4..8].copy_from_slice(&9u32.to_be_bytes());
    assert_eq!(
        s.open(&b, &blob).unwrap_err(),
        SealError::UnknownKeyVersion(9)
    );
    assert_eq!(s.open(&b, &blob[..20]).unwrap_err(), SealError::Malformed);
}

#[test]
fn rotation_rewraps_and_old_values_keep_opening() {
    let old = sealer(&[("MASTER_KEY", KEY1)]);
    let user = Uuid::now_v7();
    let b = binding(user, "dndbeyond_session");
    let blob = old.seal(&b, &SecretString::from("keep me")).unwrap();
    assert_eq!(old.key_version(&blob).unwrap(), 1);

    let new = sealer(&[
        ("MASTER_KEY", KEY2),
        ("MASTER_KEY_VERSION", "2"),
        ("MASTER_KEY_V1", KEY1),
    ]);
    assert_eq!(new.primary_version(), 2);
    assert_eq!(new.open(&b, &blob).unwrap().expose_secret(), "keep me");

    let rewrapped = new.rewrap(&b, &blob).unwrap();
    assert_eq!(new.key_version(&rewrapped).unwrap(), 2);
    // Only the wrapped data key changed: the ciphertext is the same bytes.
    assert_eq!(rewrapped[BODY_START..], blob[BODY_START..]);
    assert_eq!(new.open(&b, &rewrapped).unwrap().expose_secret(), "keep me");
    // A ring without the old key cannot read what it never rewrapped.
    let only_new = sealer(&[("MASTER_KEY", KEY2), ("MASTER_KEY_VERSION", "2")]);
    assert_eq!(
        only_new.open(&b, &blob).unwrap_err(),
        SealError::UnknownKeyVersion(1)
    );
}

#[test]
fn the_master_key_is_read_like_mbr_seal_reads_it() {
    assert!(MasterKeys::from_lookup(env(&[])).unwrap().is_none());
    assert!(MasterKeys::from_lookup(env(&[("MASTER_KEY", "abc")])).is_err());
    assert!(MasterKeys::from_lookup(env(&[("MASTER_KEY", &"zz".repeat(32))])).is_err());
    let b64 = base64::engine::general_purpose::STANDARD.encode([3u8; 32]);
    assert!(
        MasterKeys::from_lookup(env(&[("MASTER_KEY_BASE64", &b64)]))
            .unwrap()
            .is_some()
    );
    let dir = std::env::temp_dir().join(format!("tf-master-{}", Uuid::now_v7()));
    std::fs::write(&dir, format!("{KEY1}\n")).unwrap();
    let from_file =
        MasterKeys::from_lookup(env(&[("MASTER_KEY_FILE", dir.to_str().unwrap())])).unwrap();
    std::fs::remove_file(&dir).ok();
    assert_eq!(from_file.unwrap().primary, 1);
}

#[test]
fn errors_and_debug_never_carry_key_or_value() {
    let keys = MasterKeys::from_lookup(env(&[("MASTER_KEY", KEY1)]))
        .unwrap()
        .unwrap();
    let shown_keys = format!("{keys:?}");
    let shown = format!("{shown_keys} {:?}", StopgapSealer::new(keys));
    assert!(!shown.contains("0101"), "{shown}");
    let err = MasterKeys::from_lookup(env(&[("MASTER_KEY", "not-hex-secret-value")])).unwrap_err();
    assert!(!err.contains("not-hex-secret-value"), "{err}");
}

#[test]
fn the_hint_shows_at_most_four_and_a_quarter() {
    assert_eq!(masked_hint(&SecretString::from("abc")), "••••");
    assert_eq!(masked_hint(&SecretString::from("abcdefgh")), "••••gh");
    assert_eq!(
        masked_hint(&SecretString::from("a".repeat(40) + "WXYZ")),
        "••••WXYZ"
    );
}
