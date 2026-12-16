// @generated automatically by Diesel CLI.

pub mod sql_types {
    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ActorImportKind"))]
    pub struct ActorImportKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "CanvasImageAssetKind"))]
    pub struct CanvasImageAssetKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "ContentOrigin"))]
    pub struct ContentOrigin;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "DeltaForm"))]
    pub struct DeltaForm;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "PauseRequestState"))]
    pub struct PauseRequestState;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "PauseTriggerKind"))]
    pub struct PauseTriggerKind;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "PolicyEffect"))]
    pub struct PolicyEffect;

    #[derive(diesel::query_builder::QueryId, diesel::sql_types::SqlType)]
    #[diesel(postgres_type(name = "StagedState"))]
    pub struct StagedState;
}

diesel::table! {
    account_notices (id) {
        id -> Uuid,
        account_id -> Uuid,
        kind -> Text,
        subject_ref -> Nullable<Jsonb>,
        payload -> Nullable<Jsonb>,
        created_at -> Timestamptz,
        read_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    account_terminations (id) {
        id -> Uuid,
        account_id -> Uuid,
        opened_at -> Timestamptz,
        deletion_due_at -> Timestamptz,
        strike_count_at_open -> Int4,
        requires_human -> Bool,
        disables_account -> Bool,
        appeal_state -> Text,
        appeal_statement -> Nullable<Text>,
        appeal_filed_at -> Nullable<Timestamptz>,
        appeal_resolved_at -> Nullable<Timestamptz>,
        appeal_resolved_by -> Nullable<Uuid>,
        appeal_note -> Nullable<Text>,
        closed_at -> Nullable<Timestamptz>,
        closed_reason -> Nullable<Text>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ActorImportKind;

    actor_imports (id) {
        id -> Uuid,
        world_id -> Uuid,
        actor_id -> Uuid,
        version_id -> Nullable<Uuid>,
        kind -> ActorImportKind,
        restored_from -> Nullable<Uuid>,
        before_snapshot -> Jsonb,
        written -> Jsonb,
        #[max_length = 64]
        plan_hash -> Nullable<Bpchar>,
        applied_at -> Timestamp,
        created_by -> Uuid,
        updated_by -> Uuid,
    }
}

diesel::table! {
    admin_bootstrap_oauth_sessions (id) {
        id -> Uuid,
        provider_id -> Uuid,
        oauth_provider_key -> Varchar,
        oauth_client_id -> Varchar,
        state -> Varchar,
        code_verifier -> Varchar,
        redirect_uri -> Varchar,
        desired_username -> Nullable<Varchar>,
        return_to -> Nullable<Varchar>,
        expires_at -> Timestamp,
        consumed_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
        operator_terms_version_id -> Nullable<Text>,
    }
}

diesel::table! {
    admin_bootstrap_setup (id) {
        id -> Int4,
        setup_completed_at -> Nullable<Timestamp>,
        admin_code_hash -> Nullable<Varchar>,
        admin_code_generated_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    assistant_auth_codes (code_hash) {
        code_hash -> Bytea,
        connection_id -> Uuid,
        expires_at -> Timestamptz,
        used_at -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
        consent_request_id -> Uuid,
    }
}

diesel::table! {
    assistant_calls (id) {
        id -> Int8,
        connection_id -> Uuid,
        tool -> Text,
        #[max_length = 16]
        outcome -> Varchar,
        duration_ms -> Int4,
        bytes_in -> Int4,
        bytes_out -> Int4,
        at -> Timestamptz,
    }
}

diesel::table! {
    assistant_clients (id) {
        id -> Uuid,
        client_id -> Text,
        #[max_length = 100]
        client_name -> Varchar,
        redirect_uris -> Array<Nullable<Text>>,
        #[max_length = 24]
        registration -> Varchar,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    assistant_connection_worlds (connection_id, world_id) {
        connection_id -> Uuid,
        world_id -> Uuid,
        #[max_length = 16]
        perspective -> Varchar,
        actor_id -> Nullable<Uuid>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    assistant_connections (id) {
        id -> Uuid,
        user_id -> Uuid,
        client_id -> Uuid,
        #[max_length = 100]
        client_name -> Varchar,
        scopes -> Array<Nullable<Text>>,
        created_at -> Timestamptz,
        last_used_at -> Timestamptz,
        revoked_at -> Nullable<Timestamptz>,
        #[max_length = 32]
        revoked_reason -> Nullable<Varchar>,
        created_by -> Uuid,
        updated_by -> Uuid,
    }
}

diesel::table! {
    assistant_consent_requests (id) {
        id -> Uuid,
        client_id -> Uuid,
        redirect_uri -> Text,
        state -> Nullable<Text>,
        code_challenge -> Text,
        requested_scopes -> Array<Nullable<Text>>,
        user_id -> Nullable<Uuid>,
        decided_at -> Nullable<Timestamptz>,
        #[max_length = 16]
        outcome -> Nullable<Varchar>,
        expires_at -> Timestamptz,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    assistant_import_links (token_hash) {
        token_hash -> Bytea,
        connection_id -> Uuid,
        user_id -> Uuid,
        world_id -> Uuid,
        expires_at -> Timestamptz,
        used_at -> Nullable<Timestamptz>,
        compendium_id -> Nullable<Uuid>,
        bytes -> Nullable<Int8>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    assistant_tokens (token_hash) {
        token_hash -> Bytea,
        connection_id -> Uuid,
        #[max_length = 8]
        kind -> Varchar,
        expires_at -> Nullable<Timestamptz>,
        replaced_by -> Nullable<Bytea>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    attestations (id) {
        id -> Uuid,
        purpose -> Text,
        subject_user_id -> Uuid,
        subject_username -> Nullable<Text>,
        terms_version_id -> Text,
        publishable_kind -> Nullable<Text>,
        publishable_id -> Nullable<Uuid>,
        share_id -> Nullable<Uuid>,
        world_id -> Nullable<Uuid>,
        attested_at -> Timestamp,
    }
}

diesel::table! {
    auth_security_settings (id) {
        id -> Int4,
        two_factor_required_for_all_users -> Bool,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    brought_characters (id) {
        id -> Uuid,
        owner_user_id -> Uuid,
        #[max_length = 64]
        system_id -> Varchar,
        #[max_length = 200]
        name -> Varchar,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        created_by -> Uuid,
        updated_by -> Uuid,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::CanvasImageAssetKind;

    canvas_image_assets (asset_id) {
        asset_id -> Uuid,
        world_id -> Uuid,
        scene_id -> Nullable<Uuid>,
        owner_user_id -> Uuid,
        storage_path -> Text,
        original_format -> Text,
        width_px -> Int4,
        height_px -> Int4,
        byte_size -> Int8,
        kind -> CanvasImageAssetKind,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        content_hash -> Nullable<Text>,
        base_map_id -> Nullable<Text>,
    }
}

diesel::table! {
    compendium_entries (id) {
        id -> Uuid,
        compendium_id -> Uuid,
        #[max_length = 64]
        kind -> Varchar,
        name -> Text,
        name_uncertain -> Bool,
        page -> Nullable<Int4>,
        field_values -> Jsonb,
        prose_text -> Nullable<Text>,
        suspect -> Bool,
        extras -> Nullable<Jsonb>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ContentOrigin;

    compendiums (id) {
        id -> Uuid,
        owner_user_id -> Uuid,
        #[max_length = 300]
        book_title -> Varchar,
        #[max_length = 64]
        source_hash -> Nullable<Varchar>,
        #[max_length = 64]
        system_id -> Varchar,
        origin -> ContentOrigin,
        #[max_length = 64]
        parser_version -> Varchar,
        page_count -> Int4,
        silent_page_count -> Int4,
        entry_counts -> Jsonb,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        base_version -> Int4,
    }
}

diesel::table! {
    content_adoptions (id) {
        id -> Uuid,
        source_entity_type -> Text,
        source_entity_id -> Uuid,
        copy_entity_type -> Text,
        copy_entity_id -> Uuid,
        destination_world_id -> Uuid,
        adopted_by -> Uuid,
        adopted_at -> Timestamptz,
    }
}

diesel::table! {
    content_ai_provenance (kind, content_id) {
        #[max_length = 32]
        kind -> Varchar,
        content_id -> Uuid,
        world_id -> Nullable<Uuid>,
        #[max_length = 100]
        client_name -> Varchar,
        assisted_for -> Nullable<Uuid>,
        #[max_length = 100]
        last_client_name -> Varchar,
        edited_by -> Array<Nullable<Uuid>>,
        first_at -> Timestamptz,
        last_assisted_at -> Timestamptz,
        last_human_edit_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    content_ai_writes (id) {
        id -> Int8,
        #[max_length = 32]
        kind -> Varchar,
        content_id -> Uuid,
        world_id -> Nullable<Uuid>,
        connection_id -> Nullable<Uuid>,
        user_id -> Uuid,
        #[max_length = 100]
        client_name -> Varchar,
        #[max_length = 100]
        tool -> Varchar,
        bytes -> Int4,
        world_event_id -> Nullable<Int8>,
        at -> Timestamptz,
    }
}

diesel::table! {
    content_moderation_actions (id) {
        id -> Uuid,
        case_id -> Uuid,
        action_type -> Text,
        entity_type -> Text,
        entity_id -> Uuid,
        world_id -> Uuid,
        account_id -> Nullable<Uuid>,
        claimant_name -> Text,
        claimant_contact -> Text,
        copyrighted_work_description -> Text,
        infringing_material_location -> Text,
        good_faith_statement -> Bool,
        accuracy_statement -> Bool,
        signature -> Text,
        validity_result -> Nullable<Text>,
        missing_elements -> Nullable<Array<Nullable<Text>>>,
        counter_notice_id -> Nullable<Uuid>,
        restoration_due_at -> Nullable<Timestamptz>,
        created_at -> Timestamptz,
        created_by -> Nullable<Uuid>,
        parent_case_id -> Nullable<Uuid>,
    }
}

diesel::table! {
    feedback_attachments (id) {
        id -> Uuid,
        submission_id -> Uuid,
        kind -> Text,
        storage_path -> Text,
        content_type -> Text,
        byte_size -> Int8,
        entries_kept -> Nullable<Int4>,
        entries_dropped -> Nullable<Int4>,
        redaction_count -> Int4,
        purged_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    feedback_delivery_attempts (id) {
        id -> Uuid,
        submission_id -> Uuid,
        attempt -> Int4,
        started_at -> Timestamp,
        finished_at -> Nullable<Timestamp>,
        outcome -> Nullable<Text>,
        failure_reason -> Nullable<Text>,
        http_status -> Nullable<Int4>,
    }
}

diesel::table! {
    feedback_destination (id) {
        id -> Uuid,
        installation_ref -> Text,
        repository_ref -> Text,
        attachment_branch -> Text,
        is_public -> Nullable<Bool>,
        visibility_checked_at -> Nullable<Timestamp>,
        created_by -> Nullable<Uuid>,
        updated_by -> Nullable<Uuid>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    feedback_submissions (id) {
        id -> Uuid,
        user_id -> Uuid,
        kind -> Text,
        message -> Text,
        summary -> Nullable<Text>,
        screen_path -> Nullable<Text>,
        world_id -> Nullable<Uuid>,
        game_system_id -> Nullable<Text>,
        client_version -> Text,
        server_version -> Text,
        browser -> Text,
        delivery_state -> Text,
        delivery_key -> Uuid,
        issue_url -> Nullable<Text>,
        issue_number -> Nullable<Int4>,
        issue_state -> Nullable<Text>,
        issue_state_checked_at -> Nullable<Timestamp>,
        attachments_expire_at -> Timestamp,
        attachments_purged_at -> Nullable<Timestamp>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    fog_masks (fog_id) {
        fog_id -> Uuid,
        scene_id -> Uuid,
        bitmap_data -> Bytea,
        version -> Int4,
        width -> Int4,
        height -> Int4,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        level_id -> Uuid,
    }
}

diesel::table! {
    game_systems (id) {
        id -> Uuid,
        slug -> Text,
        title -> Text,
        manifest_url -> Text,
        version -> Text,
        installed_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    instance_access_events (id) {
        id -> Uuid,
        event_type -> Text,
        occurred_at -> Timestamp,
        actor_user_id -> Nullable<Uuid>,
        previous_policy -> Nullable<Text>,
        new_policy -> Nullable<Text>,
        attempted_route -> Nullable<Text>,
        policy_at_attempt -> Nullable<Text>,
    }
}

diesel::table! {
    instance_access_settings (id) {
        id -> Int4,
        access_policy -> Text,
        updated_by -> Nullable<Uuid>,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    instance_identity (id) {
        id -> Int4,
        instance_id -> Uuid,
        created_at -> Timestamp,
    }
}

diesel::table! {
    instance_invitation_redemptions (id) {
        id -> Uuid,
        invitation_id -> Uuid,
        user_id -> Uuid,
        route -> Text,
        redeemed_at -> Timestamp,
    }
}

diesel::table! {
    instance_invitations (id) {
        id -> Uuid,
        #[max_length = 32]
        invite_code -> Varchar,
        max_uses -> Int4,
        used_count -> Int4,
        expires_at -> Nullable<Timestamp>,
        note -> Nullable<Text>,
        revoked -> Bool,
        created_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    instance_setting_changes (id) {
        id -> Uuid,
        key -> Text,
        previous_value -> Nullable<Text>,
        new_value -> Nullable<Text>,
        redacted -> Bool,
        changed_by -> Nullable<Uuid>,
        changed_at -> Timestamp,
        source -> Text,
    }
}

diesel::table! {
    instance_settings (key) {
        key -> Text,
        value -> Text,
        updated_by -> Nullable<Uuid>,
        updated_at -> Timestamp,
        created_by -> Nullable<Uuid>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    interaction_requests (request_id) {
        request_id -> Uuid,
        interactive_id -> Uuid,
        scene_id -> Uuid,
        requested_by -> Uuid,
        state -> Varchar,
        decided_by -> Nullable<Uuid>,
        decided_at -> Nullable<Timestamp>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        token_id -> Nullable<Uuid>,
    }
}

diesel::table! {
    interactives (interactive_id) {
        interactive_id -> Uuid,
        scene_id -> Uuid,
        subject_kind -> Varchar,
        subject_ref -> Nullable<Uuid>,
        geometry -> Nullable<Jsonb>,
        effect_id -> Nullable<Varchar>,
        effect_config -> Nullable<Jsonb>,
        trigger -> Varchar,
        activation -> Varchar,
        fire_mode -> Varchar,
        fired_at -> Nullable<Timestamp>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        level_id -> Uuid,
    }
}

diesel::table! {
    legal_enquiries (id) {
        id -> Uuid,
        kind -> Text,
        submitter_name -> Text,
        submitter_contact -> Text,
        subject -> Text,
        body -> Text,
        status -> Text,
        submitted_by -> Nullable<Uuid>,
        created_at -> Timestamp,
        handled_by -> Nullable<Uuid>,
        handled_at -> Nullable<Timestamp>,
        resolution_note -> Nullable<Text>,
    }
}

diesel::table! {
    light_sources (light_id) {
        light_id -> Uuid,
        scene_id -> Uuid,
        x -> Float8,
        y -> Float8,
        radius -> Float8,
        intensity -> Float8,
        color -> Nullable<Text>,
        attached_token_id -> Nullable<Uuid>,
        casts_shadows -> Bool,
        metadata -> Nullable<Jsonb>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        bright_radius -> Float8,
        level_id -> Uuid,
    }
}

diesel::table! {
    login_two_factor_challenges (id) {
        id -> Uuid,
        user_id -> Uuid,
        expires_at -> Timestamp,
        consumed_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    lore_disassociation_notices (id) {
        id -> Uuid,
        connection_id -> Uuid,
        moderation_action_id -> Uuid,
        attempted_at -> Timestamp,
        outcome -> Text,
        issue_ref -> Nullable<Text>,
        failure_reason -> Nullable<Text>,
    }
}

diesel::table! {
    lore_exported_entries (id) {
        id -> Uuid,
        connection_id -> Uuid,
        lore_entry_id -> Uuid,
        current_path -> Text,
        exported_revision_id -> Nullable<Uuid>,
        last_exported_at -> Nullable<Timestamp>,
    }
}

diesel::table! {
    lore_fidelity_notes (id) {
        id -> Uuid,
        connection_id -> Uuid,
        lore_entry_id -> Nullable<Uuid>,
        kind -> Text,
        detail -> Text,
        first_seen_at -> Timestamp,
        last_seen_at -> Timestamp,
    }
}

diesel::table! {
    lore_pending_incoming_changes (id) {
        id -> Uuid,
        connection_id -> Uuid,
        lore_entry_id -> Nullable<Uuid>,
        kind -> Text,
        repository_path -> Text,
        proposed_title -> Nullable<Text>,
        incoming_body -> Nullable<Text>,
        base_revision_id -> Nullable<Uuid>,
        app_revision_id -> Nullable<Uuid>,
        also_changed_in_app -> Bool,
        status -> Text,
        detected_at -> Timestamp,
        decided_at -> Nullable<Timestamp>,
        decided_by -> Nullable<Uuid>,
        applied_revision_id -> Nullable<Uuid>,
        created_entry_id -> Nullable<Uuid>,
    }
}

diesel::table! {
    lore_repository_connections (id) {
        id -> Uuid,
        world_id -> Uuid,
        host_kind -> Text,
        installation_ref -> Text,
        repository_ref -> Text,
        branch -> Text,
        directory -> Text,
        incoming_enabled -> Bool,
        notice_acknowledged_at -> Nullable<Timestamp>,
        state -> Text,
        state_reason -> Nullable<Text>,
        repository_is_public -> Nullable<Bool>,
        visibility_checked_at -> Nullable<Timestamp>,
        deactivated_at -> Nullable<Timestamp>,
        deactivated_reason -> Nullable<Text>,
        last_synced_at -> Nullable<Timestamp>,
        last_written_commit -> Nullable<Text>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    lore_sync_grant_sessions (id) {
        id -> Uuid,
        world_id -> Uuid,
        started_by -> Uuid,
        state -> Varchar,
        return_to -> Nullable<Varchar>,
        expires_at -> Timestamp,
        consumed_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    lore_sync_runs (id) {
        id -> Uuid,
        connection_id -> Uuid,
        started_at -> Timestamp,
        finished_at -> Nullable<Timestamp>,
        outcome -> Nullable<Text>,
        from_commit -> Nullable<Text>,
        to_commit -> Nullable<Text>,
        entries_written -> Int4,
        failure_reason -> Nullable<Text>,
        attempt -> Int4,
    }
}

diesel::table! {
    mail_outbox (id) {
        id -> Uuid,
        purpose -> Text,
        to_address -> Text,
        subject_encrypted -> Text,
        body_encrypted -> Text,
        state -> Text,
        attempts -> Int4,
        last_attempt_at -> Nullable<Timestamp>,
        next_attempt_at -> Nullable<Timestamp>,
        last_failure_reason -> Nullable<Text>,
        sent_at -> Nullable<Timestamp>,
        created_by -> Nullable<Uuid>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    oauth_authorization_sessions (id) {
        id -> Uuid,
        provider_id -> Uuid,
        oauth_provider_key -> Varchar,
        oauth_client_id -> Varchar,
        state -> Varchar,
        code_verifier -> Varchar,
        redirect_uri -> Varchar,
        return_to -> Nullable<Varchar>,
        expires_at -> Timestamp,
        consumed_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
        #[max_length = 32]
        invitation_code -> Nullable<Varchar>,
    }
}

diesel::table! {
    oauth_link_challenges (id) {
        id -> Uuid,
        user_id -> Uuid,
        provider_id -> Uuid,
        provider_user_id -> Varchar,
        provider_email -> Nullable<Varchar>,
        challenge_code -> Varchar,
        expires_at -> Timestamp,
        consumed_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
        pending_access_token_encrypted -> Nullable<Text>,
        pending_refresh_token_encrypted -> Nullable<Text>,
        pending_token_expires_at -> Nullable<Timestamp>,
    }
}

diesel::table! {
    oauth_providers (id) {
        id -> Uuid,
        provider_key -> Varchar,
        display_name -> Varchar,
        authorization_url -> Varchar,
        token_url -> Varchar,
        userinfo_url -> Nullable<Varchar>,
        scopes -> Array<Nullable<Text>>,
        enabled -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        oauth_client_id -> Nullable<Varchar>,
        oauth_client_secret -> Nullable<Varchar>,
        configured -> Bool,
        config_source -> Varchar,
        issuer_url -> Nullable<Varchar>,
        admits_new_users -> Bool,
    }
}

diesel::table! {
    players_online (id) {
        id -> Int8,
        player_id -> Uuid,
        world_id -> Uuid,
        scene_id -> Nullable<Uuid>,
        connected_at -> Timestamp,
        last_seen -> Timestamp,
        idle_duration_secs -> Int4,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PolicyEffect;

    policies (id) {
        id -> Uuid,
        effect -> PolicyEffect,
        resources -> Array<Nullable<Text>>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        created_by -> Uuid,
        updated_by -> Uuid,
        world_id -> Nullable<Uuid>,
    }
}

diesel::table! {
    retired_token_health (token_id) {
        token_id -> Uuid,
        health -> Nullable<Int4>,
        max_health -> Nullable<Int4>,
        game_system_id -> Nullable<Varchar>,
        copied_to_system_data -> Bool,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    scene_exploration_resets (scene_id, user_id) {
        scene_id -> Uuid,
        user_id -> Uuid,
        epoch -> Int4,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    scene_levels (level_id) {
        level_id -> Uuid,
        scene_id -> Uuid,
        name -> Text,
        sort_order -> Int4,
        is_entry -> Bool,
        hidden -> Bool,
        background_image_path -> Nullable<Text>,
        background_asset_id -> Nullable<Uuid>,
        width -> Int4,
        height -> Int4,
        ambient_light -> Text,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    scene_preview_images (id) {
        id -> Uuid,
        scene_id -> Uuid,
        byte_size -> Int8,
        created_at -> Timestamp,
    }
}

diesel::table! {
    scene_state_fingerprints (scene_id) {
        scene_id -> Uuid,
        content_hash -> Text,
        canonical_version -> Int4,
        computed_at -> Timestamp,
        updated_by -> Uuid,
    }
}

diesel::table! {
    scenes (scene_id) {
        scene_id -> Uuid,
        world_id -> Uuid,
        name -> Text,
        description -> Nullable<Text>,
        #[sql_name = "type"]
        type_ -> Text,
        grid_size -> Int4,
        grid_type -> Text,
        width -> Int4,
        height -> Int4,
        metadata -> Nullable<Jsonb>,
        owner_id -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        background_image_path -> Nullable<Text>,
        background_asset_id -> Nullable<Uuid>,
        summary_markdown -> Nullable<Text>,
        summary_rendered_html -> Nullable<Text>,
        hidden -> Bool,
        preview_asset_id -> Nullable<Uuid>,
        ambient_light -> Text,
        exploration_enabled -> Bool,
        exploration_epoch -> Int4,
        time_of_day -> Nullable<Float4>,
    }
}

diesel::table! {
    shapes (shape_id) {
        shape_id -> Uuid,
        scene_id -> Uuid,
        kind -> Text,
        geometry -> Jsonb,
        text -> Nullable<Text>,
        style -> Nullable<Jsonb>,
        visible_to_players -> Bool,
        metadata -> Nullable<Jsonb>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        level_id -> Uuid,
    }
}

diesel::table! {
    sheet_import_versions (id) {
        id -> Uuid,
        character_id -> Uuid,
        version_no -> Int4,
        file_key -> Text,
        #[max_length = 64]
        file_sha256 -> Bpchar,
        file_bytes -> Int4,
        file_pages -> Int2,
        #[max_length = 64]
        reader_id -> Varchar,
        #[max_length = 32]
        reader_version -> Varchar,
        reading -> Jsonb,
        corrections -> Jsonb,
        created_at -> Timestamp,
        created_by -> Uuid,
        updated_by -> Uuid,
    }
}

diesel::table! {
    shelf_collection_versions (id) {
        id -> Uuid,
        compendium_id -> Uuid,
        version -> Int4,
        #[max_length = 300]
        book_title -> Varchar,
        entries -> Jsonb,
        entry_counts -> Jsonb,
        #[max_length = 300]
        replaced_by -> Varchar,
        replaced_at -> Timestamp,
    }
}

diesel::table! {
    terms_versions (version_id) {
        version_id -> Text,
        document_slug -> Text,
        body -> Text,
        first_seen_at -> Timestamp,
    }
}

diesel::table! {
    token_resource_disclosure (id) {
        id -> Uuid,
        token_id -> Uuid,
        resource_id -> Varchar,
        state -> Varchar,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    tokens (token_id) {
        token_id -> Uuid,
        scene_id -> Uuid,
        actor_id -> Nullable<Uuid>,
        x -> Float8,
        y -> Float8,
        rotation -> Float8,
        scale -> Float8,
        metadata -> Nullable<Jsonb>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        owner_user_id -> Nullable<Uuid>,
        is_primary -> Bool,
        photo_url -> Nullable<Text>,
        token_type -> Varchar,
        name_visible_to_players -> Bool,
        linked -> Bool,
        system_data -> Nullable<Jsonb>,
        level_id -> Uuid,
    }
}

diesel::table! {
    two_factor_events (id) {
        id -> Uuid,
        occurred_at -> Timestamp,
        subject_user_id -> Uuid,
        actor_user_id -> Nullable<Uuid>,
        event_type -> Text,
    }
}

diesel::table! {
    user_oauth_accounts (id) {
        id -> Uuid,
        user_id -> Uuid,
        provider_id -> Uuid,
        provider_user_id -> Varchar,
        provider_email -> Nullable<Varchar>,
        access_token_encrypted -> Nullable<Text>,
        refresh_token_encrypted -> Nullable<Text>,
        token_expires_at -> Nullable<Timestamp>,
        linked_at -> Timestamp,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    user_recovery_codes (id) {
        id -> Uuid,
        user_id -> Uuid,
        code_hash -> Text,
        used_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    user_sessions (id) {
        id -> Uuid,
        user_id -> Uuid,
        expires_at -> Timestamp,
        revoked_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
        last_seen_at -> Timestamp,
        client_description -> Nullable<Text>,
        ended_reason -> Nullable<Text>,
    }
}

diesel::table! {
    users (id) {
        id -> Uuid,
        username -> Varchar,
        password_hash -> Varchar,
        first_name -> Nullable<Varchar>,
        last_name -> Nullable<Varchar>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        two_factor_enabled -> Bool,
        two_factor_secret_encrypted -> Nullable<Text>,
        two_factor_confirmed_at -> Nullable<Timestamp>,
        two_factor_admin_required -> Bool,
        is_admin -> Bool,
        email -> Varchar,
        two_factor_pending_secret_encrypted -> Nullable<Text>,
        two_factor_pending_started_at -> Nullable<Timestamp>,
        two_factor_last_used_step -> Nullable<Int8>,
        two_factor_failed_attempts -> Int4,
        two_factor_locked_until -> Nullable<Timestamp>,
    }
}

diesel::table! {
    walls (wall_id) {
        wall_id -> Uuid,
        scene_id -> Uuid,
        x1 -> Float8,
        y1 -> Float8,
        x2 -> Float8,
        y2 -> Float8,
        blocks_vision -> Bool,
        blocks_movement -> Bool,
        metadata -> Nullable<Jsonb>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        door_state -> Text,
        locked -> Bool,
        secret -> Bool,
        level_id -> Uuid,
    }
}

diesel::table! {
    walls_block_movement_backfill (wall_id) {
        wall_id -> Uuid,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ContentOrigin;

    world_abilities (id) {
        id -> Uuid,
        world_id -> Uuid,
        name -> Text,
        description -> Nullable<Text>,
        #[max_length = 16]
        classification -> Varchar,
        gm_only -> Bool,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        grade -> Nullable<Int4>,
        reach -> Nullable<Float8>,
        range_normal -> Nullable<Float8>,
        range_long -> Nullable<Float8>,
        needs_line_of_sight -> Bool,
        action_cost -> Text,
        legendary_cost -> Int4,
        multiattack -> Array<Nullable<Uuid>>,
        origin -> ContentOrigin,
    }
}

diesel::table! {
    world_ability_effects (id) {
        id -> Uuid,
        ability_id -> Uuid,
        #[max_length = 16]
        effect_type -> Varchar,
        formula -> Text,
        target -> Text,
        #[max_length = 16]
        trigger_kind -> Nullable<Varchar>,
        sort_order -> Int4,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_ability_permissions (id) {
        id -> Uuid,
        ability_id -> Uuid,
        user_id -> Uuid,
        #[max_length = 16]
        level -> Varchar,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_ability_shares (id) {
        id -> Uuid,
        ability_id -> Uuid,
        #[max_length = 32]
        share_code -> Varchar,
        created_by -> Uuid,
        revoked -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_actor_abilities (id) {
        id -> Uuid,
        actor_id -> Uuid,
        ability_id -> Nullable<Uuid>,
        ability_name_snapshot -> Text,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        staged_id -> Nullable<Uuid>,
        prepared -> Nullable<Bool>,
        #[max_length = 200]
        granted_by -> Nullable<Varchar>,
        uses_max -> Nullable<Int2>,
        uses_used -> Nullable<Int2>,
        #[max_length = 16]
        recharge -> Nullable<Varchar>,
    }
}

diesel::table! {
    world_actor_claims (id) {
        id -> Uuid,
        actor_id -> Uuid,
        world_member_id -> Uuid,
        claimed_at -> Timestamptz,
    }
}

diesel::table! {
    world_actor_conditions (actor_id, condition_id) {
        actor_id -> Uuid,
        condition_id -> Text,
        applied_by -> Nullable<Uuid>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    world_actor_images (id) {
        id -> Uuid,
        actor_id -> Uuid,
        role -> Varchar,
        asset_id -> Uuid,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        hero_spec -> Nullable<Jsonb>,
    }
}

diesel::table! {
    world_actor_inventory (id) {
        id -> Uuid,
        actor_id -> Uuid,
        item_id -> Nullable<Uuid>,
        item_name_snapshot -> Text,
        quantity -> Int4,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        created_by -> Nullable<Uuid>,
        updated_by -> Nullable<Uuid>,
        staged_id -> Nullable<Uuid>,
        equipped -> Bool,
        attuned -> Bool,
    }
}

diesel::table! {
    world_actor_permissions (id) {
        id -> Uuid,
        actor_id -> Uuid,
        user_id -> Uuid,
        #[max_length = 16]
        level -> Varchar,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        granted_by_claim -> Bool,
    }
}

diesel::table! {
    world_actor_shares (id) {
        id -> Uuid,
        actor_id -> Uuid,
        #[max_length = 32]
        share_code -> Varchar,
        created_by -> Uuid,
        revoked -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_actor_system_data (id) {
        id -> Uuid,
        actor_id -> Uuid,
        game_system_id -> Varchar,
        ability_data -> Nullable<Jsonb>,
        resource_data -> Nullable<Jsonb>,
        proficiency_data -> Nullable<Jsonb>,
        trait_data -> Nullable<Jsonb>,
        spell_data -> Nullable<Jsonb>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ContentOrigin;

    world_actors (id) {
        id -> Uuid,
        world_id -> Uuid,
        scene_id -> Uuid,
        actor_type -> Varchar,
        game_system_id -> Nullable<Varchar>,
        label -> Text,
        created_by -> Uuid,
        owned_by -> Uuid,
        is_public -> Bool,
        is_npc -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        description -> Nullable<Text>,
        available_for_claim -> Bool,
        is_unique -> Bool,
        visible_to_players -> Bool,
        art_locked -> Bool,
        origin -> ContentOrigin,
    }
}

diesel::table! {
    world_assistant_capabilities (world_id) {
        world_id -> Uuid,
        players_connect -> Bool,
        players_write -> Bool,
        game_masters_connect -> Bool,
        gm_character_write -> Bool,
        created_at -> Timestamptz,
        updated_by -> Uuid,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    world_attacks (id) {
        id -> Uuid,
        world_id -> Uuid,
        scene_id -> Uuid,
        combat_id -> Nullable<Uuid>,
        attacker_token_id -> Nullable<Uuid>,
        target_token_id -> Nullable<Uuid>,
        attacker_label -> Text,
        target_label -> Nullable<Text>,
        ability_id -> Nullable<Uuid>,
        item_id -> Nullable<Uuid>,
        ability_name -> Text,
        multiattack_of -> Nullable<Uuid>,
        to_hit_roll_id -> Nullable<Uuid>,
        damage_roll_id -> Nullable<Uuid>,
        defence -> Nullable<Int4>,
        outcome -> Text,
        distance -> Nullable<Float8>,
        flags -> Array<Nullable<Text>>,
        action_cost -> Text,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        attacker_kind -> Text,
        reroll_of -> Nullable<Uuid>,
    }
}

diesel::table! {
    world_authoring_tool_grants (id) {
        id -> Uuid,
        world_member_id -> Uuid,
        tool -> Varchar,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_authoring_tool_revocations (id) {
        id -> Uuid,
        world_member_id -> Uuid,
        #[max_length = 32]
        tool -> Varchar,
        revoked_by -> Nullable<Uuid>,
        revoked_at -> Timestamp,
    }
}

diesel::table! {
    world_books (id) {
        id -> Uuid,
        world_id -> Uuid,
        compendium_id -> Uuid,
        #[max_length = 64]
        base_source_hash -> Nullable<Varchar>,
        #[max_length = 64]
        base_parser_version -> Varchar,
        switched_on_by -> Nullable<Uuid>,
        switched_on_at -> Timestamp,
    }
}

diesel::table! {
    world_calendars (world_id) {
        world_id -> Uuid,
        months -> Jsonb,
        eras -> Jsonb,
        updated_by -> Nullable<Uuid>,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_chat_messages (id) {
        id -> Uuid,
        world_id -> Uuid,
        scene_id -> Nullable<Uuid>,
        author_user_id -> Uuid,
        author_label -> Text,
        body -> Text,
        gm_only -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        speaker_token_id -> Nullable<Uuid>,
        speaker_label -> Nullable<Text>,
    }
}

diesel::table! {
    world_collection_members (id) {
        id -> Uuid,
        collection_id -> Uuid,
        #[max_length = 32]
        member_type -> Varchar,
        member_id -> Uuid,
        sort_order -> Int4,
        added_by -> Uuid,
        created_at -> Timestamp,
    }
}

diesel::table! {
    world_collection_shares (id) {
        id -> Uuid,
        collection_id -> Uuid,
        #[max_length = 32]
        share_code -> Varchar,
        created_by -> Uuid,
        revoked -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_collections (id) {
        id -> Uuid,
        world_id -> Uuid,
        #[max_length = 200]
        name -> Varchar,
        description -> Nullable<Text>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_combatant_budgets (combatant_id) {
        combatant_id -> Uuid,
        action_spent -> Int4,
        bonus_action_spent -> Int4,
        reaction_spent -> Int4,
        movement_spent -> Float8,
        legendary_per_round -> Nullable<Int4>,
        legendary_remaining -> Nullable<Int4>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_combatants (id) {
        id -> Uuid,
        combat_id -> Uuid,
        actor_id -> Nullable<Uuid>,
        token_id -> Nullable<Uuid>,
        label -> Text,
        initiative -> Int4,
        tiebreak -> Int4,
        is_npc -> Bool,
        active -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        downed_by -> Nullable<Text>,
        kind -> Text,
    }
}

diesel::table! {
    world_combats (id) {
        id -> Uuid,
        world_id -> Uuid,
        scene_id -> Nullable<Uuid>,
        round -> Int4,
        active_combatant_id -> Nullable<Uuid>,
        ended_at -> Nullable<Timestamp>,
        created_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        auto_apply -> Nullable<Bool>,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::DeltaForm;
    use super::sql_types::ContentOrigin;

    world_entry_deltas (id) {
        id -> Uuid,
        world_id -> Uuid,
        compendium_id -> Nullable<Uuid>,
        #[max_length = 64]
        kind -> Varchar,
        name -> Text,
        form -> DeltaForm,
        origin -> ContentOrigin,
        field_values -> Nullable<Jsonb>,
        prose_text -> Nullable<Text>,
        changed_by -> Nullable<Uuid>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        book_list_compendium_id -> Nullable<Uuid>,
        #[max_length = 300]
        written_beside_title -> Nullable<Varchar>,
    }
}

diesel::table! {
    world_events (id) {
        id -> Int8,
        world_id -> Uuid,
        event_code -> Int4,
        token_event -> Nullable<Jsonb>,
        created_at -> Timestamp,
        schema_version -> Int4,
        updated_at -> Timestamp,
        created_by -> Uuid,
        updated_by -> Uuid,
    }
}

diesel::table! {
    world_images (id) {
        id -> Uuid,
        world_id -> Uuid,
        #[max_length = 16]
        role -> Varchar,
        uploaded_by -> Uuid,
        content_type -> Text,
        byte_size -> Int8,
        width -> Int4,
        height -> Int4,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    world_inventory_movements (id) {
        id -> Uuid,
        world_id -> Uuid,
        actor_id -> Uuid,
        item_id -> Nullable<Uuid>,
        item_name -> Text,
        quantity -> Int4,
        #[max_length = 16]
        reason -> Varchar,
        grant_id -> Nullable<Uuid>,
        created_by -> Uuid,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    world_invites (id) {
        id -> Uuid,
        world_id -> Uuid,
        #[max_length = 32]
        invite_code -> Varchar,
        max_uses -> Nullable<Int4>,
        used_count -> Int4,
        expires_at -> Nullable<Timestamp>,
        created_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        revoked -> Bool,
        rotated_from -> Nullable<Uuid>,
    }
}

diesel::table! {
    world_item_abilities (id) {
        id -> Uuid,
        item_id -> Uuid,
        ability_id -> Nullable<Uuid>,
        ability_name_snapshot -> Text,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_item_effects (id) {
        id -> Uuid,
        item_id -> Uuid,
        #[max_length = 16]
        effect_type -> Varchar,
        formula -> Text,
        target -> Text,
        #[max_length = 16]
        trigger_kind -> Nullable<Varchar>,
        sort_order -> Int4,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_item_permissions (id) {
        id -> Uuid,
        item_id -> Uuid,
        user_id -> Uuid,
        #[max_length = 16]
        level -> Varchar,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_item_prices (id) {
        id -> Uuid,
        item_id -> Uuid,
        amount -> Int4,
        currency_label -> Nullable<Text>,
        is_suggested -> Bool,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_item_shares (id) {
        id -> Uuid,
        item_id -> Uuid,
        #[max_length = 32]
        share_code -> Varchar,
        created_by -> Uuid,
        revoked -> Bool,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ContentOrigin;

    world_items (id) {
        id -> Uuid,
        world_id -> Uuid,
        name -> Text,
        description -> Nullable<Text>,
        icon_asset_id -> Nullable<Uuid>,
        created_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        reach -> Nullable<Float8>,
        range_normal -> Nullable<Float8>,
        range_long -> Nullable<Float8>,
        needs_line_of_sight -> Bool,
        action_cost -> Text,
        legendary_cost -> Int4,
        multiattack -> Array<Nullable<Uuid>>,
        properties -> Array<Nullable<Text>>,
        origin -> ContentOrigin,
        weight -> Nullable<Float8>,
    }
}

diesel::table! {
    world_live_play (world_id) {
        world_id -> Uuid,
        last_beat_at -> Timestamp,
    }
}

diesel::table! {
    world_lore_aliases (id) {
        id -> Uuid,
        world_id -> Uuid,
        lore_entry_id -> Uuid,
        alias -> Text,
        created_by -> Nullable<Uuid>,
        created_at -> Timestamp,
    }
}

diesel::table! {
    world_lore_entries (id) {
        id -> Uuid,
        world_id -> Uuid,
        title -> Text,
        slug -> Text,
        content -> Text,
        current_revision_id -> Nullable<Uuid>,
        created_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        parent_id -> Nullable<Uuid>,
        hidden -> Bool,
        cover_asset_id -> Nullable<Uuid>,
        cover_focal_x -> Float4,
        cover_focal_y -> Float4,
        lead_asset_id -> Nullable<Uuid>,
        lead_caption -> Nullable<Text>,
        drop_cap -> Bool,
        kind -> Nullable<Text>,
        field_values -> Jsonb,
        date_start_year -> Nullable<Int4>,
        date_start_month -> Nullable<Int4>,
        date_start_day -> Nullable<Int4>,
        date_end_year -> Nullable<Int4>,
        date_end_month -> Nullable<Int4>,
        date_end_day -> Nullable<Int4>,
    }
}

diesel::table! {
    world_lore_image_assets (id) {
        id -> Uuid,
        lore_entry_id -> Uuid,
        uploaded_by -> Uuid,
        original_filename -> Nullable<Text>,
        content_type -> Text,
        byte_size -> Int8,
        created_at -> Timestamp,
    }
}

diesel::table! {
    world_lore_kinds (id) {
        id -> Uuid,
        world_id -> Uuid,
        name -> Text,
        fields -> Jsonb,
        created_by -> Nullable<Uuid>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    world_lore_links (id) {
        id -> Uuid,
        source_lore_entry_id -> Nullable<Uuid>,
        raw_title -> Text,
        #[max_length = 16]
        target_kind -> Varchar,
        target_lore_entry_id -> Nullable<Uuid>,
        target_actor_id -> Nullable<Uuid>,
        created_at -> Timestamp,
        target_item_id -> Nullable<Uuid>,
        target_ability_id -> Nullable<Uuid>,
        source_actor_id -> Nullable<Uuid>,
        source_item_id -> Nullable<Uuid>,
        source_scene_id -> Nullable<Uuid>,
        target_scene_id -> Nullable<Uuid>,
        source_objective_id -> Nullable<Uuid>,
        source_objective_task_id -> Nullable<Uuid>,
        target_objective_id -> Nullable<Uuid>,
        secret_key -> Nullable<Text>,
        source_session_recap_id -> Nullable<Uuid>,
    }
}

diesel::table! {
    world_lore_map_pins (lore_entry_id) {
        lore_entry_id -> Uuid,
        world_id -> Uuid,
        x -> Float4,
        y -> Float4,
        updated_by -> Nullable<Uuid>,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_lore_permissions (id) {
        id -> Uuid,
        lore_entry_id -> Uuid,
        world_member_user_id -> Uuid,
        #[max_length = 16]
        level -> Varchar,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_lore_player_notes (lore_entry_id, user_id) {
        lore_entry_id -> Uuid,
        user_id -> Uuid,
        body -> Text,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    world_lore_revisions (id) {
        id -> Uuid,
        lore_entry_id -> Uuid,
        content_markdown -> Text,
        author_id -> Uuid,
        restored_from_revision_id -> Nullable<Uuid>,
        created_at -> Timestamp,
        via_assistant_write_id -> Nullable<Int8>,
    }
}

diesel::table! {
    world_lore_tags (id) {
        id -> Uuid,
        lore_entry_id -> Uuid,
        tag -> Text,
        created_by -> Uuid,
        created_at -> Timestamp,
    }
}

diesel::table! {
    world_members (id) {
        id -> Uuid,
        world_id -> Uuid,
        user_id -> Uuid,
        #[max_length = 32]
        role -> Varchar,
        joined_at -> Timestamp,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_objective_log (id) {
        id -> Uuid,
        world_id -> Uuid,
        world_event_id -> Nullable<Int8>,
        #[max_length = 24]
        action -> Varchar,
        objective_id -> Nullable<Uuid>,
        task_id -> Nullable<Uuid>,
        objective_title -> Text,
        task_title -> Nullable<Text>,
        detail -> Nullable<Text>,
        actor_ids -> Array<Nullable<Uuid>>,
        to_party -> Bool,
        created_by -> Uuid,
        created_at -> Timestamptz,
        grant_id -> Nullable<Uuid>,
    }
}

diesel::table! {
    world_objective_rewards (id) {
        id -> Uuid,
        world_id -> Uuid,
        objective_id -> Uuid,
        task_id -> Nullable<Uuid>,
        #[max_length = 16]
        kind -> Varchar,
        item_id -> Nullable<Uuid>,
        item_name -> Nullable<Text>,
        amount -> Nullable<Int4>,
        #[max_length = 32]
        unit -> Nullable<Varchar>,
        title -> Nullable<Text>,
        body -> Nullable<Text>,
        known -> Bool,
        position -> Int4,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    world_objective_tasks (id) {
        id -> Uuid,
        objective_id -> Uuid,
        title -> Text,
        body -> Text,
        optional -> Bool,
        hidden -> Bool,
        #[max_length = 16]
        status -> Varchar,
        status_changed_at -> Nullable<Timestamptz>,
        status_changed_by -> Nullable<Uuid>,
        position -> Int4,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    world_objectives (id) {
        id -> Uuid,
        world_id -> Uuid,
        title -> Text,
        body -> Text,
        giver_actor_id -> Nullable<Uuid>,
        place_lore_entry_id -> Nullable<Uuid>,
        place_scene_id -> Nullable<Uuid>,
        #[max_length = 16]
        status -> Varchar,
        status_changed_at -> Nullable<Timestamptz>,
        status_changed_by -> Nullable<Uuid>,
        tags -> Array<Nullable<Text>>,
        position -> Int4,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    world_offers (id) {
        id -> Uuid,
        world_id -> Uuid,
        scene_id -> Uuid,
        attack_id -> Nullable<Uuid>,
        target_token_id -> Uuid,
        target_linked -> Bool,
        kind -> Text,
        amount -> Int4,
        status -> Text,
        resolved_by -> Nullable<Uuid>,
        resolved_on_behalf -> Bool,
        resolved_at -> Nullable<Timestamp>,
        created_by -> Uuid,
        updated_by -> Uuid,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PauseRequestState;

    world_play_pause_requests (id) {
        id -> Uuid,
        world_id -> Uuid,
        world_name -> Text,
        raised_at -> Timestamp,
        state -> PauseRequestState,
        decided_by -> Nullable<Uuid>,
        decided_by_name -> Nullable<Text>,
        decided_at -> Nullable<Timestamp>,
        decision_note -> Nullable<Text>,
        created_by -> Nullable<Uuid>,
        updated_by -> Nullable<Uuid>,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::PauseTriggerKind;

    world_play_pause_triggers (id) {
        id -> Uuid,
        request_id -> Nullable<Uuid>,
        pause_id -> Nullable<Uuid>,
        kind -> PauseTriggerKind,
        moderation_action_id -> Nullable<Uuid>,
        entity_type -> Nullable<Text>,
        entity_id -> Nullable<Uuid>,
        note -> Nullable<Text>,
        recorded_at -> Timestamp,
        created_by -> Nullable<Uuid>,
    }
}

diesel::table! {
    world_play_pauses (id) {
        id -> Uuid,
        world_id -> Uuid,
        world_name -> Text,
        paused_by -> Uuid,
        paused_by_name -> Text,
        paused_at -> Timestamp,
        grounds -> Text,
        request_id -> Nullable<Uuid>,
        lifted_by -> Nullable<Uuid>,
        lifted_by_name -> Nullable<Text>,
        lifted_at -> Nullable<Timestamp>,
        lift_grounds -> Nullable<Text>,
        created_by -> Uuid,
        updated_by -> Uuid,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_reveal_log (id) {
        id -> Uuid,
        world_id -> Uuid,
        #[max_length = 16]
        target_kind -> Varchar,
        target_lore_entry_id -> Nullable<Uuid>,
        target_secret_key -> Nullable<Text>,
        to_actor_id -> Nullable<Uuid>,
        #[max_length = 8]
        action -> Varchar,
        by_user_id -> Nullable<Uuid>,
        at -> Timestamptz,
    }
}

diesel::table! {
    world_reveals (id) {
        id -> Uuid,
        world_id -> Uuid,
        #[max_length = 16]
        target_kind -> Varchar,
        target_actor_id -> Nullable<Uuid>,
        target_lore_entry_id -> Nullable<Uuid>,
        to_actor_id -> Nullable<Uuid>,
        created_by -> Uuid,
        created_at -> Timestamptz,
        target_objective_id -> Nullable<Uuid>,
        target_objective_task_id -> Nullable<Uuid>,
        target_secret_key -> Nullable<Text>,
    }
}

diesel::table! {
    world_reward_grants (id) {
        id -> Uuid,
        world_id -> Uuid,
        objective_id -> Nullable<Uuid>,
        task_id -> Nullable<Uuid>,
        planned_reward_id -> Nullable<Uuid>,
        objective_title -> Nullable<Text>,
        #[max_length = 16]
        kind -> Varchar,
        item_id -> Nullable<Uuid>,
        item_name -> Nullable<Text>,
        amount -> Nullable<Int4>,
        #[max_length = 32]
        unit -> Nullable<Varchar>,
        unit_label -> Nullable<Text>,
        title -> Nullable<Text>,
        body -> Nullable<Text>,
        #[max_length = 8]
        share -> Varchar,
        granted_by -> Uuid,
        granted_at -> Timestamptz,
        revoked_by -> Nullable<Uuid>,
        revoked_at -> Nullable<Timestamptz>,
    }
}

diesel::table! {
    world_reward_receipts (id) {
        id -> Uuid,
        grant_id -> Uuid,
        actor_id -> Uuid,
        actor_label -> Text,
        amount -> Int4,
        taken_back -> Int4,
        shortfall -> Int4,
        position -> Int4,
    }
}

diesel::table! {
    world_roll_records (id) {
        id -> Uuid,
        world_id -> Uuid,
        triggered_by -> Uuid,
        formula -> Text,
        bindings -> Nullable<Jsonb>,
        detail -> Jsonb,
        result_kind -> Text,
        result_value -> Float8,
        created_at -> Timestamptz,
        outcome -> Nullable<Jsonb>,
        visibility -> Text,
        label -> Nullable<Text>,
        revealed_at -> Nullable<Timestamptz>,
        revealed_by -> Nullable<Uuid>,
        actor_id -> Nullable<Uuid>,
        roll_kind -> Nullable<Text>,
        check_id -> Nullable<Text>,
        facets -> Array<Nullable<Text>>,
        reroll_of -> Nullable<Uuid>,
        reroll_spent -> Nullable<Text>,
        speaker_token_id -> Nullable<Uuid>,
        speaker_label -> Nullable<Text>,
    }
}

diesel::table! {
    world_session_recaps (id) {
        id -> Uuid,
        world_id -> Uuid,
        number -> Int4,
        title -> Text,
        played_on -> Nullable<Date>,
        body -> Text,
        created_by -> Nullable<Uuid>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    use diesel::sql_types::*;
    use super::sql_types::ContentOrigin;
    use super::sql_types::StagedState;

    world_staged_content (id) {
        id -> Uuid,
        world_id -> Uuid,
        player_user_id -> Uuid,
        #[max_length = 32]
        kind -> Varchar,
        #[max_length = 200]
        name -> Varchar,
        #[max_length = 200]
        normalized_name -> Varchar,
        #[max_length = 64]
        content_hash -> Bpchar,
        field_values -> Jsonb,
        origin -> ContentOrigin,
        state -> StagedState,
        differs_from -> Nullable<Uuid>,
        first_actor_id -> Nullable<Uuid>,
        adopted_ability_id -> Nullable<Uuid>,
        adopted_item_id -> Nullable<Uuid>,
        decided_by -> Nullable<Uuid>,
        decided_at -> Nullable<Timestamp>,
        created_at -> Timestamp,
        created_by -> Uuid,
        updated_by -> Uuid,
    }
}

diesel::table! {
    world_system_setting_changes (id) {
        id -> Int8,
        world_id -> Uuid,
        system_id -> Text,
        key -> Text,
        old_value -> Nullable<Jsonb>,
        new_value -> Jsonb,
        changed_by -> Nullable<Uuid>,
        changed_at -> Timestamp,
    }
}

diesel::table! {
    world_system_settings (world_id, system_id, key) {
        world_id -> Uuid,
        system_id -> Text,
        key -> Text,
        value -> Jsonb,
        updated_by -> Nullable<Uuid>,
        created_at -> Timestamp,
        updated_at -> Timestamp,
    }
}

diesel::table! {
    world_unadopted_use_attempts (id) {
        id -> Uuid,
        world_id -> Uuid,
        actor_id -> Uuid,
        staged_id -> Uuid,
        user_id -> Uuid,
        #[max_length = 64]
        operation -> Varchar,
        first_at -> Timestamp,
        last_at -> Timestamp,
        attempts -> Int4,
        reported -> Bool,
        chat_message_id -> Nullable<Uuid>,
        created_by -> Uuid,
        updated_by -> Uuid,
    }
}

diesel::table! {
    worlds (id) {
        id -> Uuid,
        name -> Varchar,
        created_at -> Timestamp,
        updated_at -> Timestamp,
        created_by -> Uuid,
        updated_by -> Uuid,
        description -> Nullable<Text>,
        game_system_id -> Nullable<Varchar>,
        interface_pack_id -> Nullable<Varchar>,
        session_notes -> Nullable<Text>,
        allow_player_created_actors -> Bool,
        genie_resource_carryover_enabled -> Bool,
        default_scene_grid_type -> Text,
        active_scene_id -> Nullable<Uuid>,
        auto_apply_npc_damage -> Bool,
        allow_player_actor_art -> Bool,
        rolls_cleared_at -> Nullable<Timestamptz>,
        players_recap -> Nullable<Text>,
        players_recap_updated_at -> Nullable<Timestamptz>,
        link_previews -> Bool,
    }
}

diesel::joinable!(actor_imports -> sheet_import_versions (version_id));
diesel::joinable!(actor_imports -> world_actors (actor_id));
diesel::joinable!(actor_imports -> worlds (world_id));
diesel::joinable!(admin_bootstrap_oauth_sessions -> oauth_providers (provider_id));
diesel::joinable!(assistant_auth_codes -> assistant_connections (connection_id));
diesel::joinable!(assistant_auth_codes -> assistant_consent_requests (consent_request_id));
diesel::joinable!(assistant_calls -> assistant_connections (connection_id));
diesel::joinable!(assistant_connection_worlds -> assistant_connections (connection_id));
diesel::joinable!(assistant_connection_worlds -> world_actors (actor_id));
diesel::joinable!(assistant_connection_worlds -> worlds (world_id));
diesel::joinable!(assistant_connections -> assistant_clients (client_id));
diesel::joinable!(assistant_consent_requests -> assistant_clients (client_id));
diesel::joinable!(assistant_consent_requests -> users (user_id));
diesel::joinable!(assistant_import_links -> assistant_connections (connection_id));
diesel::joinable!(assistant_import_links -> compendiums (compendium_id));
diesel::joinable!(assistant_import_links -> users (user_id));
diesel::joinable!(assistant_import_links -> worlds (world_id));
diesel::joinable!(assistant_tokens -> assistant_connections (connection_id));
diesel::joinable!(attestations -> terms_versions (terms_version_id));
diesel::joinable!(canvas_image_assets -> worlds (world_id));
diesel::joinable!(compendium_entries -> compendiums (compendium_id));
diesel::joinable!(content_adoptions -> worlds (destination_world_id));
diesel::joinable!(content_ai_provenance -> users (assisted_for));
diesel::joinable!(content_ai_provenance -> worlds (world_id));
diesel::joinable!(content_ai_writes -> assistant_connections (connection_id));
diesel::joinable!(content_ai_writes -> users (user_id));
diesel::joinable!(content_ai_writes -> world_events (world_event_id));
diesel::joinable!(content_ai_writes -> worlds (world_id));
diesel::joinable!(feedback_attachments -> feedback_submissions (submission_id));
diesel::joinable!(feedback_delivery_attempts -> feedback_submissions (submission_id));
diesel::joinable!(feedback_submissions -> worlds (world_id));
diesel::joinable!(fog_masks -> scenes (scene_id));
diesel::joinable!(fog_masks -> users (updated_by));
diesel::joinable!(instance_access_events -> users (actor_user_id));
diesel::joinable!(instance_access_settings -> users (updated_by));
diesel::joinable!(instance_invitation_redemptions -> instance_invitations (invitation_id));
diesel::joinable!(instance_invitation_redemptions -> users (user_id));
diesel::joinable!(instance_invitations -> users (created_by));
diesel::joinable!(instance_setting_changes -> users (changed_by));
diesel::joinable!(interaction_requests -> interactives (interactive_id));
diesel::joinable!(interaction_requests -> scenes (scene_id));
diesel::joinable!(interaction_requests -> tokens (token_id));
diesel::joinable!(interactives -> scenes (scene_id));
diesel::joinable!(light_sources -> scenes (scene_id));
diesel::joinable!(light_sources -> tokens (attached_token_id));
diesel::joinable!(login_two_factor_challenges -> users (user_id));
diesel::joinable!(lore_disassociation_notices -> lore_repository_connections (connection_id));
diesel::joinable!(lore_exported_entries -> lore_repository_connections (connection_id));
diesel::joinable!(lore_exported_entries -> world_lore_entries (lore_entry_id));
diesel::joinable!(lore_exported_entries -> world_lore_revisions (exported_revision_id));
diesel::joinable!(lore_fidelity_notes -> lore_repository_connections (connection_id));
diesel::joinable!(lore_fidelity_notes -> world_lore_entries (lore_entry_id));
diesel::joinable!(lore_pending_incoming_changes -> lore_repository_connections (connection_id));
diesel::joinable!(lore_pending_incoming_changes -> users (decided_by));
diesel::joinable!(lore_repository_connections -> worlds (world_id));
diesel::joinable!(lore_sync_grant_sessions -> users (started_by));
diesel::joinable!(lore_sync_grant_sessions -> worlds (world_id));
diesel::joinable!(lore_sync_runs -> lore_repository_connections (connection_id));
diesel::joinable!(mail_outbox -> users (created_by));
diesel::joinable!(oauth_authorization_sessions -> oauth_providers (provider_id));
diesel::joinable!(oauth_link_challenges -> oauth_providers (provider_id));
diesel::joinable!(oauth_link_challenges -> users (user_id));
diesel::joinable!(players_online -> scenes (scene_id));
diesel::joinable!(players_online -> users (player_id));
diesel::joinable!(players_online -> worlds (world_id));
diesel::joinable!(policies -> worlds (world_id));
diesel::joinable!(retired_token_health -> tokens (token_id));
diesel::joinable!(scene_exploration_resets -> scenes (scene_id));
diesel::joinable!(scene_exploration_resets -> users (user_id));
diesel::joinable!(scene_levels -> canvas_image_assets (background_asset_id));
diesel::joinable!(scene_levels -> scenes (scene_id));
diesel::joinable!(scene_state_fingerprints -> scenes (scene_id));
diesel::joinable!(scene_state_fingerprints -> users (updated_by));
diesel::joinable!(scenes -> users (owner_id));
diesel::joinable!(shapes -> scenes (scene_id));
diesel::joinable!(sheet_import_versions -> brought_characters (character_id));
diesel::joinable!(shelf_collection_versions -> compendiums (compendium_id));
diesel::joinable!(token_resource_disclosure -> tokens (token_id));
diesel::joinable!(tokens -> scenes (scene_id));
diesel::joinable!(tokens -> users (owner_user_id));
diesel::joinable!(tokens -> world_actors (actor_id));
diesel::joinable!(user_oauth_accounts -> oauth_providers (provider_id));
diesel::joinable!(user_oauth_accounts -> users (user_id));
diesel::joinable!(user_recovery_codes -> users (user_id));
diesel::joinable!(user_sessions -> users (user_id));
diesel::joinable!(walls -> scenes (scene_id));
diesel::joinable!(world_abilities -> worlds (world_id));
diesel::joinable!(world_ability_effects -> world_abilities (ability_id));
diesel::joinable!(world_ability_permissions -> users (user_id));
diesel::joinable!(world_ability_permissions -> world_abilities (ability_id));
diesel::joinable!(world_ability_shares -> users (created_by));
diesel::joinable!(world_ability_shares -> world_abilities (ability_id));
diesel::joinable!(world_actor_abilities -> world_abilities (ability_id));
diesel::joinable!(world_actor_abilities -> world_actors (actor_id));
diesel::joinable!(world_actor_abilities -> world_staged_content (staged_id));
diesel::joinable!(world_actor_claims -> world_actors (actor_id));
diesel::joinable!(world_actor_claims -> world_members (world_member_id));
diesel::joinable!(world_actor_conditions -> users (applied_by));
diesel::joinable!(world_actor_conditions -> world_actors (actor_id));
diesel::joinable!(world_actor_images -> world_actors (actor_id));
diesel::joinable!(world_actor_inventory -> world_actors (actor_id));
diesel::joinable!(world_actor_inventory -> world_items (item_id));
diesel::joinable!(world_actor_inventory -> world_staged_content (staged_id));
diesel::joinable!(world_actor_permissions -> users (user_id));
diesel::joinable!(world_actor_permissions -> world_actors (actor_id));
diesel::joinable!(world_actor_shares -> users (created_by));
diesel::joinable!(world_actor_shares -> world_actors (actor_id));
diesel::joinable!(world_actor_system_data -> world_actors (actor_id));
diesel::joinable!(world_actors -> scenes (scene_id));
diesel::joinable!(world_actors -> worlds (world_id));
diesel::joinable!(world_assistant_capabilities -> users (updated_by));
diesel::joinable!(world_assistant_capabilities -> worlds (world_id));
diesel::joinable!(world_attacks -> scenes (scene_id));
diesel::joinable!(world_attacks -> world_abilities (ability_id));
diesel::joinable!(world_attacks -> world_combats (combat_id));
diesel::joinable!(world_attacks -> world_items (item_id));
diesel::joinable!(world_attacks -> worlds (world_id));
diesel::joinable!(world_authoring_tool_grants -> world_members (world_member_id));
diesel::joinable!(world_authoring_tool_revocations -> users (revoked_by));
diesel::joinable!(world_authoring_tool_revocations -> world_members (world_member_id));
diesel::joinable!(world_books -> compendiums (compendium_id));
diesel::joinable!(world_books -> users (switched_on_by));
diesel::joinable!(world_books -> worlds (world_id));
diesel::joinable!(world_calendars -> users (updated_by));
diesel::joinable!(world_calendars -> worlds (world_id));
diesel::joinable!(world_chat_messages -> scenes (scene_id));
diesel::joinable!(world_chat_messages -> tokens (speaker_token_id));
diesel::joinable!(world_chat_messages -> users (author_user_id));
diesel::joinable!(world_chat_messages -> worlds (world_id));
diesel::joinable!(world_collection_members -> users (added_by));
diesel::joinable!(world_collection_members -> world_collections (collection_id));
diesel::joinable!(world_collection_shares -> users (created_by));
diesel::joinable!(world_collection_shares -> world_collections (collection_id));
diesel::joinable!(world_collections -> worlds (world_id));
diesel::joinable!(world_combatant_budgets -> world_combatants (combatant_id));
diesel::joinable!(world_combatants -> world_actors (actor_id));
diesel::joinable!(world_combats -> scenes (scene_id));
diesel::joinable!(world_combats -> users (created_by));
diesel::joinable!(world_combats -> worlds (world_id));
diesel::joinable!(world_entry_deltas -> compendiums (compendium_id));
diesel::joinable!(world_entry_deltas -> users (changed_by));
diesel::joinable!(world_entry_deltas -> worlds (world_id));
diesel::joinable!(world_events -> worlds (world_id));
diesel::joinable!(world_images -> users (uploaded_by));
diesel::joinable!(world_images -> worlds (world_id));
diesel::joinable!(world_inventory_movements -> users (created_by));
diesel::joinable!(world_inventory_movements -> world_actors (actor_id));
diesel::joinable!(world_inventory_movements -> world_items (item_id));
diesel::joinable!(world_inventory_movements -> world_reward_grants (grant_id));
diesel::joinable!(world_inventory_movements -> worlds (world_id));
diesel::joinable!(world_invites -> users (created_by));
diesel::joinable!(world_invites -> worlds (world_id));
diesel::joinable!(world_item_abilities -> world_abilities (ability_id));
diesel::joinable!(world_item_abilities -> world_items (item_id));
diesel::joinable!(world_item_effects -> world_items (item_id));
diesel::joinable!(world_item_permissions -> users (user_id));
diesel::joinable!(world_item_permissions -> world_items (item_id));
diesel::joinable!(world_item_prices -> world_items (item_id));
diesel::joinable!(world_item_shares -> users (created_by));
diesel::joinable!(world_item_shares -> world_items (item_id));
diesel::joinable!(world_items -> users (created_by));
diesel::joinable!(world_items -> worlds (world_id));
diesel::joinable!(world_live_play -> worlds (world_id));
diesel::joinable!(world_lore_aliases -> users (created_by));
diesel::joinable!(world_lore_aliases -> world_lore_entries (lore_entry_id));
diesel::joinable!(world_lore_aliases -> worlds (world_id));
diesel::joinable!(world_lore_entries -> users (created_by));
diesel::joinable!(world_lore_entries -> worlds (world_id));
diesel::joinable!(world_lore_image_assets -> users (uploaded_by));
diesel::joinable!(world_lore_kinds -> users (created_by));
diesel::joinable!(world_lore_kinds -> worlds (world_id));
diesel::joinable!(world_lore_links -> world_abilities (target_ability_id));
diesel::joinable!(world_lore_links -> world_objective_tasks (source_objective_task_id));
diesel::joinable!(world_lore_links -> world_session_recaps (source_session_recap_id));
diesel::joinable!(world_lore_map_pins -> users (updated_by));
diesel::joinable!(world_lore_map_pins -> world_lore_entries (lore_entry_id));
diesel::joinable!(world_lore_map_pins -> worlds (world_id));
diesel::joinable!(world_lore_permissions -> users (world_member_user_id));
diesel::joinable!(world_lore_permissions -> world_lore_entries (lore_entry_id));
diesel::joinable!(world_lore_player_notes -> users (user_id));
diesel::joinable!(world_lore_player_notes -> world_lore_entries (lore_entry_id));
diesel::joinable!(world_lore_revisions -> content_ai_writes (via_assistant_write_id));
diesel::joinable!(world_lore_revisions -> users (author_id));
diesel::joinable!(world_lore_tags -> users (created_by));
diesel::joinable!(world_lore_tags -> world_lore_entries (lore_entry_id));
diesel::joinable!(world_members -> users (user_id));
diesel::joinable!(world_members -> worlds (world_id));
diesel::joinable!(world_objective_log -> users (created_by));
diesel::joinable!(world_objective_log -> world_events (world_event_id));
diesel::joinable!(world_objective_log -> world_objective_tasks (task_id));
diesel::joinable!(world_objective_log -> world_objectives (objective_id));
diesel::joinable!(world_objective_log -> world_reward_grants (grant_id));
diesel::joinable!(world_objective_log -> worlds (world_id));
diesel::joinable!(world_objective_rewards -> world_items (item_id));
diesel::joinable!(world_objective_rewards -> world_objective_tasks (task_id));
diesel::joinable!(world_objective_rewards -> world_objectives (objective_id));
diesel::joinable!(world_objective_rewards -> worlds (world_id));
diesel::joinable!(world_objective_tasks -> world_objectives (objective_id));
diesel::joinable!(world_objectives -> scenes (place_scene_id));
diesel::joinable!(world_objectives -> world_actors (giver_actor_id));
diesel::joinable!(world_objectives -> world_lore_entries (place_lore_entry_id));
diesel::joinable!(world_objectives -> worlds (world_id));
diesel::joinable!(world_offers -> scenes (scene_id));
diesel::joinable!(world_offers -> tokens (target_token_id));
diesel::joinable!(world_offers -> world_attacks (attack_id));
diesel::joinable!(world_offers -> worlds (world_id));
diesel::joinable!(world_play_pause_triggers -> world_play_pause_requests (request_id));
diesel::joinable!(world_play_pause_triggers -> world_play_pauses (pause_id));
diesel::joinable!(world_play_pauses -> world_play_pause_requests (request_id));
diesel::joinable!(world_reveal_log -> users (by_user_id));
diesel::joinable!(world_reveal_log -> world_actors (to_actor_id));
diesel::joinable!(world_reveal_log -> world_lore_entries (target_lore_entry_id));
diesel::joinable!(world_reveal_log -> worlds (world_id));
diesel::joinable!(world_reveals -> users (created_by));
diesel::joinable!(world_reveals -> world_lore_entries (target_lore_entry_id));
diesel::joinable!(world_reveals -> world_objective_tasks (target_objective_task_id));
diesel::joinable!(world_reveals -> world_objectives (target_objective_id));
diesel::joinable!(world_reveals -> worlds (world_id));
diesel::joinable!(world_reward_grants -> world_items (item_id));
diesel::joinable!(world_reward_grants -> world_objective_rewards (planned_reward_id));
diesel::joinable!(world_reward_grants -> world_objective_tasks (task_id));
diesel::joinable!(world_reward_grants -> world_objectives (objective_id));
diesel::joinable!(world_reward_grants -> worlds (world_id));
diesel::joinable!(world_reward_receipts -> world_actors (actor_id));
diesel::joinable!(world_reward_receipts -> world_reward_grants (grant_id));
diesel::joinable!(world_roll_records -> tokens (speaker_token_id));
diesel::joinable!(world_roll_records -> world_actors (actor_id));
diesel::joinable!(world_roll_records -> worlds (world_id));
diesel::joinable!(world_session_recaps -> users (created_by));
diesel::joinable!(world_session_recaps -> worlds (world_id));
diesel::joinable!(world_staged_content -> world_abilities (adopted_ability_id));
diesel::joinable!(world_staged_content -> world_actors (first_actor_id));
diesel::joinable!(world_staged_content -> world_items (adopted_item_id));
diesel::joinable!(world_staged_content -> worlds (world_id));
diesel::joinable!(world_system_setting_changes -> users (changed_by));
diesel::joinable!(world_system_setting_changes -> worlds (world_id));
diesel::joinable!(world_system_settings -> users (updated_by));
diesel::joinable!(world_system_settings -> worlds (world_id));
diesel::joinable!(world_unadopted_use_attempts -> world_actors (actor_id));
diesel::joinable!(world_unadopted_use_attempts -> world_chat_messages (chat_message_id));
diesel::joinable!(world_unadopted_use_attempts -> world_staged_content (staged_id));
diesel::joinable!(world_unadopted_use_attempts -> worlds (world_id));

diesel::allow_tables_to_appear_in_same_query!(
    account_notices,
    account_terminations,
    actor_imports,
    admin_bootstrap_oauth_sessions,
    admin_bootstrap_setup,
    assistant_auth_codes,
    assistant_calls,
    assistant_clients,
    assistant_connection_worlds,
    assistant_connections,
    assistant_consent_requests,
    assistant_import_links,
    assistant_tokens,
    attestations,
    auth_security_settings,
    brought_characters,
    canvas_image_assets,
    compendium_entries,
    compendiums,
    content_adoptions,
    content_ai_provenance,
    content_ai_writes,
    content_moderation_actions,
    feedback_attachments,
    feedback_delivery_attempts,
    feedback_destination,
    feedback_submissions,
    fog_masks,
    game_systems,
    instance_access_events,
    instance_access_settings,
    instance_identity,
    instance_invitation_redemptions,
    instance_invitations,
    instance_setting_changes,
    instance_settings,
    interaction_requests,
    interactives,
    legal_enquiries,
    light_sources,
    login_two_factor_challenges,
    lore_disassociation_notices,
    lore_exported_entries,
    lore_fidelity_notes,
    lore_pending_incoming_changes,
    lore_repository_connections,
    lore_sync_grant_sessions,
    lore_sync_runs,
    mail_outbox,
    oauth_authorization_sessions,
    oauth_link_challenges,
    oauth_providers,
    players_online,
    policies,
    retired_token_health,
    scene_exploration_resets,
    scene_levels,
    scene_preview_images,
    scene_state_fingerprints,
    scenes,
    shapes,
    sheet_import_versions,
    shelf_collection_versions,
    terms_versions,
    token_resource_disclosure,
    tokens,
    two_factor_events,
    user_oauth_accounts,
    user_recovery_codes,
    user_sessions,
    users,
    walls,
    walls_block_movement_backfill,
    world_abilities,
    world_ability_effects,
    world_ability_permissions,
    world_ability_shares,
    world_actor_abilities,
    world_actor_claims,
    world_actor_conditions,
    world_actor_images,
    world_actor_inventory,
    world_actor_permissions,
    world_actor_shares,
    world_actor_system_data,
    world_actors,
    world_assistant_capabilities,
    world_attacks,
    world_authoring_tool_grants,
    world_authoring_tool_revocations,
    world_books,
    world_calendars,
    world_chat_messages,
    world_collection_members,
    world_collection_shares,
    world_collections,
    world_combatant_budgets,
    world_combatants,
    world_combats,
    world_entry_deltas,
    world_events,
    world_images,
    world_inventory_movements,
    world_invites,
    world_item_abilities,
    world_item_effects,
    world_item_permissions,
    world_item_prices,
    world_item_shares,
    world_items,
    world_live_play,
    world_lore_aliases,
    world_lore_entries,
    world_lore_image_assets,
    world_lore_kinds,
    world_lore_links,
    world_lore_map_pins,
    world_lore_permissions,
    world_lore_player_notes,
    world_lore_revisions,
    world_lore_tags,
    world_members,
    world_objective_log,
    world_objective_rewards,
    world_objective_tasks,
    world_objectives,
    world_offers,
    world_play_pause_requests,
    world_play_pause_triggers,
    world_play_pauses,
    world_reveal_log,
    world_reveals,
    world_reward_grants,
    world_reward_receipts,
    world_roll_records,
    world_session_recaps,
    world_staged_content,
    world_system_setting_changes,
    world_system_settings,
    world_unadopted_use_attempts,
    worlds,
);
