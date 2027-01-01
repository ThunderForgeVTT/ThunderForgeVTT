//! Loading what a person made for their export ([`super::export_content`]'s
//! shapes): one query per kind of thing, on the caller's connection.

use std::collections::HashMap;

use sqlx::PgConnection;
use uuid::Uuid;

use super::export_content::{
    ExportedAbility, ExportedActor, ExportedActorImport, ExportedBroughtCharacter,
    ExportedCollection, ExportedCollectionMember, ExportedContent, ExportedImage,
    ExportedInventoryLine, ExportedItem, ExportedLoreEntry, ExportedPlaceView,
    ExportedReferencePicture, ExportedScene, ExportedSheetVersion, ExportedSystemData,
    WithheldFromExport, sheet_zip_path,
};
use crate::compendium::ContentOrigin;
use crate::models::{WorldAbility, WorldItem};
use crate::sheet_import::ActorImportKind;

/// Group `(key, value)` pairs by key, keeping order.
fn grouped<V>(pairs: Vec<(Uuid, V)>) -> HashMap<Uuid, Vec<V>> {
    let mut out: HashMap<Uuid, Vec<V>> = HashMap::new();
    for (key, value) in pairs {
        out.entry(key).or_default().push(value);
    }
    out
}

/// The person's brought characters, oldest first, and the import records of
/// the characters they own. Storage keys stay out.
async fn load_sheets(
    conn: &mut PgConnection,
    user_id: Uuid,
    actor_ids: &[Uuid],
) -> Result<(Vec<ExportedBroughtCharacter>, Vec<ExportedActorImport>), sqlx::Error> {
    let characters = sqlx::query!(
        "SELECT id, system_id, name, created_at FROM brought_characters
         WHERE owner_user_id = $1
         ORDER BY created_at ASC",
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let ids: Vec<Uuid> = characters.iter().map(|c| c.id).collect();
    let mut versions = grouped(
        sqlx::query!(
            "SELECT id, character_id, version_no, file_sha256, file_bytes, file_pages,
                    reader_id, reader_version, reading, corrections, created_at
             FROM sheet_import_versions
             WHERE character_id = ANY($1)
             ORDER BY version_no ASC",
            &ids,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|v| {
            (
                v.character_id,
                ExportedSheetVersion {
                    id: v.id,
                    version_no: v.version_no,
                    file: sheet_zip_path(v.character_id, v.version_no),
                    file_sha256: v.file_sha256,
                    file_bytes: v.file_bytes,
                    file_pages: v.file_pages,
                    reader_id: v.reader_id,
                    reader_version: v.reader_version,
                    reading: v.reading,
                    corrections: v.corrections,
                    created_at: v.created_at,
                },
            )
        })
        .collect(),
    );
    let characters = characters
        .into_iter()
        .map(|c| ExportedBroughtCharacter {
            versions: versions.remove(&c.id).unwrap_or_default(),
            id: c.id,
            system_id: c.system_id,
            name: c.name,
            created_at: c.created_at,
        })
        .collect();

    let imports = sqlx::query!(
        r#"SELECT id, world_id, actor_id, kind AS "kind: ActorImportKind", version_id,
                  restored_from, written, applied_at
           FROM actor_imports
           WHERE actor_id = ANY($1)
           ORDER BY applied_at ASC, id ASC"#,
        actor_ids,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|i| ExportedActorImport {
        id: i.id,
        world_id: i.world_id,
        actor_id: i.actor_id,
        kind: match i.kind {
            ActorImportKind::Import => "import",
            ActorImportKind::Rollback => "rollback",
        },
        version_id: i.version_id,
        restored_from: i.restored_from,
        written: i.written,
        applied_at: i.applied_at,
    })
    .collect();
    Ok((characters, imports))
}

/// Load everything `user_id` made. One query per kind of thing, and one per
/// part of a character, rather than one per character.
pub async fn load_content_pg(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<ExportedContent, sqlx::Error> {
    let actors = sqlx::query!(
        "SELECT id, world_id, label, description, actor_type, game_system_id, is_npc,
                visible_to_players, is_unique, created_at, updated_at
         FROM world_actors
         WHERE owned_by = $1
         ORDER BY created_at ASC",
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let actor_ids: Vec<Uuid> = actors.iter().map(|a| a.id).collect();

    let mut system_data: HashMap<Uuid, ExportedSystemData> = sqlx::query!(
        "SELECT actor_id, game_system_id, ability_data, resource_data, proficiency_data,
                trait_data, spell_data
         FROM world_actor_system_data
         WHERE actor_id = ANY($1)",
        &actor_ids,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|r| {
        (
            r.actor_id,
            ExportedSystemData {
                game_system_id: r.game_system_id,
                abilities: r.ability_data,
                resources: r.resource_data,
                proficiencies: r.proficiency_data,
                traits: r.trait_data,
                spells: r.spell_data,
            },
        )
    })
    .collect();

    let mut known = grouped(
        sqlx::query!(
            "SELECT actor_id, ability_name_snapshot FROM world_actor_abilities
             WHERE actor_id = ANY($1)
             ORDER BY created_at ASC",
            &actor_ids,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| (r.actor_id, r.ability_name_snapshot))
        .collect(),
    );
    let mut carried = grouped(
        sqlx::query!(
            "SELECT actor_id, item_name_snapshot, quantity FROM world_actor_inventory
             WHERE actor_id = ANY($1)
             ORDER BY created_at ASC",
            &actor_ids,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| {
            (
                r.actor_id,
                ExportedInventoryLine {
                    name: r.item_name_snapshot,
                    quantity: r.quantity,
                },
            )
        })
        .collect(),
    );
    let mut pictured = grouped(
        sqlx::query!(
            "SELECT actor_id, role, asset_id, hero_spec FROM world_actor_images
             WHERE actor_id = ANY($1)",
            &actor_ids,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| {
            (
                r.actor_id,
                ExportedImage {
                    role: r.role,
                    asset_id: r.asset_id,
                    hero_spec: r.hero_spec,
                },
            )
        })
        .collect(),
    );

    let mut by_world: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for actor in &actors {
        by_world.entry(actor.world_id).or_default().push(actor.id);
    }
    let exporter = crate::auth::viewer::Viewer::caller(user_id, false);
    let mut belonging = HashMap::new();
    for (world_id, ids) in by_world {
        belonging
            .extend(crate::actor_affiliations::belonging_pg(conn, exporter, world_id, &ids).await?);
    }

    let actors = actors
        .into_iter()
        .map(|actor| (belonging.remove(&actor.id).unwrap_or_default(), actor))
        .map(|(belongs, actor)| ExportedActor {
            home_town: belongs.home_town.map(|home| home.text),
            faction: belongs.faction.map(|faction| faction.text),
            system_data: system_data.remove(&actor.id),
            abilities: known.remove(&actor.id).unwrap_or_default(),
            inventory: carried.remove(&actor.id).unwrap_or_default(),
            images: pictured.remove(&actor.id).unwrap_or_default(),
            id: actor.id,
            world_id: actor.world_id,
            label: actor.label,
            description: actor.description,
            actor_type: actor.actor_type,
            game_system_id: actor.game_system_id,
            is_npc: actor.is_npc,
            visible_to_players: actor.visible_to_players,
            is_unique: actor.is_unique,
            created_at: actor.created_at,
            updated_at: actor.updated_at,
        })
        .collect();

    let items = sqlx::query_as!(
        WorldItem,
        r#"SELECT id, world_id, name, description, icon_asset_id, created_by, created_at,
                  updated_at, reach, range_normal, range_long, needs_line_of_sight,
                  action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<Uuid>>",
                  properties AS "properties: Vec<Option<String>>",
                  origin AS "origin: ContentOrigin", weight
           FROM world_items
           WHERE created_by = $1
           ORDER BY created_at ASC"#,
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|item| ExportedItem {
        attack: crate::combat::attack_fields::AttackFields::from(&item).into(),
        id: item.id,
        world_id: item.world_id,
        name: item.name,
        description: item.description,
        created_at: item.created_at,
        updated_at: item.updated_at,
    })
    .collect();

    let abilities = sqlx::query_as!(
        WorldAbility,
        r#"SELECT id, world_id, name, description, classification, grade, gm_only,
                  created_by, updated_by, created_at, updated_at, reach, range_normal,
                  range_long, needs_line_of_sight, action_cost, legendary_cost,
                  multiattack AS "multiattack: Vec<Option<Uuid>>",
                  origin AS "origin: ContentOrigin"
           FROM world_abilities
           WHERE created_by = $1
           ORDER BY created_at ASC"#,
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|ability| ExportedAbility {
        attack: crate::combat::attack_fields::AttackFields::from(&ability).into(),
        id: ability.id,
        world_id: ability.world_id,
        name: ability.name,
        description: ability.description,
        classification: ability.classification,
        grade: ability.grade,
        created_at: ability.created_at,
        updated_at: ability.updated_at,
    })
    .collect();

    let lore_entries = sqlx::query!(
        "SELECT id, world_id, parent_id, title, slug, content, created_at, updated_at
         FROM world_lore_entries
         WHERE created_by = $1
         ORDER BY created_at ASC",
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|entry| ExportedLoreEntry {
        id: entry.id,
        world_id: entry.world_id,
        parent_id: entry.parent_id,
        title: entry.title,
        slug: entry.slug,
        content: entry.content,
        created_at: entry.created_at,
        updated_at: entry.updated_at,
    })
    .collect();

    let scenes = sqlx::query!(
        r#"SELECT scene_id, world_id, name, description, "type" AS kind, width, height,
                  grid_size, grid_type, summary_markdown, hidden, created_at, updated_at
           FROM scenes
           WHERE owner_id = $1
           ORDER BY created_at ASC"#,
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|scene| ExportedScene {
        id: scene.scene_id,
        world_id: scene.world_id,
        name: scene.name,
        description: scene.description,
        kind: scene.kind,
        width: scene.width,
        height: scene.height,
        grid_size: scene.grid_size,
        grid_type: scene.grid_type,
        summary_markdown: scene.summary_markdown,
        hidden: scene.hidden,
        created_at: scene.created_at,
        updated_at: scene.updated_at,
    })
    .collect();

    let collections = sqlx::query!(
        "SELECT id, world_id, name, description, created_at, updated_at
         FROM world_collections
         WHERE created_by = $1
         ORDER BY created_at ASC",
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let collection_ids: Vec<Uuid> = collections.iter().map(|c| c.id).collect();
    let mut members = grouped(
        sqlx::query!(
            "SELECT collection_id, member_type, member_id FROM world_collection_members
             WHERE collection_id = ANY($1)
             ORDER BY sort_order ASC",
            &collection_ids,
        )
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(|r| {
            (
                r.collection_id,
                ExportedCollectionMember {
                    member_type: r.member_type,
                    member_id: r.member_id,
                },
            )
        })
        .collect(),
    );
    let collections = collections
        .into_iter()
        .map(|collection| ExportedCollection {
            members: members.remove(&collection.id).unwrap_or_default(),
            id: collection.id,
            world_id: collection.world_id,
            name: collection.name,
            description: collection.description,
            created_at: collection.created_at,
            updated_at: collection.updated_at,
        })
        .collect();

    let (brought_characters, actor_imports) = load_sheets(conn, user_id, &actor_ids).await?;

    let place_views = sqlx::query_as!(
        ExportedPlaceView,
        "SELECT p.id, e.world_id, p.lore_entry_id, p.name, p.words, p.created_at, p.updated_at
         FROM lore_place_views p
         JOIN world_lore_entries e ON e.id = p.lore_entry_id
         WHERE p.created_by = $1
         ORDER BY p.created_at ASC, p.id",
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let reference_pictures = sqlx::query_as!(
        ExportedReferencePicture,
        r#"SELECT v.id, v.world_id, v.actor_id, v.view_id, v.version, v.subject,
                  s.depicted_as AS "depicted_as?", s.depicted_words AS "depicted_words?",
                  v.words, v.width, v.height, v.byte_size, v.created_at
           FROM picture_reference_versions v
           LEFT JOIN actor_reference_sheets s ON s.actor_id = v.actor_id
           WHERE v.created_by = $1 AND v.removed_at IS NULL
           ORDER BY v.created_at ASC, v.id"#,
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    // The books on this person's shelf, which the export does not carry,
    // decided by each book's origin: an uploaded book is named, with the
    // reason every other route gives, rather than silently left out.
    let withheld = sqlx::query!(
        r#"SELECT id, book_title, origin AS "origin: ContentOrigin" FROM compendiums
           WHERE owner_user_id = $1
           ORDER BY created_at ASC"#,
        user_id,
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .filter_map(|r| {
        r.origin.refusal_reason().map(|reason| WithheldFromExport {
            kind: "compendium",
            id: r.id,
            title: r.book_title,
            reason,
        })
    })
    .collect();

    Ok(ExportedContent {
        actors,
        items,
        abilities,
        lore_entries,
        scenes,
        collections,
        withheld,
        brought_characters,
        actor_imports,
        place_views,
        reference_pictures,
    })
}
