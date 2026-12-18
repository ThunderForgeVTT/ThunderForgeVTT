//! What the server connects as (ADR-125 section 4).
//!
//! A superuser, or a role with `BYPASSRLS`, skips every row-level security
//! policy, `FORCE` or not. The credentials table relies on one, so the server
//! says so once at start-up instead of running silently unprotected.

use sqlx::PgPool;

/// What the connecting role may skip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoleRights {
    pub superuser: bool,
    pub bypass_rls: bool,
}

impl RoleRights {
    pub fn skips_row_security(&self) -> bool {
        self.superuser || self.bypass_rls
    }
}

pub async fn current_role_rights(pool: &PgPool) -> Result<RoleRights, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT rolsuper AS "superuser!", rolbypassrls AS "bypass_rls!"
           FROM pg_roles WHERE rolname = current_user"#
    )
    .fetch_one(pool)
    .await?;
    Ok(RoleRights {
        superuser: row.superuser,
        bypass_rls: row.bypass_rls,
    })
}

/// The warning, when there is one to give.
pub fn warning(rights: RoleRights) -> Option<&'static str> {
    rights.skips_row_security().then_some(
        "the database role this server connects as is a superuser or has BYPASSRLS, so row-level security is off for it: people's stored credentials (user_credentials) are guarded only by the server's own queries. Connect as a role that is neither (ADR-125).",
    )
}

/// Log the warning once, if it applies. Never fails start-up.
pub async fn warn_if_row_security_is_skipped(pool: &PgPool) {
    match current_role_rights(pool).await {
        Ok(rights) => {
            if let Some(text) = warning(rights) {
                tracing::warn!(
                    superuser = rights.superuser,
                    bypass_rls = rights.bypass_rls,
                    "{text}"
                );
            }
        }
        Err(e) => tracing::debug!(error = %e, "could not read the connecting role's rights"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_role_that_skips_row_security_is_warned_about() {
        let plain = RoleRights {
            superuser: false,
            bypass_rls: false,
        };
        assert!(warning(plain).is_none());
        assert!(
            warning(RoleRights {
                superuser: true,
                ..plain
            })
            .is_some()
        );
        assert!(
            warning(RoleRights {
                bypass_rls: true,
                ..plain
            })
            .is_some()
        );
    }

    #[tokio::test]
    async fn the_test_database_role_is_read() {
        let pool = crate::test_support::test_pool_of(1);
        let rights = current_role_rights(&pool).await.unwrap();
        assert_eq!(warning(rights).is_some(), rights.skips_row_security());
    }
}
