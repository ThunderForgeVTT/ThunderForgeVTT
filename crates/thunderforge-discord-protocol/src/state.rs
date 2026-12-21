//! What the companion reports about the Discord servers it is in
//! (`discord_companion_state.guilds`), and the Discord ids and links both
//! sides build the same way.
//!
//! # Membership (research D2)
//!
//! The server holds no bot token, so it cannot ask Discord whether someone is
//! a member of a server. The companion can, from its gateway's member data.
//! Each server it reports carries the linked Discord accounts among that
//! server's members (`linked_members`): only accounts already in
//! `discord_links`, which the companion may read, never anyone else. The
//! server decides an app-side registration from it; a request asked in
//! Discord needs it not at all, because the interaction itself came from a
//! member of that server.
//!
//! # Roles and members, where a world is registered (research D13)
//!
//! For a server that hosts at least one registered world, the companion also
//! reports its roles (id and name) and its members (id, display name and
//! role ids): the Game Master's invite picker and role limits need them, and
//! the server cannot ask Discord. Servers no world uses report neither.

use serde::{Deserialize, Serialize};

/// A text channel the companion can see in a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionChannel {
    pub id: String,
    pub name: String,
}

/// A role of a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionRole {
    pub id: String,
    pub name: String,
}

/// A member of a server that hosts a registered world.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CompanionMember {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role_ids: Vec<String>,
}

/// A Discord server the companion is in, as its state row reports it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CompanionGuild {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// The text channels it can see, by name.
    #[serde(default)]
    pub channels: Vec<CompanionChannel>,
    /// The linked Discord accounts that are members of this server.
    #[serde(default)]
    pub linked_members: Vec<String>,
    /// Its roles: only where a world is registered.
    #[serde(default)]
    pub roles: Vec<CompanionRole>,
    /// Its members: only where a world is registered.
    #[serde(default)]
    pub members: Vec<CompanionMember>,
}

impl CompanionGuild {
    pub fn has_member(&self, discord_user_id: &str) -> bool {
        self.linked_members.iter().any(|m| m == discord_user_id)
    }

    pub fn channel(&self, channel_id: &str) -> Option<&CompanionChannel> {
        self.channels.iter().find(|c| c.id == channel_id)
    }

    pub fn member(&self, discord_user_id: &str) -> Option<&CompanionMember> {
        self.members.iter().find(|m| m.id == discord_user_id)
    }

    pub fn role(&self, role_id: &str) -> Option<&CompanionRole> {
        self.roles.iter().find(|r| r.id == role_id)
    }
}

/// Read the state row's `guilds`; an entry that does not read is skipped.
pub fn guilds_from_json(value: &serde_json::Value) -> Vec<CompanionGuild> {
    value
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|g| CompanionGuild::deserialize(g).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `text` is a Discord id (a snowflake: 17 to 20 digits).
pub fn is_discord_id(text: &str) -> bool {
    (17..=20).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

/// What the companion asks for when installed: see channels and send
/// messages in them (`VIEW_CHANNEL | SEND_MESSAGES`), nothing more.
pub const INSTALL_PERMISSIONS: u64 = (1 << 10) | (1 << 11);

/// Discord's own install screen for the companion, for one server.
pub fn install_url(application_id: &str, guild_id: Option<&str>) -> String {
    let mut url = format!(
        "https://discord.com/oauth2/authorize?client_id={application_id}\
         &scope=bot%20applications.commands&permissions={INSTALL_PERMISSIONS}"
    );
    if let Some(guild) = guild_id {
        url.push_str(&format!("&guild_id={guild}&disable_guild_select=true"));
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_guild_reads_back_and_a_bad_entry_is_skipped() {
        let guilds = guilds_from_json(&json!([
            {"id": "1", "name": "Tavern", "channels": [{"id": "2", "name": "table"}],
             "linked_members": ["3"]},
            {"id": "4"},
            "nonsense",
        ]));
        assert_eq!(guilds.len(), 2);
        assert!(guilds[0].has_member("3"));
        assert!(!guilds[0].has_member("4"));
        assert_eq!(
            guilds[0].channel("2").map(|c| c.name.as_str()),
            Some("table")
        );
        assert_eq!(guilds[1].name, "");
        assert!(guilds[1].members.is_empty() && guilds[1].roles.is_empty());
        assert!(guilds_from_json(&json!(null)).is_empty());
    }

    #[test]
    fn roles_and_members_read_back() {
        let guilds = guilds_from_json(&json!([
            {"id": "1", "roles": [{"id": "9", "name": "Party"}],
             "members": [{"id": "3", "name": "Kalas", "role_ids": ["9"]}, {"id": "4"}]},
        ]));
        assert_eq!(guilds[0].role("9").map(|r| r.name.as_str()), Some("Party"));
        assert_eq!(
            guilds[0].member("3").map(|m| m.role_ids.clone()),
            Some(vec!["9".to_owned()])
        );
        assert_eq!(guilds[0].member("4").map(|m| m.name.as_str()), Some(""));
        assert!(guilds[0].member("5").is_none());
    }

    #[test]
    fn a_discord_id_is_a_snowflake() {
        assert!(is_discord_id("123456789012345678"));
        assert!(!is_discord_id("12345"));
        assert!(!is_discord_id("12345678901234567a"));
        assert!(!is_discord_id(""));
    }

    #[test]
    fn the_install_link_names_the_application_and_the_server() {
        let url = install_url("111111111111111111", Some("222222222222222222"));
        assert!(
            url.starts_with("https://discord.com/oauth2/authorize?client_id=111111111111111111")
        );
        assert!(url.contains("scope=bot%20applications.commands"));
        assert!(url.contains("permissions=3072"));
        assert!(url.contains("guild_id=222222222222222222"));
        assert!(!install_url("1", None).contains("guild_id"));
    }
}
