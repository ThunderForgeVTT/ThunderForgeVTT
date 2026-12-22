//! The relay between Discord and the server (spec 123 T012).
//!
//! - An interaction becomes a request (`discord_requests`); the server's
//!   outcome becomes the reply. A retried interaction is the same request and
//!   is answered once, by whoever asked first (FR-012).
//! - Posts (`discord_posts`) go to their world's channel at most once
//!   (FR-061): the cursor moves past a post before it is sent, so a restart
//!   never sends one twice.
//! - The state row says the companion is alive every 15 seconds.
//! - An invite post is a direct message to its member, with its link as a
//!   button; one Discord will not deliver is reported (`dm_undeliverable`).
//! - A member losing a role, where a world is registered, is reported
//!   (`role_lost`); the server decides what follows (spec 123 US5).
//! - Interactions run behind a bound (spec 127 US8): one that waits too
//!   long for a slot is told the companion is busy, never dropped silently.
//!
//! The companion decides nothing (FR-072): it asks and relays.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use sqlx::postgres::PgConnectOptions;
use thunderforge_discord_protocol::{
    DmUndeliverableBody, Outcome, PostKind, PostText, RefusalReason, RequestBody, RoleLostBody,
};
use tokio::sync::{Semaphore, watch};
use uuid::Uuid;

use crate::commands;
use crate::commands::join::roles_lost;
use crate::db::{Asked, Db, NewRequest, Wakes, run_listener};
use crate::gateway::{
    DiscordGateway, GatewayEvent, Interaction, LinkButton, Member, OutgoingMessage, Reply,
};
use crate::telemetry;

/// The label of an invite's button.
pub const INVITE_BUTTON: &str = "Join the world";

/// Said when the server does not answer in time.
pub const NO_ANSWER: &str = "ThunderForge did not answer in time. Please try again.";
/// Said for a command this companion does not offer.
pub const UNKNOWN_COMMAND: &str = "ThunderForge does not know that command.";
/// Said when every interaction slot stayed taken past the wait (spec 127
/// US8): the person tries again rather than hearing nothing.
pub const BUSY: &str = "ThunderForge is busy right now. Please try again in a moment.";
/// Said when the server is slow to decide (US7 scenario 7); the answer
/// replaces it when it comes.
pub const TAKING_LONGER: &str =
    "ThunderForge is taking longer than usual. The answer will appear here.";

/// The line a channel gets before what it missed while the companion was
/// away (US8 scenario 3, FR-061): that it is catching up, and how many
/// happenings older than the window were skipped.
pub fn catching_up(skipped: usize) -> String {
    match skipped {
        0 => "Catching up on what happened while ThunderForge's Discord companion was away.".to_owned(),
        1 => "Catching up on what happened while ThunderForge's Discord companion was away. 1 older happening was skipped.".to_owned(),
        n => format!(
            "Catching up on what happened while ThunderForge's Discord companion was away. {n} older happenings were skipped."
        ),
    }
}

#[derive(Debug, Clone)]
pub struct RelayConfig {
    /// The net under the outcome wake.
    pub outcome_poll: Duration,
    /// How long a person waits for the server before being told it did not
    /// answer (Discord keeps an interaction for 15 minutes).
    pub outcome_timeout: Duration,
    /// The net under the post wake.
    pub post_poll: Duration,
    pub post_batch: i64,
    /// Tries per post before it is dropped and the channel's error kept.
    pub post_attempts: u32,
    pub post_retry: Duration,
    pub heartbeat: Duration,
    /// After this long without an outcome the person is told it is taking
    /// longer; the answer follows when it comes (US7 scenario 7).
    pub slow_after: Duration,
    /// Posts missed for longer than this are skipped and counted, not
    /// posted (FR-061, an operator default).
    pub catch_up_window: Duration,
    /// How many interactions run at once (spec 127 US8).
    pub interaction_permits: usize,
    /// How long an interaction waits for a slot before it is told the
    /// companion is busy. Under Discord's 3 s to acknowledge.
    pub permit_wait: Duration,
}

/// Why [`run`] ended (spec 127 US8): `main` exits with success only on a
/// requested stop, so a closed gateway restarts the companion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayEnd {
    /// Told to stop.
    Stopped,
    /// Discord's connection ended on its own.
    GatewayClosed,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            outcome_poll: Duration::from_secs(1),
            outcome_timeout: Duration::from_secs(60),
            post_poll: Duration::from_secs(2),
            post_batch: 50,
            post_attempts: 3,
            post_retry: Duration::from_secs(2),
            heartbeat: Duration::from_secs(15),
            slow_after: Duration::from_secs(10),
            catch_up_window: Duration::from_secs(24 * 60 * 60),
            interaction_permits: 32,
            permit_wait: Duration::from_secs(2),
        }
    }
}

/// What relaying one interaction came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relayed {
    /// Answered with the server's outcome.
    Answered(Outcome),
    /// The same interaction was already asked; whoever asked first answers.
    Retry,
    /// The server did not decide in time; the person was told.
    NoAnswer,
    /// A command this companion does not offer; the person was told.
    Unknown,
    /// The database could not be reached; the person was told.
    Failed,
}

/// What the state row reports (FR-004): the application, its servers, and
/// the last error per server, by fixed reason.
#[derive(Debug, Default, Clone)]
struct Snapshot {
    application_name: Option<String>,
    guilds: BTreeMap<String, GuildSeen>,
    errors: BTreeMap<String, &'static str>,
}

/// A server, as the companion keeps it between heartbeats. Its members stay
/// here, in memory: everywhere, only the linked ones among them are reported
/// (research D2), by Discord id; where a world is registered, its roles and
/// its members' names and roles too, for the Game Master's invite picker and
/// role limits (research D13).
#[derive(Debug, Default, Clone)]
struct GuildSeen {
    name: String,
    channels: BTreeMap<String, String>,
    roles: BTreeMap<String, String>,
    members: BTreeMap<String, SeenMember>,
}

#[derive(Debug, Default, Clone)]
struct SeenMember {
    name: String,
    role_ids: Vec<String>,
}

impl SeenMember {
    fn of(member: Member) -> (String, Self) {
        (
            member.user_id,
            Self {
                name: member.display_name,
                role_ids: member.role_ids,
            },
        )
    }
}

impl GuildSeen {
    /// The state row's entry: channels, and the linked accounts among the
    /// members; where a world is registered, roles and members.
    fn report(&self, id: &str, linked: &BTreeSet<String>, registered: bool) -> serde_json::Value {
        let mut entry = json!({
            "id": id,
            "name": self.name,
            "channels": self
                .channels
                .iter()
                .map(|(id, name)| json!({"id": id, "name": name}))
                .collect::<Vec<_>>(),
            "linked_members": self
                .members
                .keys()
                .filter(|m| linked.contains(*m))
                .collect::<Vec<_>>(),
        });
        if registered {
            entry["roles"] = self
                .roles
                .iter()
                .map(|(id, name)| json!({"id": id, "name": name}))
                .collect();
            entry["members"] = self
                .members
                .iter()
                .map(|(id, m)| json!({"id": id, "name": m.name, "role_ids": m.role_ids}))
                .collect();
        }
        entry
    }
}

pub struct Relay<G> {
    gateway: Arc<G>,
    db: Db,
    wakes: Wakes,
    cfg: RelayConfig,
    /// The last post sent; read from the state row on first use.
    cursor: tokio::sync::Mutex<Option<i64>>,
    snapshot: Mutex<Snapshot>,
    /// The interaction slots.
    permits: Semaphore,
    /// Whether Discord said Ready and has not closed or refused since; the
    /// health check reads it.
    connected: Arc<AtomicBool>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl<G: DiscordGateway> Relay<G> {
    pub fn new(gateway: Arc<G>, db: Db, wakes: Wakes, cfg: RelayConfig) -> Self {
        Self {
            gateway,
            db,
            wakes,
            permits: Semaphore::new(cfg.interaction_permits.max(1)),
            cfg,
            cursor: tokio::sync::Mutex::new(None),
            snapshot: Mutex::default(),
            connected: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn gateway(&self) -> &G {
        &self.gateway
    }

    /// Whether the gateway is connected, as the health check reads it.
    pub fn gateway_connected(&self) -> Arc<AtomicBool> {
        self.connected.clone()
    }

    /// Run `work` for `interaction` once a slot is free. One that waits
    /// longer than `permit_wait` is told [`BUSY`] instead, and `None` comes
    /// back: none is dropped without a reply.
    pub async fn bounded<F, Fut, T>(&self, interaction: Interaction, work: F) -> Option<T>
    where
        F: FnOnce(Interaction) -> Fut,
        Fut: Future<Output = T>,
    {
        let Ok(Ok(_permit)) =
            tokio::time::timeout(self.cfg.permit_wait, self.permits.acquire()).await
        else {
            tracing::warn!("every interaction slot is taken; told the person to try again");
            self.answer(&interaction, BUSY, true).await;
            return None;
        };
        Some(work(interaction).await)
    }

    /// A slash command, through the bound.
    pub async fn admit(&self, interaction: Interaction) -> Option<Relayed> {
        self.bounded(interaction, |i| self.handle_interaction(i))
            .await
    }

    /// Ask the server for `body` on behalf of `interaction`, and answer with
    /// what it decides.
    pub async fn relay(&self, interaction: &Interaction, body: RequestBody) -> Relayed {
        let request = NewRequest {
            interaction_id: interaction.id.clone(),
            discord_user_id: interaction.user_id.clone(),
            guild_id: interaction.guild_id.clone(),
            channel_id: interaction.channel_id.clone(),
            body,
        };
        let id = match self.db.ask(&request).await {
            Ok(Asked::New(id)) => id,
            // Asked already: the first asker waits and answers.
            Ok(Asked::Retry) => return Relayed::Retry,
            Err(e) => {
                tracing::warn!(error = %e, "could not write a Discord request");
                self.answer(interaction, RefusalReason::Unavailable.text(), true)
                    .await;
                return Relayed::Failed;
            }
        };
        if let Err(e) = self.gateway.acknowledge(interaction, true).await {
            tracing::warn!(reason = e.reason, "could not acknowledge an interaction");
        }
        let mut waited = self
            .db
            .wait_for_outcome(
                id,
                &self.wakes.outcomes,
                self.cfg.outcome_poll,
                self.cfg.slow_after.min(self.cfg.outcome_timeout),
            )
            .await;
        if matches!(waited, Ok(None)) && self.cfg.slow_after < self.cfg.outcome_timeout {
            // Still deciding: say so, and keep waiting for the same request.
            self.reply(interaction, TAKING_LONGER, true).await;
            waited = self
                .db
                .wait_for_outcome(
                    id,
                    &self.wakes.outcomes,
                    self.cfg.outcome_poll,
                    self.cfg.outcome_timeout - self.cfg.slow_after,
                )
                .await;
        }
        match waited {
            Ok(Some(outcome)) => {
                self.reply(interaction, &outcome.text, outcome.ephemeral)
                    .await;
                Relayed::Answered(outcome)
            }
            Ok(None) => {
                self.reply(interaction, NO_ANSWER, true).await;
                Relayed::NoAnswer
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not read a Discord request's outcome");
                self.reply(interaction, RefusalReason::Unavailable.text(), true)
                    .await;
                Relayed::Failed
            }
        }
    }

    /// A slash command arrived.
    pub async fn handle_interaction(&self, interaction: Interaction) -> Relayed {
        match commands::request_for(&interaction) {
            Some(RequestBody::Invite(mut body)) => {
                // The member's roles as the companion sees them now (FR-037).
                body.member_role_ids = interaction
                    .guild_id
                    .as_deref()
                    .and_then(|guild| {
                        let snapshot = lock(&self.snapshot);
                        snapshot
                            .guilds
                            .get(guild)?
                            .members
                            .get(&body.member_discord_user_id)
                            .map(|m| m.role_ids.clone())
                    })
                    .unwrap_or_default();
                self.relay(&interaction, RequestBody::Invite(body)).await
            }
            Some(body) => self.relay(&interaction, body).await,
            None => {
                self.answer(&interaction, UNKNOWN_COMMAND, true).await;
                Relayed::Unknown
            }
        }
    }

    /// Acknowledge and reply at once.
    async fn answer(&self, interaction: &Interaction, text: &str, ephemeral: bool) {
        if let Err(e) = self.gateway.acknowledge(interaction, ephemeral).await {
            tracing::warn!(reason = e.reason, "could not acknowledge an interaction");
        }
        self.reply(interaction, text, ephemeral).await;
    }

    async fn reply(&self, interaction: &Interaction, text: &str, ephemeral: bool) {
        let reply = Reply {
            text: text.to_owned(),
            ephemeral,
        };
        if let Err(e) = self.gateway.reply(interaction, &reply).await {
            tracing::warn!(reason = e.reason, "could not reply to an interaction");
        }
    }

    /// Send every post after the cursor, oldest first. How many were sent.
    ///
    /// The first time, with no cursor kept, it starts after the newest post:
    /// a companion switched on later does not replay a world's history.
    ///
    /// The first time after a restart, with a cursor kept, what is waiting
    /// was missed while the companion was away (US8 scenario 3, FR-061):
    /// each channel is told it is catching up, then gets what it missed in
    /// the window, in order, once each; anything older is skipped and
    /// counted in that one line. A post older than the window is never
    /// posted, whenever it is found.
    pub async fn post_pending(&self) -> Result<usize, sqlx::Error> {
        let mut cursor = self.cursor.lock().await;
        let (mut at, resumed) = match *cursor {
            Some(at) => (at, false),
            None => match self.db.post_cursor().await? {
                Some(kept) => (kept, true),
                None => {
                    let newest = self.db.newest_post().await?;
                    self.db.save_post_cursor(newest).await?;
                    (newest, false)
                }
            },
        };
        *cursor = Some(at);
        let mut sent = 0;
        let mut announced: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        loop {
            let batch = self
                .db
                .posts_after(at, self.cfg.post_batch, self.cfg.catch_up_window)
                .await?;
            if batch.is_empty() {
                return Ok(sent);
            }
            if resumed {
                // What each channel missed beyond the window, counted before
                // anything is said.
                let mut skipped: BTreeMap<&str, usize> = BTreeMap::new();
                for post in batch
                    .iter()
                    .filter(|p| p.stale && p.text.is_some() && p.kind != Some(PostKind::Invite))
                {
                    if let Some(channel) = &post.channel_id {
                        *skipped.entry(channel.as_str()).or_default() += 1;
                    }
                }
                for post in batch
                    .iter()
                    .filter(|p| p.text.is_some() && p.kind != Some(PostKind::Invite))
                {
                    let Some(channel) = &post.channel_id else {
                        continue;
                    };
                    if announced.insert(channel.clone()) {
                        let line = catching_up(skipped.get(channel.as_str()).copied().unwrap_or(0));
                        self.send_post(channel, &PostText::new(line)).await;
                    }
                }
            }
            for post in batch {
                // At most once: past it before it is sent.
                self.db.save_post_cursor(post.id).await?;
                at = post.id;
                *cursor = Some(at);
                if post.kind == Some(PostKind::Invite) {
                    if let (Some(recipient), Some(text)) = (&post.recipient, &post.text) {
                        if self.send_invite(post.id, recipient, text).await {
                            sent += 1;
                            telemetry::post(post.kind, "sent");
                        } else {
                            telemetry::post(post.kind, "undeliverable");
                        }
                    }
                    continue;
                }
                if post.stale {
                    telemetry::post(post.kind, "stale");
                    continue;
                }
                let (Some(channel), Some(text)) = (&post.channel_id, &post.text) else {
                    continue;
                };
                if self.send_post(channel, text).await {
                    sent += 1;
                    telemetry::post(post.kind, "sent");
                } else {
                    telemetry::post(post.kind, "dropped");
                }
            }
        }
    }

    /// An invite: a direct message to its member alone, its link as a
    /// button. Discord refusing it (the member takes no direct messages from
    /// the server) is reported, so the Game Master is told.
    async fn send_invite(&self, post_id: i64, recipient: &str, text: &PostText) -> bool {
        let message = match text.link.as_deref() {
            Some(url) if url.starts_with("https://") || url.starts_with("http://") => {
                OutgoingMessage {
                    text: text.content.clone(),
                    button: Some(LinkButton {
                        label: INVITE_BUTTON.to_owned(),
                        url: url.to_owned(),
                    }),
                }
            }
            // A path alone (the instance's address unset) is no button.
            _ => OutgoingMessage::text(text.for_discord()),
        };
        let mut last = None;
        for attempt in 0..self.cfg.post_attempts.max(1) {
            if attempt > 0 {
                tokio::time::sleep(self.cfg.post_retry * attempt).await;
            }
            match self.gateway.send_dm(recipient, &message).await {
                Ok(_) => return true,
                Err(e) => last = Some(e),
            }
        }
        if let Some(e) = last {
            tracing::info!(reason = e.reason, "an invite could not be delivered");
        }
        let request = NewRequest {
            interaction_id: format!("dm:{post_id}"),
            discord_user_id: recipient.to_owned(),
            guild_id: None,
            channel_id: None,
            body: RequestBody::DmUndeliverable(DmUndeliverableBody { post_id }),
        };
        if let Err(e) = self.db.ask(&request).await {
            tracing::warn!(error = %e, "could not report an undelivered invite");
        }
        false
    }

    async fn send_post(&self, channel_id: &str, text: &PostText) -> bool {
        let message = OutgoingMessage::text(text.for_discord());
        let mut last = None;
        for attempt in 0..self.cfg.post_attempts.max(1) {
            if attempt > 0 {
                tokio::time::sleep(self.cfg.post_retry * attempt).await;
            }
            match self.gateway.post(channel_id, &message).await {
                Ok(_) => return true,
                Err(e) => last = Some(e),
            }
        }
        if let Some(e) = last {
            tracing::warn!(reason = e.reason, "a post was dropped");
            lock(&self.snapshot)
                .errors
                .insert(channel_id.to_owned(), e.reason);
        }
        false
    }

    /// Write the state row now.
    pub async fn heartbeat(&self) -> Result<(), sqlx::Error> {
        // Read before the snapshot is taken: no lock is held across it.
        let linked = self.db.linked_accounts().await?;
        let registered = self.db.registered_guilds().await?;
        let snapshot = lock(&self.snapshot).clone();
        let guilds: Vec<_> = snapshot
            .guilds
            .iter()
            .map(|(id, seen)| seen.report(id, &linked, registered.contains(id)))
            .collect();
        self.db
            .heartbeat(
                snapshot.application_name.as_deref(),
                &json!(guilds),
                &json!(snapshot.errors),
            )
            .await
    }

    /// What to do with something Discord said (interactions excepted, which
    /// [`run`] hands to their own task).
    pub(crate) async fn on_event(&self, event: GatewayEvent) {
        match event {
            GatewayEvent::Ready {
                application_name,
                guild_ids,
            } => {
                self.connected.store(true, Ordering::Release);
                let mut snapshot = lock(&self.snapshot);
                snapshot.application_name = application_name;
                for id in guild_ids {
                    snapshot.guilds.entry(id).or_default();
                }
                snapshot.errors.remove("companion");
            }
            GatewayEvent::GuildAvailable(guild) => {
                let registered = self
                    .gateway
                    .register_commands(&guild.id, &commands::all())
                    .await;
                let members = self.gateway.guild_members(&guild.id).await;
                {
                    let mut snapshot = lock(&self.snapshot);
                    let error = match (&registered, &members) {
                        (Err(e), _) | (_, Err(e)) => Some(e.reason),
                        _ => None,
                    };
                    match error {
                        None => snapshot.errors.remove(&guild.id),
                        Some(reason) => snapshot.errors.insert(guild.id.clone(), reason),
                    };
                    snapshot.guilds.insert(
                        guild.id,
                        GuildSeen {
                            name: guild.name,
                            channels: guild.channels.into_iter().map(|c| (c.id, c.name)).collect(),
                            roles: guild.roles.into_iter().map(|r| (r.id, r.name)).collect(),
                            members: members
                                .unwrap_or_default()
                                .into_iter()
                                .map(SeenMember::of)
                                .collect(),
                        },
                    );
                }
                // Said at once, so the server knows the new server before
                // the next beat.
                if let Err(e) = self.heartbeat().await {
                    tracing::warn!(error = %e, "could not write the companion's state");
                }
            }
            GatewayEvent::GuildRemoved { guild_id } => {
                let mut snapshot = lock(&self.snapshot);
                snapshot.guilds.remove(&guild_id);
                snapshot.errors.remove(&guild_id);
            }
            GatewayEvent::ChannelUpdated { guild_id, channel } => {
                if let Some(seen) = lock(&self.snapshot).guilds.get_mut(&guild_id) {
                    seen.channels.insert(channel.id, channel.name);
                }
            }
            GatewayEvent::ChannelRemoved {
                guild_id,
                channel_id,
            } => {
                if let Some(seen) = lock(&self.snapshot).guilds.get_mut(&guild_id) {
                    seen.channels.remove(&channel_id);
                }
            }
            GatewayEvent::Refused { reason } => {
                tracing::error!(reason, "Discord refused the companion");
                self.connected.store(false, Ordering::Release);
                lock(&self.snapshot)
                    .errors
                    .insert("companion".to_owned(), reason);
            }
            // Membership, for the state row (research D2), and role loss
            // (US5, T039).
            GatewayEvent::MemberUpdated { guild_id, member } => {
                let after = member.role_ids.clone();
                let user_id = member.user_id.clone();
                let before = {
                    let mut snapshot = lock(&self.snapshot);
                    let Some(seen) = snapshot.guilds.get_mut(&guild_id) else {
                        return;
                    };
                    let (id, now) = SeenMember::of(member);
                    seen.members.insert(id, now).map(|m| m.role_ids)
                };
                if let Some(before) = before
                    && !roles_lost(&before, &after).is_empty()
                {
                    self.report_role_loss(&guild_id, &user_id, after).await;
                }
            }
            GatewayEvent::MemberRemoved { guild_id, user_id } => {
                if let Some(seen) = lock(&self.snapshot).guilds.get_mut(&guild_id) {
                    seen.members.remove(&user_id);
                }
            }
            GatewayEvent::RoleUpdated { guild_id, role } => {
                if let Some(seen) = lock(&self.snapshot).guilds.get_mut(&guild_id) {
                    seen.roles.insert(role.id, role.name);
                }
            }
            GatewayEvent::RoleRemoved { guild_id, role_id } => {
                if let Some(seen) = lock(&self.snapshot).guilds.get_mut(&guild_id) {
                    seen.roles.remove(&role_id);
                }
            }
            GatewayEvent::Interaction(_) => {}
        }
    }
}

impl<G: DiscordGateway> Relay<G> {
    /// A member of `guild_id` lost a role and now holds `roles`: told to the
    /// server where a world is registered there, never elsewhere.
    async fn report_role_loss(&self, guild_id: &str, member: &str, roles: Vec<String>) {
        match self.db.registered_guilds().await {
            Ok(registered) if registered.contains(guild_id) => {}
            Ok(_) => return,
            Err(e) => {
                tracing::warn!(error = %e, "could not read where worlds are registered");
                return;
            }
        }
        let request = NewRequest {
            interaction_id: format!("role_lost:{}", Uuid::now_v7()),
            discord_user_id: member.to_owned(),
            guild_id: Some(guild_id.to_owned()),
            channel_id: None,
            body: RequestBody::RoleLost(RoleLostBody {
                member_discord_user_id: member.to_owned(),
                member_role_ids: roles,
            }),
        };
        if let Err(e) = self.db.ask(&request).await {
            tracing::warn!(error = %e, "could not report a role loss");
        }
    }
}

/// Run the companion until Discord closes or `stop`: its listener, its post
/// loop, its heartbeat and Discord's events. Says which ended it.
pub async fn run<G: DiscordGateway>(
    relay: Arc<Relay<G>>,
    listen: PgConnectOptions,
    mut stop: watch::Receiver<bool>,
) -> RelayEnd {
    let listener = tokio::spawn(run_listener(listen, relay.wakes.clone(), stop.clone()));

    let posts = {
        let relay = relay.clone();
        let mut stop = stop.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = relay.post_pending().await {
                    tracing::warn!(error = %e, "could not read posts; trying again");
                }
                tokio::select! {
                    _ = relay.wakes.posts.notified() => {}
                    _ = tokio::time::sleep(relay.cfg.post_poll) => {}
                    _ = stop.changed() => return,
                }
            }
        })
    };

    let heartbeat = {
        let relay = relay.clone();
        let mut stop = stop.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = relay.heartbeat().await {
                    tracing::warn!(error = %e, "could not write the companion's state");
                }
                tokio::select! {
                    _ = tokio::time::sleep(relay.cfg.heartbeat) => {}
                    _ = stop.changed() => return,
                }
            }
        })
    };

    let end = loop {
        let event = tokio::select! {
            event = relay.gateway.next_event() => event,
            _ = stop.changed() => break RelayEnd::Stopped,
        };
        match event {
            None => break RelayEnd::GatewayClosed,
            Some(GatewayEvent::Interaction(interaction)) => {
                let relay = relay.clone();
                tokio::spawn(async move {
                    relay.admit(interaction).await;
                });
            }
            Some(other) => relay.on_event(other).await,
        }
    };
    relay.connected.store(false, Ordering::Release);

    // One last word on the way out, then the loops stop with the watch.
    let _ = relay.heartbeat().await;
    for task in [listener, posts, heartbeat] {
        task.abort();
    }
    end
}
