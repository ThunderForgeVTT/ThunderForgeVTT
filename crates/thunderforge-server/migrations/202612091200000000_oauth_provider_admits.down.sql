DELETE FROM instance_access_events WHERE event_type = 'admitted_by_provider';

ALTER TABLE instance_access_events
    DROP CONSTRAINT instance_access_events_type_known,
    ADD CONSTRAINT instance_access_events_type_known
        CHECK (event_type IN ('policy_changed', 'admission_refused', 'invitation_redeemed'));

ALTER TABLE oauth_providers DROP COLUMN admits_new_users;
