-- A trusted identity provider may admit new accounts under `invite_only`.
--
-- Some operators gate sign-in at their own identity provider: a Keycloak realm
-- that refuses anyone outside an approved group, say. For them, `invite_only`
-- meant handing every approved person a code as well. `open` would have
-- dropped the code, but it would also open password registration, which no
-- provider gates.
--
-- `admits_new_users` marks a provider whose first sign-in counts as an
-- admission under `invite_only`, as a valid invitation does. Password
-- registration and unmarked providers are unaffected, and `closed` still
-- refuses everyone (spec 035 FR-001). Off by default: trust is something an
-- operator grants, never something a provider has from the start.
ALTER TABLE oauth_providers
    ADD COLUMN admits_new_users BOOLEAN NOT NULL DEFAULT false;

-- Every admission a provider makes is recorded, in the same transaction as the
-- account it creates, so the access log says how each person arrived.
ALTER TABLE instance_access_events
    DROP CONSTRAINT instance_access_events_type_known,
    ADD CONSTRAINT instance_access_events_type_known
        CHECK (event_type IN (
            'policy_changed', 'admission_refused', 'invitation_redeemed',
            'admitted_by_provider'
        ));
