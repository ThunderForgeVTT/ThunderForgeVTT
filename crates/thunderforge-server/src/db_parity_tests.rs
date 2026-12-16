//! Spec 109 (T003, research R8): what a value looks like on the way in and
//! out of Postgres, pinned before the driver changes.
//!
//! Each test is a fixed table of expectations plus a round trip through the
//! driver. Only the round-trip helpers (`roundtrip` below) know which driver
//! that is: the cutover rewrites them and leaves every expectation as it is,
//! so these tests passing on both sides is what "the same" means for types.

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};

/// `None` when no test database is reachable: these tests then skip.
fn database() -> Option<()> {
    crate::test_support::try_test_database_url().map(|_| ())
}

/// The labels each Postgres enum holds, in declaration order. A migration
/// that adds a label changes this table on purpose.
const ENUM_LABELS: &[(&str, &[&str])] = &[
    ("ActorImportKind", &["import", "rollback"]),
    ("CanvasImageAssetKind", &["Background", "Pasted"]),
    ("ContentOrigin", &["Authored", "Uploaded"]),
    ("DeltaForm", &["Changed", "Hidden", "Added"]),
    ("PauseRequestState", &["Pending", "Approved", "Declined"]),
    ("PauseTriggerKind", &["Takedown", "Operator", "AbuseReport"]),
    // No column of this type is read or written (its model field is
    // commented out); its mapping is still pinned below.
    ("PolicyEffect", &["Allow", "Deny"]),
    ("StagedState", &["pending", "adopted", "declined"]),
];

#[test]
fn every_postgres_enum_holds_the_labels_the_code_expects() {
    let Some(()) = database() else {
        return;
    };
    for (type_name, labels) in ENUM_LABELS {
        let found = roundtrip::enum_labels(type_name);
        assert_eq!(&found, labels, "labels of \"{type_name}\"");
    }
    let names = roundtrip::enum_type_names();
    let pinned: Vec<&str> = ENUM_LABELS.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, pinned, "an enum type was added or dropped");
}

/// Every Rust enum variant is its Postgres label, sent and read back.
#[tokio::test]
async fn every_rust_enum_variant_is_its_postgres_label_through_sqlx() {
    use crate::compendium::origin::ContentOrigin;
    use crate::db_types::{CanvasImageAssetKindEnum, PolicyEffectEnum};
    use crate::library::deltas::DeltaForm;
    use crate::play_pause::models::{PauseRequestState, PauseTriggerKind};
    use crate::sheet_import::ActorImportKind;
    use crate::staged_content::StagedState;
    use sqlx::Connection as _;

    let Some(url) = crate::test_support::try_test_database_url() else {
        return;
    };
    let mut conn = sqlx::PgConnection::connect(&url).await.expect("connects");

    macro_rules! sqlx_both_ways {
        ($ty:ty, $pg:literal, $($v:expr => $label:literal),+ $(,)?) => {$(
            let out: String = sqlx::query_scalar(concat!("SELECT ($1::\"", $pg, "\")::text"))
                .bind($v)
                .fetch_one(&mut conn)
                .await
                .expect(concat!("encodes ", $pg));
            assert_eq!(out, $label, "{} encodes {:?}", $pg, $v);
            let back: $ty = sqlx::query_scalar(concat!("SELECT $1::text::\"", $pg, "\""))
                .bind($label)
                .fetch_one(&mut conn)
                .await
                .expect(concat!("decodes ", $pg));
            assert_eq!(back, $v, "{} decodes {}", $pg, $label);
        )+};
    }

    sqlx_both_ways!(ActorImportKind, "ActorImportKind",
        ActorImportKind::Import => "import", ActorImportKind::Rollback => "rollback");
    sqlx_both_ways!(CanvasImageAssetKindEnum, "CanvasImageAssetKind",
        CanvasImageAssetKindEnum::Background => "Background", CanvasImageAssetKindEnum::Pasted => "Pasted");
    sqlx_both_ways!(ContentOrigin, "ContentOrigin",
        ContentOrigin::Authored => "Authored", ContentOrigin::Uploaded => "Uploaded");
    sqlx_both_ways!(DeltaForm, "DeltaForm",
        DeltaForm::Changed => "Changed", DeltaForm::Hidden => "Hidden", DeltaForm::Added => "Added");
    sqlx_both_ways!(PauseRequestState, "PauseRequestState",
        PauseRequestState::Pending => "Pending", PauseRequestState::Approved => "Approved",
        PauseRequestState::Declined => "Declined");
    sqlx_both_ways!(PauseTriggerKind, "PauseTriggerKind",
        PauseTriggerKind::Takedown => "Takedown", PauseTriggerKind::Operator => "Operator",
        PauseTriggerKind::AbuseReport => "AbuseReport");
    sqlx_both_ways!(StagedState, "StagedState",
        StagedState::Pending => "pending", StagedState::Adopted => "adopted",
        StagedState::Declined => "declined");
    // Unused by any column today; right here, so it is right when
    // something first uses it.
    sqlx_both_ways!(PolicyEffectEnum, "PolicyEffect",
        PolicyEffectEnum::Allow => "Allow", PolicyEffectEnum::Deny => "Deny");
}

#[test]
fn timestamps_come_back_to_the_microsecond() {
    let Some(()) = database() else {
        return;
    };
    let naive = NaiveDateTime::parse_from_str("2026-12-15 23:59:59.123456", "%Y-%m-%d %H:%M:%S%.f")
        .expect("a timestamp");
    assert_eq!(roundtrip::timestamp(naive), naive);
    // Far from now, both ways, and the epoch.
    for text in [
        "1970-01-01 00:00:00",
        "1901-06-01 12:00:00.000001",
        "2199-12-31 23:59:59.999999",
    ] {
        let t = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f").expect("a timestamp");
        assert_eq!(roundtrip::timestamp(t), t, "{text}");
    }
    let aware: DateTime<Utc> = naive.and_utc();
    assert_eq!(roundtrip::timestamptz(aware), aware);
    let day = NaiveDate::from_ymd_opt(2026, 2, 28).expect("a date");
    assert_eq!(roundtrip::date(day), day);
}

#[test]
fn json_comes_back_with_the_same_shape() {
    let Some(()) = database() else {
        return;
    };
    let value = serde_json::json!({
        "zeta": 1, "alpha": [1, 2.5, -3, null, true, "x"],
        "nested": { "b": { "deep": "é ✓ 🐉" }, "a": [] },
        "big": 9_007_199_254_740_993_i64, "empty": {}, "quote": "\"\\\n"
    });
    let back = roundtrip::jsonb(&value);
    assert_eq!(back, value);
    // What the API serialises from it: the value is a `serde_json::Map`
    // (sorted, no `preserve_order`), so clients see keys alphabetically,
    // whatever order Postgres stored them in. Pinned as it was before the
    // driver changed.
    assert_eq!(
        serde_json::to_string(&back).expect("serialises"),
        r#"{"alpha":[1,2.5,-3,null,true,"x"],"big":9007199254740993,"empty":{},"nested":{"a":[],"b":{"deep":"é ✓ 🐉"}},"quote":"\"\\\n","zeta":1}"#
    );
}

#[test]
fn numbers_bytes_and_text_arrays_come_back_exactly() {
    let Some(()) = database() else {
        return;
    };
    for n in [i64::MIN, -1, 0, 1, i64::MAX] {
        assert_eq!(roundtrip::int8(n), n);
    }
    for n in [i16::MIN, 0, i16::MAX] {
        assert_eq!(roundtrip::int2(n), n);
    }
    for x in [0.1_f32, -0.0, f32::MIN_POSITIVE, f32::MAX] {
        assert_eq!(roundtrip::float4(x).to_bits(), x.to_bits(), "{x}");
    }
    for x in [0.1_f64, 1e-300, f64::MAX, -2.5] {
        assert_eq!(roundtrip::float8(x).to_bits(), x.to_bits(), "{x}");
    }
    let bytes: Vec<u8> = vec![0x00, 0xff, b'\\', b'\'', 0x7f, 0x80];
    assert_eq!(roundtrip::bytea(&bytes), bytes);
    let texts = vec![
        String::new(),
        "a,b".to_owned(),
        "{x}".to_owned(),
        "\"q\"".to_owned(),
        "🐉".to_owned(),
    ];
    assert_eq!(roundtrip::text_array(&texts), texts);
    assert_eq!(roundtrip::text_array(&[]), Vec::<String>::new());
}

/// The driver-specific half: one value through sqlx on a connection of its
/// own (`test_support::db_sync`), sent as a parameter and read back.
mod roundtrip {
    use super::*;
    use crate::test_support::db_sync;

    pub fn enum_type_names() -> Vec<String> {
        db_sync(|c| {
            Box::pin(async move {
                sqlx::query_scalar(
                    "SELECT coalesce(array_agg(t.typname::text ORDER BY t.typname::text), '{}') \
                     FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace \
                     WHERE t.typtype = 'e' AND n.nspname = 'public'",
                )
                .fetch_one(c)
                .await
                .expect("enum names")
            })
        })
    }

    pub fn enum_labels(type_name: &str) -> Vec<String> {
        let sql = format!("SELECT enum_range(NULL::\"{type_name}\")::text[]");
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                    .fetch_one(c)
                    .await
                    .expect("enum labels")
            })
        })
    }

    macro_rules! scalar {
        ($name:ident, $cast:literal, $rust:ty) => {
            pub fn $name(v: $rust) -> $rust {
                db_sync(move |c| {
                    Box::pin(async move {
                        sqlx::query_scalar(concat!("SELECT $1::", $cast))
                            .bind(v)
                            .fetch_one(c)
                            .await
                            .expect(stringify!($name))
                    })
                })
            }
        };
    }
    scalar!(timestamp, "timestamp", NaiveDateTime);
    scalar!(timestamptz, "timestamptz", DateTime<Utc>);
    scalar!(date, "date", NaiveDate);
    scalar!(int8, "int8", i64);
    scalar!(int2, "int2", i16);
    scalar!(float4, "float4", f32);
    scalar!(float8, "float8", f64);

    pub fn jsonb(v: &serde_json::Value) -> serde_json::Value {
        let v = v.clone();
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar("SELECT $1::jsonb")
                    .bind(v)
                    .fetch_one(c)
                    .await
                    .expect("jsonb")
            })
        })
    }

    pub fn bytea(v: &[u8]) -> Vec<u8> {
        let v = v.to_vec();
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar("SELECT $1::bytea")
                    .bind(v)
                    .fetch_one(c)
                    .await
                    .expect("bytea")
            })
        })
    }

    pub fn text_array(v: &[String]) -> Vec<String> {
        let v = v.to_vec();
        db_sync(move |c| {
            Box::pin(async move {
                sqlx::query_scalar("SELECT $1::text[]")
                    .bind(v)
                    .fetch_one(c)
                    .await
                    .expect("text[]")
            })
        })
    }
}
