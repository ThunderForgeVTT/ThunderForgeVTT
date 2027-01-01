//! The database half of a collection copy: each step, on the connection of
//! the one transaction the parent module describes.

use super::*;

/// Move one player's characters into a world of theirs, on a connection the
/// caller holds (spec 039, the account-deletion decision of 2026-09-08).
///
/// The same copy a collection gets, in the same order and for the same
/// reason: each character's own abilities and inventory items first, so the
/// character that follows points at the copies rather than recording them as
/// losses. Everything copied is owned by `player`.
pub(crate) async fn rescue_actors(
    conn: &mut sqlx::PgConnection,
    destination_world_id: Uuid,
    player: Uuid,
    actor_ids: &[Uuid],
) -> Result<CopyContext, CopyError> {
    let mut ctx = CopyContext {
        destination_world_id,
        user_id: player,
        rescue: true,
        ability_map: HashMap::new(),
        item_map: HashMap::new(),
        actor_map: HashMap::new(),
        lore_map: HashMap::new(),
        scene_map: HashMap::new(),
        created: Vec::new(),
        notes: Vec::new(),
    };

    let abilities = sqlx::query_scalar!(
        r#"SELECT DISTINCT ability_id AS "ability_id!" FROM world_actor_abilities
           WHERE actor_id = ANY($1) AND ability_id IS NOT NULL"#,
        actor_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    for ability in abilities {
        copy_ability_pg(&mut *conn, &mut ctx, ability).await?;
    }

    let items = sqlx::query_scalar!(
        r#"SELECT DISTINCT item_id AS "item_id!" FROM world_actor_inventory
           WHERE actor_id = ANY($1) AND item_id IS NOT NULL"#,
        actor_ids,
    )
    .fetch_all(&mut *conn)
    .await?;
    for item in items {
        copy_item_pg(&mut *conn, &mut ctx, item).await?;
    }

    for actor in actor_ids {
        copy_actor_pg(&mut *conn, &mut ctx, *actor).await?;
    }
    crate::combat::attack_fields::carry_copied_attack_fields_pg(
        &mut *conn,
        &ctx.ability_map,
        &ctx.item_map,
    )
    .await?;
    Ok(ctx)
}

/// Copy one ability and its effects into the destination world.
async fn copy_ability_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    use crate::compendium::origin::ContentOrigin;

    let source = sqlx::query!(
        "SELECT name, description, classification, grade, gm_only
         FROM world_abilities WHERE id = $1",
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    // Only authored content can be in a collection (spec 049 FR-054a), and
    // `gm_only` is preserved rather than reset — fail closed.
    let copy = sqlx::query!(
        "INSERT INTO world_abilities (origin, world_id, name, description, classification,
             grade, gm_only, created_by, updated_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)
         RETURNING id, name",
        ContentOrigin::Authored as ContentOrigin,
        ctx.destination_world_id,
        source.name,
        source.description,
        source.classification,
        source.grade,
        source.gm_only,
        ctx.user_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    let effects = sqlx::query!(
        "SELECT effect_type, formula, target, trigger_kind, sort_order
         FROM world_ability_effects WHERE ability_id = $1 ORDER BY sort_order ASC",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    for effect in effects {
        if effect.formula.trim().is_empty()
            || !effect.formula.chars().any(|c| c.is_ascii_alphanumeric())
        {
            return Err(CopyError(format!(
                "Source ability has an invalid effect formula: {:?}",
                effect.formula
            )));
        }
        sqlx::query!(
            "INSERT INTO world_ability_effects (ability_id, effect_type, formula, target,
                 trigger_kind, sort_order)
             VALUES ($1, $2, $3, $4, $5, $6)",
            copy.id,
            effect.effect_type,
            effect.formula,
            effect.target,
            effect.trigger_kind,
            effect.sort_order,
        )
        .execute(&mut *conn)
        .await?;
    }

    ctx.ability_map.insert(source_id, copy.id);
    ctx.record("ability", copy.id, &copy.name);
    Ok(())
}

/// Copy one item and its effects into the destination world.
async fn copy_item_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    use crate::compendium::origin::ContentOrigin;

    let source = sqlx::query!(
        "SELECT name, description, icon_asset_id FROM world_items WHERE id = $1",
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    let new_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    // FR-018: the icon travels.
    sqlx::query!(
        "INSERT INTO world_items (origin, id, world_id, name, description, icon_asset_id,
             created_by, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
        ContentOrigin::Authored as ContentOrigin,
        new_id,
        ctx.destination_world_id,
        source.name,
        source.description,
        source.icon_asset_id,
        ctx.user_id,
        now,
    )
    .execute(&mut *conn)
    .await?;

    let effects = sqlx::query!(
        "SELECT effect_type, formula, target, trigger_kind, sort_order
         FROM world_item_effects WHERE item_id = $1 ORDER BY sort_order ASC",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    for effect in effects {
        sqlx::query!(
            "INSERT INTO world_item_effects (id, item_id, effect_type, formula, target,
                 trigger_kind, sort_order, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8)",
            Uuid::now_v7(),
            new_id,
            effect.effect_type,
            effect.formula,
            effect.target,
            effect.trigger_kind,
            effect.sort_order,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    ctx.item_map.insert(source_id, new_id);
    ctx.record("item", new_id, &source.name);
    Ok(())
}

/// Copy one actor, its images, abilities and inventory, re-pointed at the
/// copies made before it; a reference left behind is a declared loss.
async fn copy_actor_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    use crate::compendium::origin::ContentOrigin;

    let source = sqlx::query!(
        "SELECT label, description, actor_type, game_system_id, is_npc, scene_id,
                visible_to_players, is_unique
         FROM world_actors WHERE id = $1",
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;
    let label = source.label;

    // FR-015a: its own scene if that came along, else the
    // destination's active scene, else its oldest, else refused.
    let destination_scene = match ctx.scene_map.get(&source.scene_id) {
        Some(copied) => *copied,
        None => {
            let active: Option<Uuid> = sqlx::query_scalar!(
                "SELECT active_scene_id FROM worlds WHERE id = $1",
                ctx.destination_world_id,
            )
            .fetch_optional(&mut *conn)
            .await?
            .flatten();

            let landing = match active {
                Some(scene_id) => Some(scene_id),
                None => {
                    sqlx::query_scalar!(
                        "SELECT scene_id FROM scenes WHERE world_id = $1
                     ORDER BY created_at ASC LIMIT 1",
                        ctx.destination_world_id,
                    )
                    .fetch_optional(&mut *conn)
                    .await?
                }
            };

            match landing {
                Some(scene_id) => {
                    ctx.notes.push(format!(
                        "\"{label}\" was placed in this world's current scene, because the scene it came from was not in this collection."
                    ));
                    scene_id
                }
                None => {
                    return Err(CopyError(format!(
                        "\"{label}\" needs a scene to live in, and the destination world has none. \
                         Create a scene there first, or include one in the collection."
                    )));
                }
            }
        }
    };

    let new_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_actors (origin, id, world_id, scene_id, actor_type, game_system_id,
             label, description, created_by, owned_by, is_public, is_npc, visible_to_players,
             is_unique, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9, false, $10, $11, $12, $13, $13)",
        ContentOrigin::Authored as ContentOrigin,
        new_id,
        ctx.destination_world_id,
        destination_scene,
        source.actor_type,
        source.game_system_id,
        label,
        source.description,
        ctx.user_id,
        source.is_npc,
        source.visible_to_players,
        source.is_unique,
        now,
    )
    .execute(&mut *conn)
    .await?;

    // FR-018 and spec 044 FR-039: the imagery and its hero specs travel.
    let images = sqlx::query!(
        "SELECT role, asset_id, hero_spec FROM world_actor_images WHERE actor_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for image in images {
        sqlx::query!(
            "INSERT INTO world_actor_images (id, actor_id, role, asset_id, hero_spec,
                 created_by, updated_by, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $7)",
            Uuid::now_v7(),
            new_id,
            image.role,
            image.asset_id,
            image.hero_spec,
            ctx.user_id,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }
    // Spec 112 FR-019: a generated portrait or token keeps its record.
    crate::image_generation::provenance::copy_records(
        &mut *conn,
        crate::image_generation::provenance::AssetKind::Actor,
        source_id,
        None,
        new_id,
        None,
        ctx.destination_world_id,
        ctx.user_id,
    )
    .await?;

    // FR-014: an actor that knows an included ability must know the copy.
    let known = sqlx::query!(
        "SELECT ability_id, ability_name_snapshot FROM world_actor_abilities WHERE actor_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for row in known {
        let mapped = row
            .ability_id
            .and_then(|id| ctx.ability_map.get(&id).copied());
        if row.ability_id.is_some() && mapped.is_none() {
            ctx.note_missing_reference(&label, &row.ability_name_snapshot);
        }
        sqlx::query!(
            "INSERT INTO world_actor_abilities (id, actor_id, ability_id, ability_name_snapshot,
                 created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, $5)",
            Uuid::now_v7(),
            new_id,
            mapped,
            row.ability_name_snapshot,
            now,
        )
        .execute(&mut *conn)
        .await?;
    }

    let inventory = sqlx::query!(
        "SELECT item_id, item_name_snapshot, quantity FROM world_actor_inventory
         WHERE actor_id = $1",
        source_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    for row in inventory {
        let mapped = row.item_id.and_then(|id| ctx.item_map.get(&id).copied());
        if row.item_id.is_some() && mapped.is_none() {
            ctx.note_missing_reference(&label, &row.item_name_snapshot);
        }
        sqlx::query!(
            "INSERT INTO world_actor_inventory (id, actor_id, item_id, item_name_snapshot,
                 quantity, created_at, updated_at, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $7)",
            Uuid::now_v7(),
            new_id,
            mapped,
            row.item_name_snapshot,
            row.quantity,
            now,
            ctx.user_id,
        )
        .execute(&mut *conn)
        .await?;
    }

    crate::picture_references::copy::sheet(&mut *conn, ctx.references(), source_id, new_id).await?;
    crate::actor_affiliations::copy_pg(&mut *conn, ctx.user_id, source_id, new_id).await?;
    ctx.actor_map.insert(source_id, new_id);
    ctx.record("actor", new_id, &label);
    Ok(())
}

/// The copy itself (spec 026 FR-012 to FR-019), in one transaction: the share
/// re-read, the limit re-asserted, every member copied in dependency order,
/// then attack fields, adoptions and AI provenance carried. A failure
/// anywhere rolls back everything.
pub(super) async fn copy_in_transaction(
    conn: &mut sqlx::PgConnection,
    share_code: &str,
    collection_id: Uuid,
    copyable: &[CollectionMember],
    mut ctx: CopyContext,
) -> Result<CopyReceipt, CopyError> {
    use sqlx::Connection as _;

    let mut tx = conn.begin().await?;

    // Re-validate inside the transaction: the link may have been revoked
    // between the preview and the confirm.
    let share = load_active_share(&mut tx, share_code).await?;
    if share.collection_id != collection_id {
        return Err(CopyError(UNAVAILABLE.to_string()));
    }

    // FR-005a re-asserted: a concurrent add must not push a collection past
    // the limit between the preview and the copy.
    if copyable.len() as i64 > MAX_MEMBERS {
        return Err(CopyError(format!(
            "This collection holds more than the maximum of {MAX_MEMBERS} items"
        )));
    }

    // Order matters: abilities and items first, so an actor copied afterwards
    // can point at the copies rather than the originals (FR-014). A scene is
    // copied before actors so a copied actor could be placed in it.
    for member in copyable.iter().filter(|m| m.member_type == "ability") {
        copy_ability_pg(&mut tx, &mut ctx, member.member_id).await?;
    }
    for member in copyable.iter().filter(|m| m.member_type == "item") {
        copy_item_pg(&mut tx, &mut ctx, member.member_id).await?;
    }
    for member in copyable.iter().filter(|m| m.member_type == "scene") {
        crate::collections::scene_copy::copy_scene_pg(&mut tx, &mut ctx, member.member_id).await?;
    }
    for member in copyable.iter().filter(|m| m.member_type == "actor") {
        copy_actor_pg(&mut tx, &mut ctx, member.member_id).await?;
    }
    for member in copyable.iter().filter(|m| m.member_type == "lore") {
        copy_lore_pg(&mut tx, &mut ctx, member.member_id).await?;
    }

    // Spec 046: what each copied ability and item is as an attack, its
    // multiattack pointing at the copies made above.
    crate::combat::attack_fields::carry_copied_attack_fields_pg(
        &mut tx,
        &ctx.ability_map,
        &ctx.item_map,
    )
    .await?;

    record_adoptions_pg(&mut tx, &ctx).await?;
    carry_ai_provenance_pg(&mut tx, &ctx).await?;

    tx.commit().await?;
    Ok(CopyReceipt {
        created: ctx.created,
        fidelity_notes: ctx.notes,
    })
}

/// Spec 107 (FR-010): a copy of AI-assisted content is tagged as the original
/// was. From the maps, so dependents count too.
async fn carry_ai_provenance_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &CopyContext,
) -> Result<(), CopyError> {
    use crate::mcp::provenance::Kind;
    let maps = [
        (Kind::Ability, &ctx.ability_map),
        (Kind::Item, &ctx.item_map),
        (Kind::Actor, &ctx.actor_map),
        (Kind::LoreEntry, &ctx.lore_map),
    ];
    for (kind, map) in maps {
        for (from, to) in map {
            crate::mcp::provenance::copy_provenance(
                &mut *conn,
                kind,
                *from,
                *to,
                Some(ctx.destination_world_id),
            )
            .await?;
        }
    }
    Ok(())
}

/// ADR-079: one adoption per copied entity, in the copy's transaction, so a
/// takedown of the source reaches the copy. From the maps, so dependents
/// count too; scenes included.
async fn record_adoptions_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &CopyContext,
) -> Result<(), CopyError> {
    let maps = [
        ("ability", &ctx.ability_map),
        ("item", &ctx.item_map),
        ("actor", &ctx.actor_map),
        ("lore", &ctx.lore_map),
        ("scene", &ctx.scene_map),
    ];
    for (member_type, map) in maps {
        let Some(entity_type) = crate::collections::moderation_entity_type(member_type) else {
            continue;
        };
        for (source, copy) in map {
            crate::moderation::reach::record_adoption(
                &mut *conn,
                entity_type,
                *source,
                *copy,
                ctx.destination_world_id,
                ctx.user_id,
            )
            .await?;
        }
    }
    Ok(())
}

/// One lore entry, as a new root document in the destination world. The
/// revision history stays with the original.
async fn copy_lore_pg(
    conn: &mut sqlx::PgConnection,
    ctx: &mut CopyContext,
    source_id: Uuid,
) -> Result<(), CopyError> {
    let source = sqlx::query!(
        "SELECT title, slug, content FROM world_lore_entries WHERE id = $1 LIMIT 1",
        source_id,
    )
    .fetch_one(&mut *conn)
    .await?;

    // `UNIQUE (world_id, slug)`: copying twice into one world, or into the
    // world it came from, must produce two entries rather than a conflict.
    let slug = unique_lore_slug_pg(&mut *conn, ctx.destination_world_id, &source.slug).await?;

    let new_id = Uuid::now_v7();
    let now = chrono::Utc::now().naive_utc();
    sqlx::query!(
        "INSERT INTO world_lore_entries (id, world_id, title, slug, content,
             current_revision_id, created_by, created_at, updated_at, parent_id)
         VALUES ($1, $2, $3, $4, $5, NULL, $6, $7, $7, NULL)",
        new_id,
        ctx.destination_world_id,
        source.title,
        slug,
        source.content,
        ctx.user_id,
        now,
    )
    .execute(&mut *conn)
    .await?;

    crate::picture_references::copy::views(&mut *conn, ctx.references(), source_id, new_id).await?;
    ctx.lore_map.insert(source_id, new_id);
    ctx.record("lore", new_id, &source.title);
    Ok(())
}

/// A slug free in this world, derived from the source's.
async fn unique_lore_slug_pg(
    conn: &mut sqlx::PgConnection,
    world_id: Uuid,
    desired: &str,
) -> Result<String, CopyError> {
    let mut candidate = desired.to_string();
    let mut suffix = 1;
    loop {
        let taken = sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM world_lore_entries
               WHERE world_id = $1 AND slug = $2"#,
            world_id,
            candidate,
        )
        .fetch_one(&mut *conn)
        .await?;
        if taken == 0 {
            return Ok(candidate);
        }
        suffix += 1;
        candidate = format!("{desired}-{suffix}");
        if suffix > 1000 {
            return Err(CopyError(
                "Could not find a free name for a copied lore entry".to_string(),
            ));
        }
    }
}
