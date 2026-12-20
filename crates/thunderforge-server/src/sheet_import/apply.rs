//! Applying a reviewed sheet to an actor (contracts/graphql-sheet-import.md,
//! `applySheetImport`).
//!
//! The server reads the file itself, plans again and refuses unless the plan
//! is the one the person reviewed. The file is stored first; everything else
//! lands in one transaction, and the file is deleted if that fails.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Utc;
use serde_json::{Map, Value, json};
use thunderforge_canvas_core::system_contribution::contribution_for;
use thunderforge_pdf::{Document, Limits, PdfError};
use thunderforge_sheet_import::{
    ContentChange, ContentTarget, ImportPlan, ImportedCharacter, PlanCertainty, Resolution,
    SheetMapping, normalise_name, plan_hash,
};
use uuid::Uuid;

use super::error::SheetImportError;
use super::index::staged_kind;
use super::preview::{parse_corrections, plan_for, require_may_import};
use super::snapshot::{self, ActorContext};
use super::telemetry;
use super::{ActorImport, ActorImportKind};
use crate::compendium::origin::ContentOrigin;
use crate::graphql::permissioned_entity_resolvers::{PausableContent, refuse_content_if_paused};
use crate::staged_content::StagedState;
use crate::state::AppState;
use crate::storage::rustfs::{RustFsConfig, delete_object, write_object};

/// The heading the unmapped values sit under in the notes. A re-import
/// replaces everything from it on.
pub const NOTES_HEADING: &str = "From the imported sheet";

/// What `applySheetImport` carries.
pub struct ApplyInput {
    pub actor_id: Uuid,
    pub bytes: Vec<u8>,
    pub corrections: Option<Value>,
    pub overwrite_play_state: Vec<String>,
    pub plan_hash: String,
    /// Clear the actor's description in the same write (spec 118 FR-024: a
    /// placeholder's text gives way to the sheet). The snapshot keeps it.
    pub clear_description: bool,
}

/// The server's own reading and the plan made from it.
struct Planned {
    ctx: ActorContext,
    system: String,
    mapping: SheetMapping,
    plan: ImportPlan,
    reading: Value,
    pages: i16,
    character_id: Uuid,
    new_character: bool,
    version_no: i32,
    name: String,
    clear_description: bool,
}

/// What the apply learnt before it ended, for its telemetry: the actor's
/// system and the reader that read the sheet.
#[derive(Default)]
struct Seen {
    system: Option<String>,
    reader: Option<String>,
}

pub async fn apply_sheet_import_impl(
    state: &AppState,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    input: ApplyInput,
) -> Result<ActorImport, SheetImportError> {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let result = apply_unrecorded(state, systems_dir, user_id, is_admin, input, seen.clone()).await;
    let seen = seen.lock().map(|s| (s.system.clone(), s.reader.clone()));
    let (system, reader) = seen.unwrap_or_default();
    telemetry::record_import(
        system.as_deref().unwrap_or(telemetry::UNKNOWN),
        reader.as_deref().unwrap_or(telemetry::UNKNOWN),
        telemetry::outcome(&result.as_ref().map(|_| ())),
    );
    result
}

async fn apply_unrecorded(
    state: &AppState,
    systems_dir: &str,
    user_id: Uuid,
    is_admin: bool,
    input: ApplyInput,
    seen: Arc<Mutex<Seen>>,
) -> Result<ActorImport, SheetImportError> {
    require_may_import(state, user_id, is_admin, input.actor_id).await?;
    refuse_content_if_paused(state, PausableContent::Actor(input.actor_id))
        .await
        .map_err(SheetImportError::from_permission)?;
    let limits = Limits::default();
    if input.bytes.len() > limits.max_bytes {
        // Before the body is parsed, in the reader's own words.
        let error = thunderforge_sheet_import::ReadError::Pdf(PdfError::TooLarge {
            bytes: input.bytes.len(),
            limit: limits.max_bytes,
        });
        return Err(SheetImportError::sheet(error.code(), error.sentence()));
    }
    let corrections_value = input.corrections.clone().unwrap_or_else(|| json!({}));
    let corrections = parse_corrections(Some(&corrections_value))?;

    let planned = {
        let mut conn = crate::db::acquire(&state.pg).await.map_err(db)?;
        let actor_id = input.actor_id;
        let ctx = snapshot::load(&mut conn, actor_id).await.map_err(db)?;
        let system = ctx
            .actor
            .game_system_id
            .clone()
            .ok_or(SheetImportError::NoMapping)?;
        if let Ok(mut seen) = seen.lock() {
            seen.system = Some(system.clone());
        }
        // Reading the PDF is CPU work: it stays off the async runtime.
        let (reading, reading_value, pages) = {
            let system = system.clone();
            let bytes = input.bytes.clone();
            blocking(move || {
                let started = Instant::now();
                let (reading, reading_value) = read_natively(&system, &bytes)?;
                telemetry::record_read_duration(&reading.reader.id, started.elapsed());
                let pages = Document::from_bytes_bounded(&bytes, Limits::default())
                    .map(|doc| doc.page_count().min(i16::MAX as usize) as i16)
                    .unwrap_or(1)
                    .max(1);
                Ok((reading, reading_value, pages))
            })
            .await?
        };
        if let Ok(mut seen) = seen.lock() {
            seen.reader = Some(reading.reader.id.clone());
        }
        let (mapping, plan) =
            plan_for(&mut conn, systems_dir, &ctx, &reading, &corrections).await?;
        if plan_hash(&plan) != input.plan_hash {
            return Err(SheetImportError::PlanChanged);
        }
        let (character_id, new_character, version_no) =
            character_for(&mut conn, actor_id, user_id).await?;
        let name = reading
            .identity
            .name
            .value
            .clone()
            .unwrap_or_else(|| ctx.actor.label.clone());
        Planned {
            ctx,
            system,
            mapping,
            plan,
            reading: reading_value,
            pages,
            character_id,
            new_character,
            version_no,
            name,
            clear_description: input.clear_description,
        }
    };

    let key = super::storage::object_key(user_id, planned.character_id, planned.version_no);
    let cfg = RustFsConfig::resolve(state).await;
    let sha = thunderforge_sheet_import::hash::sha256_hex(&input.bytes);
    let file_bytes = input.bytes.len() as i32;
    write_object(&cfg, &key, input.bytes, "application/pdf")
        .await
        .map_err(|e| SheetImportError::Storage(e.to_string()))?;

    let overwrite: BTreeSet<String> = input.overwrite_play_state.into_iter().collect();
    let written = match crate::db::acquire(&state.pg).await {
        Ok(mut conn) => {
            let file = StoredFile {
                key: &key,
                sha256: &sha,
                bytes: file_bytes,
                corrections: &corrections_value,
            };
            write_import(&mut conn, user_id, &planned, &file, &overwrite).await
        }
        Err(error) => Err(db(error)),
    }
    .map(|record| (record, planned.plan));
    match written {
        Ok((record, plan)) => {
            telemetry::record_fields(&plan);
            Ok(record)
        }
        Err(error) => {
            let _ = delete_object(&cfg, &key).await;
            Err(error)
        }
    }
}

fn db(error: impl std::fmt::Display) -> SheetImportError {
    SheetImportError::Database(error.to_string())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, SheetImportError> + Send + 'static,
) -> Result<T, SheetImportError> {
    tokio::task::spawn_blocking(work).await.map_err(db)?
}

/// The system's readers in order: one that does not recognise the document
/// passes it on; any other refusal is the answer.
pub fn read_natively(
    system: &str,
    bytes: &[u8],
) -> Result<(ImportedCharacter, Value), SheetImportError> {
    let slot = contribution_for(system)
        .and_then(|contribution| contribution.sheet_import)
        .ok_or(SheetImportError::NoMapping)?;
    let mut last = SheetImportError::sheet(
        "SHEET_NOT_RECOGNISED",
        "This is not a sheet this game system can read.",
    );
    for reader in slot.readers {
        match reader.read(bytes) {
            Ok(json) => {
                let value: Value = serde_json::from_str(&json)
                    .map_err(|e| SheetImportError::sheet("SHEET_UNREADABLE", e.to_string()))?;
                let reading = serde_json::from_value(value.clone())
                    .map_err(|e| SheetImportError::sheet("SHEET_UNREADABLE", e.to_string()))?;
                return Ok((reading, value));
            }
            Err(failure) if failure.code == "SHEET_NOT_RECOGNISED" => {
                last = SheetImportError::sheet(failure.code, failure.message);
            }
            Err(failure) => return Err(SheetImportError::sheet(failure.code, failure.message)),
        }
    }
    Err(last)
}

/// The character this importer brought onto this actor before, or a new
/// one, with the next version number.
async fn character_for(
    conn: &mut sqlx::PgConnection,
    actor_id: Uuid,
    owner: Uuid,
) -> Result<(Uuid, bool, i32), SheetImportError> {
    let existing = sqlx::query_scalar!(
        "SELECT c.id
         FROM actor_imports AS i
         INNER JOIN sheet_import_versions AS v ON v.id = i.version_id
         INNER JOIN brought_characters AS c ON c.id = v.character_id
         WHERE i.actor_id = $1 AND c.owner_user_id = $2
         ORDER BY i.applied_at DESC
         LIMIT 1",
        actor_id,
        owner,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?;
    let Some(character) = existing else {
        return Ok((Uuid::new_v4(), true, 1));
    };
    let last = sqlx::query_scalar!(
        "SELECT max(version_no) FROM sheet_import_versions WHERE character_id = $1",
        character,
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    Ok((character, false, last.unwrap_or(0) + 1))
}

struct StoredFile<'a> {
    key: &'a str,
    sha256: &'a str,
    bytes: i32,
    corrections: &'a Value,
}

/// Everything the import writes, in one transaction.
async fn write_import(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    planned: &Planned,
    file: &StoredFile<'_>,
    overwrite: &BTreeSet<String>,
) -> Result<ActorImport, SheetImportError> {
    use sqlx::Connection as _;

    let actor = &planned.ctx.actor;
    let before = serde_json::to_value(&planned.ctx.state).map_err(db)?;
    let mut tx = conn.begin().await.map_err(db)?;
    if planned.new_character {
        sqlx::query!(
            "INSERT INTO brought_characters (id, owner_user_id, system_id, name, created_by,
                 updated_by)
             VALUES ($1, $2, $3, $4, $5, $5)",
            planned.character_id,
            user_id,
            planned.system,
            planned.name,
            user_id,
        )
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    }
    let version_id = sqlx::query_scalar!(
        "INSERT INTO sheet_import_versions (character_id, version_no, file_key, file_sha256,
             file_bytes, file_pages, reader_id, reader_version, reading, corrections,
             created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11)
         RETURNING id",
        planned.character_id,
        planned.version_no,
        file.key,
        file.sha256,
        file.bytes,
        planned.pages,
        planned.plan.reader_id,
        planned.plan.reader_version,
        planned.reading,
        file.corrections,
        user_id,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;

    let fields = write_fields(&mut tx, user_id, planned, overwrite).await?;
    let (links, staged) = write_links(&mut tx, user_id, planned).await?;
    let corrected: Vec<&str> = planned
        .plan
        .fields
        .iter()
        .filter(|f| f.certainty == PlanCertainty::Corrected)
        .map(|f| f.path.as_str())
        .collect();
    let written = json!({
        "fields": fields,
        "links": links,
        "staged": staged,
        "corrected": corrected,
        // Spec 120 FR-031: play state this re-import replaced at the
        // person's word; a rollback brings these back rather than keeping
        // today's.
        "playStateOverwritten": overwritten_play_state(planned, overwrite, &fields),
    });

    if planned.clear_description {
        sqlx::query!(
            "UPDATE world_actors SET description = NULL WHERE id = $1",
            actor.id
        )
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    }
    sqlx::query!(
        "UPDATE world_actors SET origin = $2, updated_at = $3 WHERE id = $1",
        actor.id,
        ContentOrigin::Uploaded as ContentOrigin,
        Utc::now().naive_utc(),
    )
    .execute(&mut *tx)
    .await
    .map_err(db)?;

    let hash = plan_hash(&planned.plan);
    let record = sqlx::query_as!(
        ActorImport,
        r#"INSERT INTO actor_imports (world_id, actor_id, version_id, kind, restored_from,
               before_snapshot, written, plan_hash, created_by, updated_by)
           VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, $8, $8)
           RETURNING id, world_id, actor_id, version_id, kind AS "kind: ActorImportKind",
                     restored_from, before_snapshot, written, plan_hash, applied_at,
                     created_by, updated_by"#,
        actor.world_id,
        actor.id,
        version_id,
        ActorImportKind::Import as ActorImportKind,
        before,
        written,
        hash,
        user_id,
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;

    crate::world_events::record_world_event_pg(
        &mut tx,
        actor.world_id,
        crate::world_events::EVENT_CODE_SHEET_IMPORT_APPLIED,
        Some(json!({ "actorId": actor.id, "importId": record.id })),
        user_id,
    )
    .await
    .map_err(|e| SheetImportError::Database(e.message))?;
    tx.commit().await.map_err(db)?;
    Ok(record)
}

/// A value as the notes show it.
fn note_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The notes with the unmapped values under [`NOTES_HEADING`], replacing
/// an earlier block.
pub fn notes_with_unmapped(current: Option<&str>, lines: &[(String, String)]) -> String {
    let kept = current
        .map(|text| match text.find(NOTES_HEADING) {
            Some(at) => text[..at].trim_end().to_string(),
            None => text.trim_end().to_string(),
        })
        .unwrap_or_default();
    if lines.is_empty() {
        return kept;
    }
    let mut out = kept;
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(NOTES_HEADING);
    for (label, value) in lines {
        out.push_str(&format!("\n- {label}: {value}"));
    }
    out
}

/// The play-state targets a re-import wrote because the person named them.
fn overwritten_play_state(
    planned: &Planned,
    overwrite: &BTreeSet<String>,
    written: &[String],
) -> Vec<String> {
    if !planned.plan.is_reimport {
        return Vec::new();
    }
    written
        .iter()
        .filter(|target| {
            overwrite.contains(*target) && planned.mapping.play_state.contains(*target)
        })
        .cloned()
        .collect()
}

/// The sheet's fields onto the actor's label and system data, each data
/// type through its validator. Returns the targets written.
async fn write_fields(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    planned: &Planned,
    overwrite: &BTreeSet<String>,
) -> Result<Vec<String>, SheetImportError> {
    let mut objects: BTreeMap<String, Map<String, Value>> = planned.ctx.data_objects();
    let mut touched = BTreeSet::new();
    let mut targets = Vec::new();
    for field in planned.plan.writes(overwrite) {
        if field.target == "actor.label" {
            if let Some(Value::String(label)) = &field.new {
                sqlx::query!(
                    "UPDATE world_actors SET label = $2 WHERE id = $1",
                    planned.ctx.actor.id,
                    label,
                )
                .execute(&mut *conn)
                .await
                .map_err(db)?;
                targets.push(field.target.clone());
            }
            continue;
        }
        let Some((data_type, key)) = field.target.split_once('.') else {
            continue;
        };
        let Some(object) = objects.get_mut(data_type) else {
            continue;
        };
        object.insert(key.to_string(), field.new.clone().unwrap_or(Value::Null));
        touched.insert(data_type.to_string());
        targets.push(field.target.clone());
    }

    // Spec 120 FR-027: a play-state target the person named that the sheet
    // does not set (an unread current HP) starts fresh: its value is taken
    // off, and the system's default applies. Only a top-level key: a nested
    // one (`hit_dice_pools[].used`) is left as it is. The snapshot taken
    // before keeps the old value for a rollback.
    for target in overwrite {
        if !planned.mapping.play_state.contains(target) || targets.contains(target) {
            continue;
        }
        let Some((data_type, key)) = target.split_once('.') else {
            continue;
        };
        if key.contains(['.', '[']) {
            continue;
        }
        if let Some(object) = objects.get_mut(data_type)
            && object.remove(key).is_some()
        {
            touched.insert(data_type.to_string());
            targets.push(target.clone());
        }
    }

    if let Some((data_type, key)) = planned.mapping.notes.split_once('.')
        && let Some(object) = objects.get_mut(data_type)
    {
        let lines: Vec<(String, String)> = planned
            .plan
            .unmapped
            .iter()
            .map(|row| (row.label.clone(), note_text(&row.value)))
            .collect();
        let current = object.get(key).and_then(Value::as_str);
        let next = notes_with_unmapped(current, &lines);
        if current.unwrap_or_default() != next {
            object.insert(key.to_string(), Value::String(next));
            touched.insert(data_type.to_string());
            targets.push(planned.mapping.notes.clone());
        }
    }

    let now = Utc::now().naive_utc();
    for data_type in &touched {
        let value = Value::Object(objects.remove(data_type).unwrap_or_default());
        crate::systems::validate_actor_system_data(&planned.system, data_type, &value)
            .map_err(|e| SheetImportError::Invalid(format!("{data_type}: {e}")))?;
        let column = |v: &Value| -> [Option<Value>; 5] {
            let mut out: [Option<Value>; 5] = Default::default();
            if let Some(at) = snapshot::DATA_TYPES.iter().position(|t| t == data_type) {
                out[at] = Some(v.clone());
            }
            out
        };
        let [a, r, p, t, s] = column(&value);
        let exists = sqlx::query_scalar!(
            "SELECT id FROM world_actor_system_data WHERE actor_id = $1 LIMIT 1",
            planned.ctx.actor.id,
        )
        .fetch_optional(&mut *conn)
        .await
        .map_err(db)?;
        if let Some(id) = exists {
            // One column, the one this data type is; the others as they are.
            let column = match data_type.as_str() {
                "ability_data" | "resource_data" | "proficiency_data" | "trait_data" => {
                    data_type.as_str()
                }
                _ => "spell_data",
            };
            sqlx::query!(
                "UPDATE world_actor_system_data SET
                     ability_data = CASE WHEN $2 = 'ability_data' THEN $3 ELSE ability_data END,
                     resource_data = CASE WHEN $2 = 'resource_data' THEN $4 ELSE resource_data END,
                     proficiency_data =
                         CASE WHEN $2 = 'proficiency_data' THEN $5 ELSE proficiency_data END,
                     trait_data = CASE WHEN $2 = 'trait_data' THEN $6 ELSE trait_data END,
                     spell_data = CASE WHEN $2 = 'spell_data' THEN $7 ELSE spell_data END,
                     updated_by = $8, updated_at = $9
                 WHERE id = $1",
                id,
                column,
                a,
                r,
                p,
                t,
                s,
                user_id,
                now,
            )
            .execute(&mut *conn)
            .await
            .map_err(db)?;
        } else {
            sqlx::query!(
                "INSERT INTO world_actor_system_data (actor_id, game_system_id, ability_data,
                     resource_data, proficiency_data, trait_data, spell_data, created_by,
                     updated_by)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
                planned.ctx.actor.id,
                planned.system,
                a,
                r,
                p,
                t,
                s,
                user_id,
            )
            .execute(&mut *conn)
            .await
            .map_err(db)?;
        }
    }
    Ok(targets)
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Where a change's link points: world content, or a staged piece.
enum LinkTarget {
    World(Uuid),
    Staged(Uuid),
}

impl LinkTarget {
    fn id(&self) -> Uuid {
        match self {
            LinkTarget::World(id) | LinkTarget::Staged(id) => *id,
        }
    }
}

/// The existing link a change writes over: the one pointing at the piece
/// it links (or at the piece it differs from), else the one of its name
/// and kind: a feat and a class feature may share a name.
/// By piece first, so a link read back under another name is updated
/// rather than joined by a second link to the same piece (spec 119 T092).
fn existing_link<'a>(
    links: impl Iterator<Item = (Uuid, [Option<Uuid>; 2], &'a str, Option<&'a str>)> + Clone,
    change: &ContentChange,
    target: &LinkTarget,
) -> Option<Uuid> {
    let before = match &change.resolution {
        Resolution::Differs { id } => Uuid::parse_str(id).ok(),
        _ => None,
    };
    let points = |ids: [Option<Uuid>; 2]| {
        ids.into_iter()
            .flatten()
            .any(|id| id == target.id() || Some(id) == before)
    };
    let kind = match &change.target {
        ContentTarget::Ability { vocabulary } => Some(vocabulary.as_str()),
        _ => None,
    };
    let same_kind = |of: Option<&str>| match (kind, of) {
        (Some(kind), Some(of)) => kind == of,
        _ => true,
    };
    links
        .clone()
        .find(|(_, ids, _, _)| points(*ids))
        .or_else(|| {
            links.clone().find(|(_, _, name, of)| {
                normalise_name(name) == change.normalised && same_kind(*of)
            })
        })
        .map(|(id, _, _, _)| id)
}

/// The piece a change leaving the sheet unlinks, unless a change this plan
/// writes links that same piece: a removal never deletes a link the same
/// apply wrote (spec 119 T092).
fn unlink_target(
    change: &ContentChange,
    item: bool,
    written: &BTreeSet<(bool, Uuid)>,
) -> Result<Option<Uuid>, SheetImportError> {
    let id = match &change.resolution {
        Resolution::World { id } | Resolution::StagedExisting { id } => parse_id(id)?,
        _ => return Ok(None),
    };
    Ok((!written.contains(&(item, id))).then_some(id))
}

/// The staged piece for a change, upserted by its unique key. A piece that
/// was adopted since points at what it became.
async fn staged_piece(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    planned: &Planned,
    change: &ContentChange,
    differs_from: Option<Uuid>,
) -> Result<LinkTarget, SheetImportError> {
    let kind = staged_kind(change);
    let name = truncate(&change.name, 200);
    let normalised = truncate(&change.normalised, 200);
    let row = sqlx::query!(
        r#"INSERT INTO world_staged_content (world_id, player_user_id, kind, name,
               normalized_name, content_hash, field_values, origin, differs_from,
               first_actor_id, created_by, updated_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $2, $2)
           ON CONFLICT (world_id, kind, normalized_name, content_hash)
           DO UPDATE SET updated_by = $2
           RETURNING id, state AS "state: StagedState", adopted_ability_id, adopted_item_id"#,
        planned.ctx.actor.world_id,
        user_id,
        truncate(&kind, 32),
        name,
        normalised,
        change.content_hash,
        change.fields,
        ContentOrigin::Uploaded as ContentOrigin,
        differs_from,
        Some(planned.ctx.actor.id),
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(db)?;
    Ok(
        match (row.state, row.adopted_ability_id.or(row.adopted_item_id)) {
            (StagedState::Adopted, Some(adopted)) => LinkTarget::World(adopted),
            _ => LinkTarget::Staged(row.id),
        },
    )
}

fn parse_id(id: &str) -> Result<Uuid, SheetImportError> {
    Uuid::parse_str(id).map_err(|e| SheetImportError::Invalid(e.to_string()))
}

/// The sheet's content as links: world content by id, everything else
/// staged (FR-031, FR-033). Returns the link ids written and the staged
/// pieces they point at.
async fn write_links(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    planned: &Planned,
) -> Result<(Vec<Uuid>, Vec<Uuid>), SheetImportError> {
    let mut links = Vec::new();
    let mut staged = Vec::new();
    let mut written = BTreeSet::new();
    let mut leaving = Vec::new();
    for change in &planned.plan.content {
        let item = match change.target {
            ContentTarget::Item => true,
            ContentTarget::Ability { .. } => false,
            ContentTarget::Refine => continue,
        };
        if change.removed {
            leaving.push((change, item));
            continue;
        }
        let target = match &change.resolution {
            Resolution::World { id } => LinkTarget::World(parse_id(id)?),
            Resolution::StagedExisting { id } => LinkTarget::Staged(parse_id(id)?),
            Resolution::StagedNew => staged_piece(conn, user_id, planned, change, None).await?,
            Resolution::Differs { id } => {
                staged_piece(conn, user_id, planned, change, Some(parse_id(id)?)).await?
            }
        };
        if let LinkTarget::Staged(id) = &target
            && !staged.contains(id)
        {
            staged.push(*id);
        }
        written.insert((item, target.id()));
        let link = if item {
            write_item_link(conn, user_id, planned, change, &target).await?
        } else {
            write_ability_link(conn, planned, change, &target).await?
        };
        links.push(link);
    }
    // What leaves goes after what stays is written, and never takes a link
    // this apply wrote.
    for (change, item) in leaving {
        if let Some(id) = unlink_target(change, item, &written)? {
            remove_link(conn, planned, id, item).await?;
        }
    }
    Ok((links, staged))
}

async fn remove_link(
    conn: &mut sqlx::PgConnection,
    planned: &Planned,
    id: Uuid,
    item: bool,
) -> Result<(), SheetImportError> {
    let actor = planned.ctx.actor.id;
    if item {
        sqlx::query!(
            "DELETE FROM world_actor_inventory
             WHERE actor_id = $1 AND (item_id = $2 OR staged_id = $2)",
            actor,
            id,
        )
        .execute(&mut *conn)
        .await
    } else {
        sqlx::query!(
            "DELETE FROM world_actor_abilities
             WHERE actor_id = $1 AND (ability_id = $2 OR staged_id = $2)",
            actor,
            id,
        )
        .execute(&mut *conn)
        .await
    }
    .map_err(db)?;
    Ok(())
}

async fn write_ability_link(
    conn: &mut sqlx::PgConnection,
    planned: &Planned,
    change: &ContentChange,
    target: &LinkTarget,
) -> Result<Uuid, SheetImportError> {
    let (ability_id, staged_id) = match target {
        LinkTarget::World(id) => (Some(*id), None),
        LinkTarget::Staged(id) => (None, Some(*id)),
    };
    let granted_by = (!change.link.granted_by.is_empty())
        .then(|| truncate(&change.link.granted_by.join(", "), 200));
    let recharge = change.link.recharge.as_deref().map(|r| truncate(r, 16));
    let uses_max = change.link.uses.map(|u| u.clamp(0, i16::MAX as i32) as i16);
    let choice = change.link.choice.as_deref().map(|c| truncate(c, 200));
    // Spec 122: the character's own text and numbers, the sheet's as it is
    // now; a re-import rewrites them, so a link that held another
    // character's numbers holds this one's.
    let details = change.link.details.as_deref().map(|d| truncate(d, 8000));
    let attack = change.link.attack.clone();
    let existing = existing_link(
        planned.ctx.state.abilities.iter().map(|l| {
            (
                l.id,
                [l.ability_id, l.staged_id],
                l.name.as_str(),
                l.vocabulary.as_deref(),
            )
        }),
        change,
        target,
    );
    let now = Utc::now().naive_utc();
    match existing {
        Some(id) => {
            // What the sheet leaves unsaid (whether a spell is prepared, a
            // feature's choice) keeps the table's value (spec 119 FR-012).
            sqlx::query_scalar!(
                "UPDATE world_actor_abilities SET ability_id = $2, staged_id = $3,
                     ability_name_snapshot = $4, prepared = COALESCE($5, prepared),
                     granted_by = $6, uses_max = $7, recharge = $8, updated_at = $9,
                     choice = COALESCE($10, choice), details = $11, attack = $12
                 WHERE id = $1
                 RETURNING id",
                id,
                ability_id,
                staged_id,
                change.name,
                change.link.prepared,
                granted_by,
                uses_max,
                recharge,
                now,
                choice,
                details,
                attack,
            )
            .fetch_one(&mut *conn)
            .await
        }
        None => {
            sqlx::query_scalar!(
                "INSERT INTO world_actor_abilities (actor_id, ability_id, staged_id,
                     ability_name_snapshot, prepared, granted_by, uses_max, recharge, choice,
                     details, attack)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                 RETURNING id",
                planned.ctx.actor.id,
                ability_id,
                staged_id,
                change.name,
                change.link.prepared,
                granted_by,
                uses_max,
                recharge,
                choice,
                details,
                attack,
            )
            .fetch_one(&mut *conn)
            .await
        }
    }
    .map_err(db)
}

async fn write_item_link(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    planned: &Planned,
    change: &ContentChange,
    target: &LinkTarget,
) -> Result<Uuid, SheetImportError> {
    let (item_id, staged_id) = match target {
        LinkTarget::World(id) => (Some(*id), None),
        LinkTarget::Staged(id) => (None, Some(*id)),
    };
    let quantity = change.link.quantity.unwrap_or(1).max(0);
    // The export never prints equipped: an item the actor holds keeps
    // whether it is equipped, and a new one starts unequipped (FR-024).
    let equipped = change.link.equipped;
    let attuned = change.link.attuned.unwrap_or(false);
    // Spec 122: the character's own attack with the item, from its sheet.
    let attack = change.link.attack.clone();
    let existing = existing_link(
        planned
            .ctx
            .state
            .inventory
            .iter()
            .map(|l| (l.id, [l.item_id, l.staged_id], l.name.as_str(), None)),
        change,
        target,
    );
    let now = Utc::now().naive_utc();
    match existing {
        Some(id) => {
            sqlx::query_scalar!(
                "UPDATE world_actor_inventory SET item_id = $2, staged_id = $3,
                     item_name_snapshot = $4, quantity = $5, equipped = COALESCE($6, equipped),
                     attuned = $7,
                     updated_by = $8, updated_at = $9, attack = $10
                 WHERE id = $1
                 RETURNING id",
                id,
                item_id,
                staged_id,
                change.name,
                quantity,
                equipped,
                attuned,
                user_id,
                now,
                attack,
            )
            .fetch_one(&mut *conn)
            .await
        }
        None => {
            sqlx::query_scalar!(
                "INSERT INTO world_actor_inventory (actor_id, item_id, staged_id,
                     item_name_snapshot, quantity, equipped, attuned, created_by, updated_by,
                     attack)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8, $9)
                 RETURNING id",
                planned.ctx.actor.id,
                item_id,
                staged_id,
                change.name,
                quantity,
                equipped.unwrap_or(false),
                attuned,
                user_id,
                attack,
            )
            .fetch_one(&mut *conn)
            .await
        }
    }
    .map_err(db)
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
