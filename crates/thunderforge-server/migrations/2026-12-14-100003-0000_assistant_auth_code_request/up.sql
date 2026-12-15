-- Spec 107 T061: a code is exchanged against what it was issued for: the
-- client, the exact redirect and the PKCE challenge, all on the consent
-- request it answers.
DELETE FROM assistant_auth_codes;
ALTER TABLE assistant_auth_codes
    ADD COLUMN consent_request_id UUID NOT NULL
        REFERENCES assistant_consent_requests (id) ON DELETE CASCADE;
