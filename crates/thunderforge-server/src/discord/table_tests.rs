//! A table for spec 123's roll and post tests: a 5e world with its Game
//! Master and one player who claimed a character, registered in a Discord
//! channel, both people linked. Rows are written directly, as the
//! registration and linking stories would leave them.
//!
//! The flag is written on for every case here, as the sheet import tests do:
//! no test of these switches the instance's flag off under another.

use serde_json::json;
use thunderforge_discord_protocol::{Outcome, PostChoices};
use uuid::Uuid;

use crate::graphql::mutations_roll_check::tests::{state_with_real_packs, world_with_actor};
use crate::state::AppState;
use crate::test_support::db_sync;
use crate::test_support::own_connection;
use crate::test_support::pg::{insert_test_user, insert_test_world_member, test_db};

pub struct Table {
    pub state: AppState,
    pub gm: Uuid,
    pub player: Uuid,
    pub world: Uuid,
    /// The player's claimed character.
    pub actor: Uuid,
    pub guild: String,
    pub channel: String,
    pub gm_discord: String,
    pub player_discord: String,
}

pub const ALL_ON: PostChoices = PostChoices {
    rolls: true,
    sessions: true,
    recaps: true,
    joins: true,
};

pub const ALL_OFF: PostChoices = PostChoices {
    rolls: false,
    sessions: false,
    recaps: false,
    joins: false,
};

pub fn flag_on() {
    let now = chrono::Utc::now().naive_utc();
    db_sync(move |c| {
        Box::pin(async move {
            sqlx::query!(
                "INSERT INTO instance_settings (key, value, updated_at, created_at)
                 VALUES ($1, 'true', $2, $2)
                 ON CONFLICT (key) DO UPDATE SET value = 'true'",
                crate::settings::features::DISCORD_COMPANION,
                now,
            )
            .execute(c)
            .await
        })
    })
    .expect("flag written");
}

fn unique(prefix: &str) -> String {
    format!("{prefix}{}", Uuid::new_v4().simple())
}

pub async fn link(user: Uuid, discord_user_id: &str) {
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "INSERT INTO discord_links (user_id, discord_user_id) VALUES ($1, $2)",
        user,
        discord_user_id,
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

pub async fn set_choices(world: Uuid, choices: PostChoices) {
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "UPDATE discord_registrations SET post_choices = $2 WHERE world_id = $1",
        world,
        choices.to_json(),
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

/// A table whose channel hears `choices`.
pub async fn table(choices: PostChoices) -> Table {
    flag_on();
    let state = state_with_real_packs();
    let (gm, world, actor) = world_with_actor(&state, "dnd5e");
    let player = {
        let mut db = test_db();
        let player = insert_test_user(&mut db);
        insert_test_world_member(&mut db, world, player, "Player");
        player
    };
    let (guild, channel) = (unique("g"), unique("c"));
    let (gm_discord, player_discord) = (unique("dg"), unique("dp"));
    {
        let mut conn = own_connection().await.unwrap();
        let member: Uuid = sqlx::query_scalar!(
            "SELECT id FROM world_members WHERE world_id = $1 AND user_id = $2",
            world,
            player
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO world_actor_claims (actor_id, world_member_id) VALUES ($1, $2)",
            actor,
            member
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO world_actor_permissions (id, actor_id, user_id, level, granted_by_claim)
             VALUES ($1, $2, $3, 'Editor', true)",
            Uuid::now_v7(),
            actor,
            player
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        sqlx::query!(
            "INSERT INTO discord_registrations (world_id, guild_id, channel_id, registered_by, post_choices)
             VALUES ($1, $2, $3, $4, $5)",
            world,
            guild,
            channel,
            gm,
            choices.to_json(),
        )
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    link(gm, &gm_discord).await;
    link(player, &player_discord).await;
    Table {
        state,
        gm,
        player,
        world,
        actor,
        guild,
        channel,
        gm_discord,
        player_discord,
    }
}

impl Table {
    /// A request as the companion writes it, from `discord_user` in this
    /// table's channel, decided at once. Its outcome.
    pub async fn ask(&self, discord_user: &str, kind: &str, body: serde_json::Value) -> Outcome {
        self.ask_in(discord_user, &self.channel, kind, body).await
    }

    pub async fn ask_in(
        &self,
        discord_user: &str,
        channel: &str,
        kind: &str,
        body: serde_json::Value,
    ) -> Outcome {
        let id = Uuid::now_v7();
        {
            let mut conn = own_connection().await.unwrap();
            sqlx::query!(
                "INSERT INTO discord_requests (id, interaction_id, kind, discord_user_id, guild_id, channel_id, body)
                 VALUES ($1, $2, $3, $4, $5, $6, $7)",
                id,
                unique("i"),
                kind,
                discord_user,
                self.guild,
                channel,
                body,
            )
            .execute(&mut *conn)
            .await
            .unwrap();
        }
        assert_eq!(
            super::requests::decide_one(&self.state, Some(true), Some(id))
                .await
                .unwrap(),
            Some(id)
        );
        let mut conn = own_connection().await.unwrap();
        let outcome = sqlx::query_scalar!("SELECT outcome FROM discord_requests WHERE id = $1", id)
            .fetch_one(&mut *conn)
            .await
            .unwrap()
            .expect("decided");
        serde_json::from_value(outcome).unwrap()
    }

    pub async fn roll(&self, discord_user: &str, expression: &str, secret: bool) -> Outcome {
        self.ask(
            discord_user,
            "roll",
            json!({"expression": expression, "secret_to_gm": secret}),
        )
        .await
    }

    pub async fn check(&self, discord_user: &str, name: &str) -> Outcome {
        self.ask(discord_user, "check", json!({"name": name})).await
    }

    /// The world's rolls: id, roller, visibility, source, actor, check,
    /// total; oldest first.
    pub async fn rolls(&self) -> Vec<Roll> {
        let mut conn = own_connection().await.unwrap();
        sqlx::query_as!(
            Roll,
            "SELECT id, triggered_by, visibility, source, actor_id, check_id, result_value,
                    speaker_token_id
             FROM world_roll_records WHERE world_id = $1 ORDER BY created_at, id",
            self.world
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap()
    }

    /// The world's posts: key, kind, content; oldest first.
    pub async fn posts(&self) -> Vec<(String, String, String)> {
        let mut conn = own_connection().await.unwrap();
        sqlx::query!(
            "SELECT happening_key, kind, text FROM discord_posts WHERE world_id = $1 ORDER BY id",
            self.world
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap()
        .into_iter()
        .map(|row| {
            let text: thunderforge_discord_protocol::PostText =
                serde_json::from_value(row.text).unwrap();
            (row.happening_key, row.kind, text.content)
        })
        .collect()
    }

    pub async fn username(&self, user: Uuid) -> String {
        let mut conn = own_connection().await.unwrap();
        sqlx::query_scalar!("SELECT username FROM users WHERE id = $1", user)
            .fetch_one(&mut *conn)
            .await
            .unwrap()
    }
}

#[derive(Debug, Clone)]
pub struct Roll {
    pub id: Uuid,
    pub triggered_by: Uuid,
    pub visibility: String,
    pub source: String,
    pub actor_id: Option<Uuid>,
    pub check_id: Option<String>,
    pub result_value: f64,
    pub speaker_token_id: Option<Uuid>,
}
