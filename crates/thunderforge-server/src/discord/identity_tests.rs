//! Spec 123 T011: a Discord account resolves to the person who linked it.

use thunderforge_discord_protocol::RefusalReason;
use uuid::Uuid;

use super::Refusal;
use super::identity::{linked_user, resolve};
use crate::test_support::own_connection;
use crate::test_support::pg::{insert_test_user, test_db};

#[tokio::test]
async fn a_linked_account_is_its_person_and_an_unlinked_one_is_refused() {
    let person = insert_test_user(&mut test_db());
    let discord = format!("d{}", Uuid::new_v4().simple());
    let mut conn = own_connection().await.unwrap();
    sqlx::query!(
        "INSERT INTO discord_links (user_id, discord_user_id, display_name) VALUES ($1, $2, 'Mira')",
        person,
        discord,
    )
    .execute(&mut *conn)
    .await
    .unwrap();

    assert_eq!(resolve(&mut conn, &discord).await.unwrap(), person);
    assert_eq!(
        linked_user(&mut conn, &discord).await.unwrap(),
        Some(person)
    );

    let stranger = format!("d{}", Uuid::new_v4().simple());
    assert!(matches!(
        resolve(&mut conn, &stranger).await,
        Err(Refusal::Refused(RefusalReason::NotLinked))
    ));

    // The link goes with the account.
    sqlx::query!("DELETE FROM users WHERE id = $1", person)
        .execute(&mut *conn)
        .await
        .unwrap();
    assert!(matches!(
        resolve(&mut conn, &discord).await,
        Err(Refusal::Refused(RefusalReason::NotLinked))
    ));
}
