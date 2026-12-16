//! What a world already holds, for the planner to resolve content against
//! (FR-031): its own abilities and items, and what is staged in it.

use std::collections::HashMap;

use thunderforge_sheet_import::{
    ContentChange, ContentIndex, ContentTarget, Indexed, SheetMapping, normalise_name,
};
use uuid::Uuid;

use crate::staged_content::StagedState;

/// The kind a piece is staged under: its vocabulary type, or `item`.
pub fn staged_kind(change: &ContentChange) -> String {
    match &change.target {
        ContentTarget::Ability { vocabulary } => vocabulary.clone(),
        ContentTarget::Item => "item".to_string(),
        ContentTarget::Refine => change.kind.clone(),
    }
}

pub struct WorldIndex {
    targets: HashMap<String, ContentTarget>,
    /// (vocabulary type, normalised name) to the world ability.
    abilities: HashMap<(String, String), Uuid>,
    /// Normalised name to the world item.
    items: HashMap<String, Uuid>,
    /// (staged kind, normalised name) to the latest piece not yet adopted.
    staged: HashMap<(String, String), (Uuid, String)>,
}

impl WorldIndex {
    pub async fn load(
        conn: &mut sqlx::PgConnection,
        world_id: Uuid,
        mapping: &SheetMapping,
    ) -> Result<Self, sqlx::Error> {
        let mut abilities = HashMap::new();
        for row in sqlx::query!(
            "SELECT id, name, classification FROM world_abilities
             WHERE world_id = $1 ORDER BY created_at ASC",
            world_id,
        )
        .fetch_all(&mut *conn)
        .await?
        {
            abilities
                .entry((row.classification, normalise_name(&row.name)))
                .or_insert(row.id);
        }
        let mut items = HashMap::new();
        for row in sqlx::query!(
            "SELECT id, name FROM world_items WHERE world_id = $1 ORDER BY created_at ASC",
            world_id,
        )
        .fetch_all(&mut *conn)
        .await?
        {
            items.entry(normalise_name(&row.name)).or_insert(row.id);
        }
        let mut pieces = HashMap::new();
        for row in sqlx::query!(
            "SELECT id, kind, normalized_name, content_hash FROM world_staged_content
             WHERE world_id = $1 AND state <> $2 ORDER BY created_at ASC",
            world_id,
            StagedState::Adopted as StagedState,
        )
        .fetch_all(&mut *conn)
        .await?
        {
            pieces.insert((row.kind, row.normalized_name), (row.id, row.content_hash));
        }
        Ok(Self {
            targets: mapping.content.clone().into_iter().collect(),
            abilities,
            items,
            staged: pieces,
        })
    }
}

impl ContentIndex for WorldIndex {
    fn lookup(&self, kind: &str, normalised: &str) -> Option<Indexed> {
        let name = normalised.to_string();
        let world = match self.targets.get(kind) {
            Some(ContentTarget::Item) => self.items.get(&name).copied(),
            Some(ContentTarget::Ability { vocabulary }) => self
                .abilities
                .get(&(vocabulary.clone(), name.clone()))
                .copied(),
            // The pack decides where it lands: an item of that name, or an
            // ability of any type.
            Some(ContentTarget::Refine) => self.items.get(&name).copied().or_else(|| {
                self.abilities
                    .iter()
                    .filter(|((_, n), _)| *n == name)
                    .min_by(|a, b| a.0.0.cmp(&b.0.0))
                    .map(|(_, id)| *id)
            }),
            None => None,
        };
        if let Some(id) = world {
            return Some(Indexed::World { id: id.to_string() });
        }
        let stored = match self.targets.get(kind) {
            Some(ContentTarget::Item) => vec!["item".to_string()],
            Some(ContentTarget::Ability { vocabulary }) => vec![vocabulary.clone()],
            _ => {
                let mut kinds: Vec<String> = self
                    .staged
                    .keys()
                    .filter(|(_, n)| *n == name)
                    .map(|(k, _)| k.clone())
                    .collect();
                kinds.sort();
                kinds
            }
        };
        stored.into_iter().find_map(|kind| {
            self.staged
                .get(&(kind, name.clone()))
                .map(|(id, hash)| Indexed::Staged {
                    id: id.to_string(),
                    content_hash: hash.clone(),
                })
        })
    }
}
