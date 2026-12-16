//! Shop listings, and buying from one.

use super::*;

// ============================================================================
// createShopListing / purchaseFromShop (spec 020, FR-004/FR-005/FR-005a)
// ============================================================================

pub(crate) async fn load_stock_quantity(
    conn: &mut PgConnection,
    actor_id: Uuid,
    item_id: Uuid,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT quantity FROM world_actor_inventory
         WHERE actor_id = $1 AND item_id = $2 LIMIT 1",
        actor_id,
        item_id
    )
    .fetch_optional(&mut *conn)
    .await
    .map(|v| v.unwrap_or(0))
}

pub(crate) fn build_graphql_shop_listing(
    row: GenieShopListing,
    stock_quantity: i32,
) -> GraphQLGenieShopListing {
    GraphQLGenieShopListing {
        id: row.id,
        actor_id: row.actor_id,
        item_id: row.item_id,
        price_kind: row.price_kind,
        price_resource_type: row.price_resource_type,
        price_resource_amount: row.price_resource_amount,
        price_item_id: row.price_item_id,
        price_item_quantity: row.price_item_quantity,
        stock_quantity,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn create_shop_listing_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    actor_id: Uuid,
    item_id: Uuid,
    price_kind: GenieShopPriceKind,
    price_resource_type: Option<String>,
    price_resource_amount: Option<i32>,
    price_item_id: Option<Uuid>,
    price_item_quantity: Option<i32>,
) -> GraphQLResult<GraphQLGenieShopListing> {
    let is_resource_price = price_resource_type.is_some() && price_resource_amount.is_some();
    let is_item_price = price_item_id.is_some() && price_item_quantity.is_some();
    if is_resource_price == is_item_price {
        return Err(Error::new(
            "Exactly one of a resource price or an item price must be configured",
        ));
    }
    match price_kind {
        GenieShopPriceKind::Resource if !is_resource_price => {
            return Err(Error::new(
                "priceKind is RESOURCE but no resource price was provided",
            ));
        }
        GenieShopPriceKind::Item if !is_item_price => {
            return Err(Error::new(
                "priceKind is ITEM but no item price was provided",
            ));
        }
        _ => {}
    }

    let mut conn = acquire(state).await?;
    let world_id = world_of_actor(&mut conn, actor_id).await?;

    if !is_dm_of_world_on(&mut conn, user_id, is_admin, world_id).await {
        return Err(Error::new("Only the GM may create a shop listing"));
    }
    refuse_if_paused_pg(&mut conn, world_id).await?;

    let listing = sqlx::query_as!(
        GenieShopListing,
        "INSERT INTO world_genie_shop_listings
             (actor_id, item_id, price_kind, price_resource_type, price_resource_amount,
              price_item_id, price_item_quantity, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
         RETURNING id, actor_id, item_id, price_kind, price_resource_type,
                   price_resource_amount, price_item_id, price_item_quantity, created_by,
                   created_at",
        actor_id,
        item_id,
        price_kind.as_db_str(),
        price_resource_type,
        price_resource_amount,
        price_item_id,
        price_item_quantity,
        user_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| Error::new(format!("Failed to create shop listing: {e}")))?;

    let stock_quantity = load_stock_quantity(&mut conn, actor_id, item_id)
        .await
        .map_err(|e| Error::new(format!("Failed to load stock: {e}")))?;

    Ok(build_graphql_shop_listing(listing, stock_quantity))
}

/// FR-005/FR-005a: atomic purchase. Verifies the buyer can afford the
/// listing's configured price (resource balance or held item quantity),
/// deducts/transfers that price, transfers one unit of the listed item,
/// and performs a single atomic conditional stock decrement — all in one
/// transaction, so two buyers racing for the last unit can't both
/// succeed (the losing UPDATE affects 0 rows and the whole transaction
/// rolls back with a clean "out of stock" error).
pub async fn purchase_from_shop_impl(
    state: &AppState,
    user_id: Uuid,
    is_admin: bool,
    listing_id: Uuid,
    buyer_actor_id: Uuid,
) -> GraphQLResult<GraphQLGenieShopListing> {
    require_caller_controls_actor(state, user_id, is_admin, buyer_actor_id).await?;
    let mut conn = acquire(state).await?;
    let buyer_world_id = world_of_actor(&mut conn, buyer_actor_id).await?;
    refuse_if_paused_pg(&mut conn, buyer_world_id).await?;

    let listing = sqlx::query_as!(
        GenieShopListing,
        "SELECT id, actor_id, item_id, price_kind, price_resource_type, price_resource_amount,
                price_item_id, price_item_quantity, created_by, created_at
         FROM world_genie_shop_listings WHERE id = $1 LIMIT 1",
        listing_id
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|_| Error::new("Shop listing not found"))?;

    // A resource-priced purchase needs an active Genie session to draw
    // holdings from — `load_holding_quantity`/`set_holding_quantity` are
    // keyed by session_id. An item-priced (barter) purchase touches only
    // world_actor_inventory and needs no session at all.
    let session_id = if listing.price_kind == "resource" {
        let world_id = world_of_actor(&mut conn, listing.actor_id).await?;
        let session = sqlx::query_as!(
            GenieSession,
            "SELECT id, world_id, wishes_remaining, doom_clock_current, doom_clock_max, status,
                    created_by, created_at, updated_at
             FROM world_genie_sessions WHERE world_id = $1 AND status = 'active' LIMIT 1",
            world_id
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|_| Error::new("There is no active Genie session for this world"))?;
        Some(session.id)
    } else {
        None
    };

    let world_id_for_event = world_of_actor(&mut conn, listing.actor_id).await?;
    // The seller's world is the one written to. A buyer from another world
    // was gated on theirs above.
    refuse_if_paused_pg(&mut conn, world_id_for_event).await?;

    let updated_listing = async {
        let mut tx = conn.begin().await?;
        // FR-005a: atomic conditional stock decrement first — if this
        // affects 0 rows, either the listing never had stock or a
        // concurrent purchase just took the last unit; either way,
        // fail cleanly with no other state touched.
        let decremented = sqlx::query!(
            "UPDATE world_actor_inventory
             SET quantity = quantity - 1, updated_at = $3, updated_by = $4
             WHERE actor_id = $1 AND item_id = $2 AND quantity > 0",
            listing.actor_id,
            listing.item_id,
            Utc::now().naive_utc(),
            user_id
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();

        if decremented == 0 {
            return Err(TxError::Msg("This item is out of stock".to_string()));
        }

        // Pay the price.
        if listing.price_kind == "resource" {
            let resource_type = listing.price_resource_type.clone().unwrap_or_default();
            let amount = listing.price_resource_amount.unwrap_or(0);
            let session_id =
                session_id.expect("resource-priced listing always resolves a session_id above");
            let current =
                load_holding_quantity(&mut tx, session_id, buyer_actor_id, &resource_type)
                    .await
                    .map_err(TxError::Msg)?;
            if current < amount {
                return Err(TxError::Msg(
                    "You do not have enough of this resource to afford this purchase".to_string(),
                ));
            }
            set_holding_quantity(
                &mut tx,
                session_id,
                buyer_actor_id,
                &resource_type,
                current - amount,
            )
            .await
            .map_err(TxError::Msg)?;
        } else {
            let required_item_id = listing
                .price_item_id
                .expect("item-priced listing always has price_item_id");
            let required_qty = listing.price_item_quantity.unwrap_or(0);
            let held_qty = load_stock_quantity(&mut tx, buyer_actor_id, required_item_id).await?;
            if held_qty < required_qty {
                return Err(TxError::Msg(
                    "You do not hold the required item(s) to afford this purchase".to_string(),
                ));
            }
            // Remove the traded-in item from the buyer, add it to the
            // seller's inventory (the NPC "collects" what it's paid).
            sqlx::query!(
                "UPDATE world_actor_inventory
                 SET quantity = quantity - $3, updated_at = $4, updated_by = $5
                 WHERE actor_id = $1 AND item_id = $2",
                buyer_actor_id,
                required_item_id,
                required_qty,
                Utc::now().naive_utc(),
                user_id
            )
            .execute(&mut *tx)
            .await?;
            grant_item_to_actor_in_tx(
                &mut tx,
                listing.actor_id,
                required_item_id,
                required_qty,
                user_id,
            )
            .await?;
        }

        // Transfer the listed item to the buyer.
        grant_item_to_actor_in_tx(&mut tx, buyer_actor_id, listing.item_id, 1, user_id).await?;

        let _ = record_world_event_pg(
            &mut tx,
            world_id_for_event,
            EVENT_CODE_GENIE_SESSION_STATE,
            Some(serde_json::json!({
                "kind": "purchase",
                "listing_id": listing.id,
                "buyer_actor_id": buyer_actor_id,
                "seller_actor_id": listing.actor_id,
                "item_id": listing.item_id,
            })),
            user_id,
        )
        .await;

        tx.commit().await?;
        Ok(listing.clone())
    }
    .await
    .map_err(|e: TxError| Error::new(String::from(e)))?;

    let stock_quantity =
        load_stock_quantity(&mut conn, updated_listing.actor_id, updated_listing.item_id)
            .await
            .map_err(|e| Error::new(format!("Failed to load stock: {e}")))?;

    Ok(build_graphql_shop_listing(updated_listing, stock_quantity))
}
