//! What `generateImage` is asked (contracts/graphql.md of specs 112, 125, 129
//! and 131).

use async_graphql::{InputObject, Result as GraphQLResult};
use uuid::Uuid;

use super::admission::Request;
use super::targets::{Shape, Target, TargetKind};
use crate::picture_references::ask::Drawing;
use crate::picture_references::depicted::{self, DepictedAs};
use crate::picture_references::graphql::PictureReferenceInput;

#[derive(InputObject, Debug, Clone)]
pub struct ImageGenerationTargetInput {
    pub kind: TargetKind,
    pub id: Uuid,
    /// Actor: portrait | token. World: icon | header | background | map.
    /// Lore: cover | lead (optional: accepting then also sets it). Scene:
    /// background (optional: accepting then also sets it).
    pub role: Option<String>,
}

#[derive(InputObject, Debug, Clone)]
pub struct GenerateImageInput {
    pub target: ImageGenerationTargetInput,
    /// What to draw, 1-2000 characters. For `ACTOR_SHEET` it is what the
    /// character wears and how it stands, and may be left out: leave places
    /// and scenes for later pictures, or they come back in every one.
    #[graphql(default)]
    pub prompt: String,
    /// What to leave out, up to 1000 characters.
    pub negative_prompt: Option<String>,
    /// Defaults by target: portrait→PORTRAIT, token→SQUARE,
    /// cover/header→WIDE, scene background→LANDSCAPE, otherwise SQUARE.
    pub shape: Option<Shape>,
    pub seed: Option<i64>,
    /// Spec 125: a generator shared with the world
    /// (`worldConnectionShares`), to have the picture made on it. The
    /// picture is made on the sharer's computer, which receives the
    /// description to draw it. Null: your own generator.
    pub share_id: Option<Uuid>,
    /// `ACTOR_SHEET` only, and required there: what the character is, in 1
    /// to 120 characters ("a tall woman in dented silver plate").
    pub subject: Option<String>,
    /// `ACTOR_SHEET` only, and required there: whether the character is a
    /// woman, a man or something else. Ask the person; never guess.
    pub depicted_as: Option<DepictedAs>,
    /// With `SOMETHING_ELSE` only: the person's own words for it, up to 60
    /// characters.
    pub depicted_words: Option<String>,
    /// `ACTOR_SHEET` only: start from the character's current portrait.
    #[graphql(default)]
    pub from_portrait: bool,
    /// Characters (up to 3) and one place to paint from, so that they look
    /// as they do in their approved pictures. Null or empty: none.
    pub references: Option<Vec<PictureReferenceInput>>,
}

impl GenerateImageInput {
    /// Said in the reply when a sheet's short description plainly says
    /// otherwise than the answer (spec 131, FR-013).
    pub fn notice(&self) -> Option<&'static str> {
        let answer = self.answer().read().ok().flatten();
        depicted::notice(self.subject.as_deref()?, answer.as_ref())
    }

    fn answer(&self) -> depicted::Asked {
        depicted::Asked {
            depicted_as: self.depicted_as,
            words: self.depicted_words.clone(),
        }
    }

    pub fn into_request(self) -> GraphQLResult<Request> {
        let depicted = self.answer();
        Ok(Request {
            target: Target::new(self.target.kind, self.target.id, self.target.role)?,
            prompt: self.prompt,
            negative_prompt: self.negative_prompt,
            shape: self.shape,
            seed: self.seed,
            drawing: Drawing {
                subject: self.subject,
                depicted,
                from_portrait: self.from_portrait,
                references: self
                    .references
                    .unwrap_or_default()
                    .iter()
                    .map(PictureReferenceInput::asked)
                    .collect(),
            },
        })
    }
}
