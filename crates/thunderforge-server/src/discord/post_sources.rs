//! Where a world's Discord posts come from (spec 123 T046, US8, FR-060).
//!
//! Each function here is called by the code that made a happening, on the
//! connection it already holds (never a second one: a nested checkout
//! starves the pool), after the happening is kept. It renders what a player
//! of the world sees of it and hands it to [`super::posts::queue_post`],
//! once per happening. A post that cannot be queued is logged and dropped:
//! it never takes back the roll, the session or the recap it is about.
//!
//! Nothing is queued unless the flag is on, the world is registered and not
//! broken, and its post choices include the kind. The registration is read
//! first, so a world without Discord pays one indexed read per happening
//! and the settings are read only for a world that posts.
//!
//! What a player sees (FR-013, research D6):
//!
//! - a roll for everyone: who rolled (the speaker's name only where players
//!   may read it), its label, formula, dice and total;
//! - a roll for the Game Master's eyes: that it happened, nothing of what it
//!   was, as the table's masked card says; and once the Game Master reveals
//!   it, the whole roll;
//! - a roll for the Game Master only: nothing, revealed or not (owner,
//!   2026-12-21).

use std::collections::HashMap;

use sqlx::PgConnection;
use thunderforge_dice::{ResolutionKind, RollResolution};
use thunderforge_discord_protocol::{PostChoices, PostKind, PostText};
use uuid::Uuid;

use super::posts::queue_post;
use crate::rolls::visibility::Visibility;
use crate::settings::features::DISCORD_COMPANION;
use crate::state::AppState;

/// Whether `world_id`'s channel hears `kind` now: the world is registered
/// and not broken, its choices include `kind`, and the flag is on.
pub async fn world_posts(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
    kind: PostKind,
) -> Result<bool, sqlx::Error> {
    let registration = sqlx::query!(
        "SELECT state, post_choices FROM discord_registrations WHERE world_id = $1",
        world_id
    )
    .fetch_optional(&mut *conn)
    .await?;
    let Some(registration) = registration else {
        return Ok(false);
    };
    if registration.state != "registered"
        || !PostChoices::from_json(&registration.post_choices).allows(kind)
    {
        return Ok(false);
    }
    Ok(flag_on(conn, state).await)
}

/// The flag, read on the caller's connection.
async fn flag_on(conn: &mut PgConnection, state: &AppState) -> bool {
    match crate::settings::resolver::resolve_all_on(conn, state).await {
        Ok(settings) => crate::settings::features::is_on(&settings, DISCORD_COMPANION),
        Err(e) => {
            tracing::warn!(error = %e, "could not read the Discord flag; not posting");
            false
        }
    }
}

/// A link to `path` in the world, when the instance knows its public origin.
fn world_link(world_id: Uuid, path: &str) -> Option<String> {
    let origin = crate::settings::registry::read_env("THUNDERFORGE_PUBLIC_URL")?;
    let origin = origin.trim().trim_end_matches('/');
    (!origin.is_empty()).then(|| format!("{origin}/world/{world_id}{path}"))
}

fn logged<T>(what: &str, result: Result<T, sqlx::Error>) -> Option<T> {
    result
        .inspect_err(|e| tracing::warn!(error = %e, "could not queue a Discord post for {what}"))
        .ok()
}

/// One roll, as the post needs it.
#[derive(Debug, Clone)]
pub struct RollFacts {
    pub id: Uuid,
    pub visibility: Visibility,
    pub revealed: bool,
    /// The roller's name, as every card shows it.
    pub roller: String,
    /// The token it was said as, by the name players read ("Someone" where
    /// they may not).
    pub speaker: Option<String>,
    pub label: Option<String>,
    pub formula: String,
    pub resolution: RollResolution,
}

/// The total as the table shows it.
fn total(resolution: &RollResolution) -> String {
    match resolution.kind {
        ResolutionKind::Total(value) => format_number(value),
        ResolutionKind::SuccessCount(1) => "1 success".to_owned(),
        ResolutionKind::SuccessCount(n) => format!("{n} successes"),
    }
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// The dice as the table shows them: a die the formula dropped is struck.
fn dice(resolution: &RollResolution) -> String {
    let shown: Vec<String> = resolution
        .dice
        .iter()
        .map(|die| {
            if die.kept {
                die.final_value.to_string()
            } else {
                format!("~~{}~~", die.final_value)
            }
        })
        .collect();
    format!("[{}]", shown.join(", "))
}

/// Text a person typed (a name, a roll's label, a formula and the dice
/// labels in it), escaped so Discord shows it as written and never as
/// markdown (spec 128 FR-007). Mentions cannot ping either way: posts allow
/// none.
pub fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '~' | '|' | '`' | '>' | '<' | '#') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Who a whole roll is said by.
fn who(roll: &RollFacts) -> String {
    let roller = escape_markdown(&roll.roller);
    match &roll.speaker {
        Some(speaker) if *speaker != roll.roller => {
            format!("{} ({roller})", escape_markdown(speaker))
        }
        _ => roller,
    }
}

/// The whole roll, in one line.
fn whole(roll: &RollFacts) -> String {
    let formula = escape_markdown(&roll.formula);
    let what = match &roll.label {
        Some(label) => format!("{}: {formula}", escape_markdown(label)),
        None => formula,
    };
    format!(
        "{} {} = {}",
        what,
        dice(&roll.resolution),
        total(&roll.resolution)
    )
}

/// A whole roll as one line: who rolled what, its dice and total.
pub fn roll_line(roll: &RollFacts) -> String {
    format!("{} rolled {}", who(roll), whole(roll))
}

/// What the channel is told of a roll just made, or nothing.
pub fn roll_made_text(roll: &RollFacts) -> Option<PostText> {
    match roll.visibility {
        Visibility::GmOnly => None,
        // As the masked card: who, and that it was for the Game Master.
        Visibility::GmEyes if !roll.revealed => Some(PostText::new(format!(
            "{} rolled for the GM: ****",
            escape_markdown(&roll.roller)
        ))),
        _ => Some(PostText::new(roll_line(roll))),
    }
}

/// What the channel is told when the Game Master reveals a roll for their
/// eyes, or nothing.
pub fn roll_revealed_text(roll: &RollFacts) -> Option<PostText> {
    match roll.visibility {
        Visibility::GmEyes if roll.revealed => Some(PostText::new(format!(
            "Revealed: {} rolled {}",
            who(roll),
            whole(roll)
        ))),
        _ => None,
    }
}

/// The rolls `ids` of `world_id`, as a player of the world may read their
/// names.
pub async fn roll_facts(
    conn: &mut PgConnection,
    world_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<RollFacts>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT id, triggered_by, formula, detail, result_value, visibility, label,
                revealed_at, speaker_token_id, speaker_label
         FROM world_roll_records
         WHERE id = ANY($1) AND world_id = $2
         ORDER BY created_at, id",
        ids,
        world_id,
    )
    .fetch_all(&mut *conn)
    .await?;
    let rollers: Vec<Uuid> = rows.iter().map(|r| r.triggered_by).collect();
    let names: HashMap<Uuid, String> =
        crate::graphql::queries::roll::usernames_pg(conn, &rollers).await?;
    let speakers: Vec<Uuid> = rows.iter().filter_map(|r| r.speaker_token_id).collect();
    let readable =
        crate::auth::npc_visibility::readable_token_names_sync_pg(conn, &speakers).await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let resolution = serde_json::from_value(row.detail).unwrap_or(RollResolution {
                formula: row.formula.clone(),
                dice: Vec::new(),
                kind: ResolutionKind::Total(row.result_value),
            });
            RollFacts {
                id: row.id,
                visibility: Visibility::parse(&row.visibility),
                revealed: row.revealed_at.is_some(),
                roller: names.get(&row.triggered_by).cloned().unwrap_or_default(),
                // As a player reads it (spec 103 R5).
                speaker: crate::graphql::speaker::speaker_label(
                    false,
                    &readable,
                    row.speaker_token_id,
                    row.speaker_label,
                ),
                label: row.label,
                formula: row.formula,
                resolution,
            }
        })
        .collect())
}

/// Rolls just kept: each is posted once (`roll:<id>`) when the world posts
/// rolls.
pub async fn rolls_made(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
    roll_ids: &[Uuid],
) {
    let _ = logged("a roll", queue_rolls(conn, state, world_id, roll_ids).await);
}

/// [`rolls_made`], answering what was queued.
pub async fn queue_rolls(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
    roll_ids: &[Uuid],
) -> Result<Vec<i64>, sqlx::Error> {
    if roll_ids.is_empty() || !world_posts(conn, state, world_id, PostKind::Roll).await? {
        return Ok(Vec::new());
    }
    let mut queued = Vec::new();
    for roll in roll_facts(conn, world_id, roll_ids).await? {
        let Some(text) = roll_made_text(&roll) else {
            continue;
        };
        let key = format!("roll:{}", roll.id);
        if let Some(id) = queue_post(conn, world_id, &key, PostKind::Roll, &text).await? {
            queued.push(id);
        }
    }
    Ok(queued)
}

/// A roll for the Game Master's eyes was revealed: posted once
/// (`roll-revealed:<id>`).
pub async fn roll_revealed(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
    roll_id: Uuid,
) {
    let queued = async {
        if !world_posts(conn, state, world_id, PostKind::Roll).await? {
            return Ok(None);
        }
        let Some(roll) = roll_facts(conn, world_id, &[roll_id]).await?.pop() else {
            return Ok(None);
        };
        let Some(text) = roll_revealed_text(&roll) else {
            return Ok(None);
        };
        let key = format!("roll-revealed:{}", roll.id);
        queue_post(conn, world_id, &key, PostKind::Roll, &text).await
    }
    .await;
    let _ = logged("a revealed roll", queued);
}

/// Attacks just made: their to-hit and damage rolls, as [`rolls_made`].
pub async fn attacks_made(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
    attack_ids: &[Uuid],
) {
    let rolls = sqlx::query!(
        "SELECT to_hit_roll_id, damage_roll_id FROM world_attacks WHERE id = ANY($1)",
        attack_ids
    )
    .fetch_all(&mut *conn)
    .await
    .map(|rows| {
        rows.into_iter()
            .flat_map(|r| [r.to_hit_roll_id, r.damage_roll_id])
            .flatten()
            .collect::<Vec<_>>()
    });
    if let Some(rolls) = logged("an attack", rolls) {
        rolls_made(conn, state, world_id, &rolls).await;
    }
}

/// A session started or ended (world event `event_id`): posted once
/// (`session:<event id>`) when the world posts sessions.
pub async fn session_changed(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
    event_id: i64,
    started: bool,
) -> Result<Option<i64>, sqlx::Error> {
    let kind = if started {
        PostKind::SessionStarted
    } else {
        PostKind::SessionEnded
    };
    if !world_posts(conn, state, world_id, kind).await? {
        return Ok(None);
    }
    let name = sqlx::query_scalar!("SELECT name FROM worlds WHERE id = $1", world_id)
        .fetch_one(&mut *conn)
        .await?;
    let content = if started {
        format!("The session of {name} has started.")
    } else {
        format!("The session of {name} has ended.")
    };
    let mut text = PostText::new(content);
    if let Some(link) = world_link(world_id, "") {
        text = text.with_link(link);
    }
    queue_post(conn, world_id, &format!("session:{event_id}"), kind, &text).await
}

/// A recap's words as every member reads them: each `[[link]]` as the words
/// its author wrote (`markdown::links`: a reader who may not see a link's
/// target gets the words, and recaps hold no secrets).
pub fn recap_plain(body: &str) -> String {
    static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]").expect("valid regex")
    });
    LINK.replace_all(body, |caps: &regex::Captures<'_>| {
        caps.get(2)
            .or_else(|| caps.get(1))
            .map_or(String::new(), |m| m.as_str().trim().to_owned())
    })
    .into_owned()
}

/// The post for one recap.
pub fn recap_text(
    world_id: Uuid,
    recap_id: Uuid,
    number: i32,
    title: &str,
    body: &str,
) -> PostText {
    let body = recap_plain(body);
    let content = if body.trim().is_empty() {
        format!("Session {number}: {title}")
    } else {
        format!("Session {number}: {title}\n\n{}", body.trim())
    };
    let text = PostText::new(content);
    match world_link(world_id, &format!("/lore/recaps#{recap_id}")) {
        Some(link) => text.with_link(link),
        None => text,
    }
}

/// A member joined the world: posted once (`joined:<world>:<user>`) when the
/// world posts joins. Their name only, as every member sees it.
pub async fn member_joined(
    conn: &mut PgConnection,
    state: &AppState,
    world_id: Uuid,
    user_id: Uuid,
) {
    let queued = async {
        if !world_posts(conn, state, world_id, PostKind::Joined).await? {
            return Ok(None);
        }
        let row = sqlx::query!(
            "SELECT u.username, w.name AS world_name
             FROM users u, worlds w WHERE u.id = $1 AND w.id = $2",
            user_id,
            world_id
        )
        .fetch_optional(&mut *conn)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let text = PostText::new(format!("{} joined {}.", row.username, row.world_name));
        queue_post(
            conn,
            world_id,
            &format!("joined:{world_id}:{user_id}"),
            PostKind::Joined,
            &text,
        )
        .await
    }
    .await;
    let _ = logged("a member joining", queued);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(label: Option<&str>, formula: &str, dice: Vec<(i64, bool)>, total: f64) -> RollFacts {
        RollFacts {
            id: Uuid::nil(),
            visibility: Visibility::Everyone,
            revealed: false,
            roller: "ayla_moon".to_owned(),
            speaker: None,
            label: label.map(str::to_owned),
            formula: formula.to_owned(),
            resolution: RollResolution {
                formula: formula.to_owned(),
                dice: dice
                    .into_iter()
                    .map(|(value, kept)| thunderforge_dice::DieOutcome {
                        sides: thunderforge_dice::DieSides::Numeric(6),
                        rolls: vec![value],
                        steps: vec![],
                        kept,
                        final_value: value,
                        label: Some("**x** _y_".to_owned()),
                    })
                    .collect(),
                kind: ResolutionKind::Total(total),
            },
        }
    }

    /// Spec 128 FR-007: what a player typed (a dice label inside the formula,
    /// the roll's label, a name) reaches the channel as text, never as
    /// Discord markdown; the post's own strike-through of a dropped die stays.
    #[test]
    fn typed_text_is_escaped_and_our_markup_is_not() {
        let roll = facts(
            Some("Sneak *attack*"),
            "2d6kh1[**x** _y_ ~~z~~ ||s|| `c` <@&1> # h > q]",
            vec![(2, false), (5, true)],
            5.0,
        );
        assert_eq!(
            roll_line(&roll),
            "ayla\\_moon rolled Sneak \\*attack\\*: \
             2d6kh1[\\*\\*x\\*\\* \\_y\\_ \\~\\~z\\~\\~ \\|\\|s\\|\\| \\`c\\` \\<@&1\\> \\# h \\> q] \
             [~~2~~, 5] = 5"
        );
    }

    /// A formula with nothing typed in it reads as it always did, bar the
    /// arithmetic's `*`, which Discord shows the same.
    #[test]
    fn a_plain_roll_reads_as_before() {
        let roll = facts(None, "1d20 + 5", vec![(12, true)], 17.0);
        assert_eq!(roll_line(&roll), "ayla\\_moon rolled 1d20 + 5 [12] = 17");
    }

    #[test]
    fn a_recaps_links_are_the_words_written() {
        assert_eq!(
            recap_plain("We met [[Mira]] at [[The Crypt|the old crypt]]."),
            "We met Mira at the old crypt."
        );
    }
}
