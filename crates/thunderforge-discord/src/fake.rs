//! A [`DiscordGateway`] for tests: events are pushed in by the test, and
//! everything the companion does is recorded instead of sent. No network.

use std::collections::HashMap;
use std::sync::Mutex;

use tokio::sync::mpsc;

use crate::gateway::{
    CommandSpec, DiscordGateway, GatewayError, GatewayEvent, GatewayResult, Interaction, Member,
    OutgoingMessage, Reply,
};

/// What the companion did in Discord, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    Registered {
        guild_id: String,
        commands: Vec<&'static str>,
    },
    Acknowledged {
        interaction_id: String,
        ephemeral: bool,
    },
    Replied {
        interaction_id: String,
        reply: Reply,
    },
    Dm {
        user_id: String,
        message: OutgoingMessage,
    },
    Posted {
        channel_id: String,
        message: OutgoingMessage,
    },
}

pub struct FakeGateway {
    events: tokio::sync::Mutex<mpsc::UnboundedReceiver<GatewayEvent>>,
    push: Mutex<Option<mpsc::UnboundedSender<GatewayEvent>>>,
    sent: Mutex<Vec<Sent>>,
    members: Mutex<HashMap<String, Vec<Member>>>,
    /// Channels a post to fails in, with the reason.
    failing_channels: Mutex<HashMap<String, &'static str>>,
    /// Members a direct message to fails for, with the reason.
    failing_dms: Mutex<HashMap<String, &'static str>>,
}

impl Default for FakeGateway {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            events: tokio::sync::Mutex::new(rx),
            push: Mutex::new(Some(tx)),
            sent: Mutex::default(),
            members: Mutex::default(),
            failing_channels: Mutex::default(),
            failing_dms: Mutex::default(),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeGateway {
    pub fn new() -> Self {
        Self::default()
    }

    /// Discord says `event`.
    pub fn push(&self, event: GatewayEvent) {
        if let Some(tx) = lock(&self.push).as_ref() {
            let _ = tx.send(event);
        }
    }

    /// The connection closes: `next_event` ends once the events pushed are read.
    pub fn close(&self) {
        lock(&self.push).take();
    }

    pub fn set_members(&self, guild_id: &str, members: Vec<Member>) {
        lock(&self.members).insert(guild_id.to_owned(), members);
    }

    /// Posts to `channel_id` fail with `reason` from now on.
    pub fn fail_posts_to(&self, channel_id: &str, reason: &'static str) {
        lock(&self.failing_channels).insert(channel_id.to_owned(), reason);
    }

    /// Direct messages to `user_id` fail with `reason` from now on (they
    /// do not accept them from the server).
    pub fn fail_dms_to(&self, user_id: &str, reason: &'static str) {
        lock(&self.failing_dms).insert(user_id.to_owned(), reason);
    }

    /// The direct messages sent to one member, in order.
    pub fn dms_to(&self, user_id: &str) -> Vec<OutgoingMessage> {
        self.sent()
            .into_iter()
            .filter_map(|s| match s {
                Sent::Dm {
                    user_id: id,
                    message,
                } if id == user_id => Some(message),
                _ => None,
            })
            .collect()
    }

    pub fn sent(&self) -> Vec<Sent> {
        lock(&self.sent).clone()
    }

    /// The replies to one interaction.
    pub fn replies_to(&self, interaction_id: &str) -> Vec<Reply> {
        self.sent()
            .into_iter()
            .filter_map(|s| match s {
                Sent::Replied {
                    interaction_id: id,
                    reply,
                } if id == interaction_id => Some(reply),
                _ => None,
            })
            .collect()
    }

    /// What was posted to one channel, in order.
    pub fn posts_to(&self, channel_id: &str) -> Vec<String> {
        self.sent()
            .into_iter()
            .filter_map(|s| match s {
                Sent::Posted {
                    channel_id: id,
                    message,
                } if id == channel_id => Some(message.text),
                _ => None,
            })
            .collect()
    }

    fn record(&self, sent: Sent) {
        lock(&self.sent).push(sent);
    }
}

impl DiscordGateway for FakeGateway {
    async fn next_event(&self) -> Option<GatewayEvent> {
        self.events.lock().await.recv().await
    }

    async fn register_commands(
        &self,
        guild_id: &str,
        commands: &[CommandSpec],
    ) -> GatewayResult<()> {
        self.record(Sent::Registered {
            guild_id: guild_id.to_owned(),
            commands: commands.iter().map(|c| c.name).collect(),
        });
        Ok(())
    }

    async fn acknowledge(&self, interaction: &Interaction, ephemeral: bool) -> GatewayResult<()> {
        self.record(Sent::Acknowledged {
            interaction_id: interaction.id.clone(),
            ephemeral,
        });
        Ok(())
    }

    async fn reply(&self, interaction: &Interaction, reply: &Reply) -> GatewayResult<()> {
        self.record(Sent::Replied {
            interaction_id: interaction.id.clone(),
            reply: reply.clone(),
        });
        Ok(())
    }

    async fn send_dm(&self, user_id: &str, message: &OutgoingMessage) -> GatewayResult<String> {
        if let Some(reason) = lock(&self.failing_dms).get(user_id) {
            return Err(GatewayError::new(reason, "the fake refuses this member"));
        }
        self.record(Sent::Dm {
            user_id: user_id.to_owned(),
            message: message.clone(),
        });
        Ok(format!("dm-{}", self.sent().len()))
    }

    async fn post(&self, channel_id: &str, message: &OutgoingMessage) -> GatewayResult<String> {
        if let Some(reason) = lock(&self.failing_channels).get(channel_id) {
            return Err(GatewayError::new(reason, "the fake refuses this channel"));
        }
        self.record(Sent::Posted {
            channel_id: channel_id.to_owned(),
            message: message.clone(),
        });
        Ok(format!("m-{}", self.sent().len()))
    }

    async fn guild_members(&self, guild_id: &str) -> GatewayResult<Vec<Member>> {
        Ok(lock(&self.members)
            .get(guild_id)
            .cloned()
            .unwrap_or_default())
    }
}
