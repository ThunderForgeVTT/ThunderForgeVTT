//! Spec 109 (T003, research R8): what a value looks like on the way in and
//! out of Postgres, pinned before the driver changes.
//!
//! Each test is a fixed table of expectations plus a round trip through the
//! driver. Only the round-trip helpers (`roundtrip` below) know which driver
//! that is: the cutover rewrites them and leaves every expectation as it is,
//! so these tests passing on both sides is what "the same" means for types.

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use diesel::prelude::*;
use diesel::sql_types::Text;

use crate::test_support::try_test_connection;

/// The labels each Postgres enum holds, in declaration order. A migration
/// that adds a label changes this table on purpose.
const ENUM_LABELS: &[(&str, &[&str])] = &[
    ("ActorImportKind", &["import", "rollback"]),
    ("CanvasImageAssetKind", &["Background", "Pasted"]),
    ("ContentOrigin", &["Authored", "Uploaded"]),
    ("DeltaForm", &["Changed", "Hidden", "Added"]),
    ("PauseRequestState", &["Pending", "Approved", "Declined"]),
    ("PauseTriggerKind", &["Takedown", "Operator", "AbuseReport"]),
    // `PolicyEffectEnum` is not round-tripped below: no column of this type
    // is read or written (its model field is commented out), and its Rust
    // side carries no `DbValueStyle`, so Diesel would send `allow`, which the
    // type refuses. The sqlx mapping must name these labels explicitly if
    // the type is ever used.
    ("PolicyEffect", &["Allow", "Deny"]),
    ("StagedState", &["pending", "adopted", "declined"]),
];

#[test]
fn every_postgres_enum_holds_the_labels_the_code_expects() {
    let Some(mut conn) = try_test_connection() else {
        return;
    };
    for (type_name, labels) in ENUM_LABELS {
        let found = roundtrip::enum_labels(&mut conn, type_name);
        assert_eq!(&found, labels, "labels of \"{type_name}\"");
    }
    let names = roundtrip::enum_type_names(&mut conn);
    let pinned: Vec<&str> = ENUM_LABELS.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, pinned, "an enum type was added or dropped");
}

/// Driver-specific, like `roundtrip`: an enum variant sent as its Postgres
/// type and read back as text, and a label read back as the Rust variant.
macro_rules! enum_both_ways {
    ($conn:expr, $sql:ty, $rust:ty, $pg:literal, $($variant:expr => $label:literal),+ $(,)?) => {$(
        let label: String = diesel::select(
            diesel::dsl::sql::<Text>("(").bind::<$sql, _>($variant).sql(")::text"),
        )
        .get_result($conn)
        .expect("label");
        assert_eq!(label, $label, "{:?} as {}", $variant, $pg);
        let variant: $rust = diesel::select(
            diesel::dsl::sql::<$sql>("").bind::<Text, _>($label).sql(concat!("::\"", $pg, "\"")),
        )
        .get_result($conn)
        .expect("variant");
        assert_eq!(variant, $variant, "{} as {}", $label, $pg);
    )+};
}

#[test]
fn every_rust_enum_variant_is_its_postgres_label_both_ways() {
    use crate::compendium::origin::ContentOrigin;
    use crate::db_types::CanvasImageAssetKindEnum;
    use crate::library::deltas::DeltaForm;
    use crate::play_pause::models::{PauseRequestState, PauseTriggerKind};
    use crate::sheet_import::ActorImportKind;
    use crate::staged_content::StagedState;

    let Some(mut conn) = try_test_connection() else {
        return;
    };
    let c = &mut conn;
    use crate::schema::sql_types as t;
    enum_both_ways!(c, t::ActorImportKind, ActorImportKind, "ActorImportKind",
        ActorImportKind::Import => "import", ActorImportKind::Rollback => "rollback");
    enum_both_ways!(c, t::CanvasImageAssetKind, CanvasImageAssetKindEnum, "CanvasImageAssetKind",
        CanvasImageAssetKindEnum::Background => "Background", CanvasImageAssetKindEnum::Pasted => "Pasted");
    enum_both_ways!(c, t::ContentOrigin, ContentOrigin, "ContentOrigin",
        ContentOrigin::Authored => "Authored", ContentOrigin::Uploaded => "Uploaded");
    enum_both_ways!(c, t::DeltaForm, DeltaForm, "DeltaForm",
        DeltaForm::Changed => "Changed", DeltaForm::Hidden => "Hidden", DeltaForm::Added => "Added");
    enum_both_ways!(c, t::PauseRequestState, PauseRequestState, "PauseRequestState",
        PauseRequestState::Pending => "Pending", PauseRequestState::Approved => "Approved",
        PauseRequestState::Declined => "Declined");
    enum_both_ways!(c, t::PauseTriggerKind, PauseTriggerKind, "PauseTriggerKind",
        PauseTriggerKind::Takedown => "Takedown", PauseTriggerKind::Operator => "Operator",
        PauseTriggerKind::AbuseReport => "AbuseReport");
    enum_both_ways!(c, t::StagedState, StagedState, "StagedState",
        StagedState::Pending => "pending", StagedState::Adopted => "adopted",
        StagedState::Declined => "declined");
}

/// Spec 109 (T018): the same labels through sqlx, each way. Passes with
/// Diesel's test above, so the two mappings cannot drift while both exist.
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
    // Dormant under Diesel (no `DbValueStyle`, error-sites.md finding 2);
    // right here, so it is right when something first uses it.
    sqlx_both_ways!(PolicyEffectEnum, "PolicyEffect",
        PolicyEffectEnum::Allow => "Allow", PolicyEffectEnum::Deny => "Deny");
}

#[test]
fn timestamps_come_back_to_the_microsecond() {
    let Some(mut conn) = try_test_connection() else {
        return;
    };
    let naive = NaiveDateTime::parse_from_str("2026-12-15 23:59:59.123456", "%Y-%m-%d %H:%M:%S%.f")
        .expect("a timestamp");
    assert_eq!(roundtrip::timestamp(&mut conn, naive), naive);
    // Far from now, both ways, and the epoch.
    for text in [
        "1970-01-01 00:00:00",
        "1901-06-01 12:00:00.000001",
        "2199-12-31 23:59:59.999999",
    ] {
        let t = NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f").expect("a timestamp");
        assert_eq!(roundtrip::timestamp(&mut conn, t), t, "{text}");
    }
    let aware: DateTime<Utc> = naive.and_utc();
    assert_eq!(roundtrip::timestamptz(&mut conn, aware), aware);
    let day = NaiveDate::from_ymd_opt(2026, 2, 28).expect("a date");
    assert_eq!(roundtrip::date(&mut conn, day), day);
}

#[test]
fn json_comes_back_with_the_same_shape() {
    let Some(mut conn) = try_test_connection() else {
        return;
    };
    let value = serde_json::json!({
        "zeta": 1, "alpha": [1, 2.5, -3, null, true, "x"],
        "nested": { "b": { "deep": "é ✓ 🐉" }, "a": [] },
        "big": 9_007_199_254_740_993_i64, "empty": {}, "quote": "\"\\\n"
    });
    let back = roundtrip::jsonb(&mut conn, &value);
    assert_eq!(back, value);
    // What the API serialises from it: the value is a `serde_json::Map`
    // (sorted, no `preserve_order`), so clients see keys alphabetically,
    // whatever order Postgres stored them in. Pinned as Diesel gives it.
    assert_eq!(
        serde_json::to_string(&back).expect("serialises"),
        r#"{"alpha":[1,2.5,-3,null,true,"x"],"big":9007199254740993,"empty":{},"nested":{"a":[],"b":{"deep":"é ✓ 🐉"}},"quote":"\"\\\n","zeta":1}"#
    );
}

#[test]
fn numbers_bytes_and_text_arrays_come_back_exactly() {
    let Some(mut conn) = try_test_connection() else {
        return;
    };
    let c = &mut conn;
    for n in [i64::MIN, -1, 0, 1, i64::MAX] {
        assert_eq!(roundtrip::int8(c, n), n);
    }
    for n in [i16::MIN, 0, i16::MAX] {
        assert_eq!(roundtrip::int2(c, n), n);
    }
    for x in [0.1_f32, -0.0, f32::MIN_POSITIVE, f32::MAX] {
        assert_eq!(roundtrip::float4(c, x).to_bits(), x.to_bits(), "{x}");
    }
    for x in [0.1_f64, 1e-300, f64::MAX, -2.5] {
        assert_eq!(roundtrip::float8(c, x).to_bits(), x.to_bits(), "{x}");
    }
    let bytes: Vec<u8> = vec![0x00, 0xff, b'\\', b'\'', 0x7f, 0x80];
    assert_eq!(roundtrip::bytea(c, &bytes), bytes);
    let texts = vec![
        String::new(),
        "a,b".to_owned(),
        "{x}".to_owned(),
        "\"q\"".to_owned(),
        "🐉".to_owned(),
    ];
    assert_eq!(roundtrip::text_array(c, &texts), texts);
    assert_eq!(roundtrip::text_array(c, &[]), Vec::<String>::new());
}

/// The driver-specific half. Diesel today; the cutover rewrites these
/// bodies for sqlx and nothing else in this file.
mod roundtrip {
    use super::*;
    use diesel::dsl::sql;
    use diesel::sql_types::{
        Array, BigInt, Bytea, Date, Double, Float, Jsonb, SmallInt, Timestamp, Timestamptz,
    };

    pub fn enum_type_names(conn: &mut PgConnection) -> Vec<String> {
        diesel::select(sql::<Array<Text>>(
            "coalesce(array_agg(t.typname::text ORDER BY t.typname::text), '{}') \
             FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace \
             WHERE t.typtype = 'e' AND n.nspname = 'public'",
        ))
        .get_result(conn)
        .expect("enum names")
    }

    pub fn enum_labels(conn: &mut PgConnection, type_name: &str) -> Vec<String> {
        diesel::select(sql::<Array<Text>>(&format!(
            "enum_range(NULL::\"{type_name}\")::text[]"
        )))
        .get_result(conn)
        .expect("enum labels")
    }

    macro_rules! scalar {
        ($name:ident, $sql:ty, $cast:literal, $rust:ty) => {
            pub fn $name(conn: &mut PgConnection, v: $rust) -> $rust {
                diesel::select(sql::<$sql>("").bind::<$sql, _>(v).sql(concat!("::", $cast)))
                    .get_result(conn)
                    .expect(stringify!($name))
            }
        };
    }
    scalar!(timestamp, Timestamp, "timestamp", NaiveDateTime);
    scalar!(timestamptz, Timestamptz, "timestamptz", DateTime<Utc>);
    scalar!(date, Date, "date", NaiveDate);
    scalar!(int8, BigInt, "int8", i64);
    scalar!(int2, SmallInt, "int2", i16);
    scalar!(float4, Float, "float4", f32);
    scalar!(float8, Double, "float8", f64);

    pub fn jsonb(conn: &mut PgConnection, v: &serde_json::Value) -> serde_json::Value {
        diesel::select(sql::<Jsonb>("").bind::<Jsonb, _>(v.clone()).sql("::jsonb"))
            .get_result(conn)
            .expect("jsonb")
    }

    pub fn bytea(conn: &mut PgConnection, v: &[u8]) -> Vec<u8> {
        diesel::select(sql::<Bytea>("").bind::<Bytea, _>(v.to_vec()).sql("::bytea"))
            .get_result(conn)
            .expect("bytea")
    }

    pub fn text_array(conn: &mut PgConnection, v: &[String]) -> Vec<String> {
        diesel::select(
            sql::<Array<Text>>("")
                .bind::<Array<Text>, _>(v.to_vec())
                .sql("::text[]"),
        )
        .get_result(conn)
        .expect("text[]")
    }
}
