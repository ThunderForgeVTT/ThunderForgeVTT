//! The three tables of `play_pause_surface_tests`, and who calls each gated
//! field. Apart from the tests so neither file passes the length limit, and
//! public under `test-support` so the app crate's merged-schema test reads the
//! same tables rather than a copy; read `play_pause_surface_tests` first.

/// World-scoped: each calls the gate, and each is run against a paused
/// world. Kept in its own file for length.
#[path = "play_pause_surface_gated.rs"]
mod gated;
#[path = "play_pause_surface_gated_lore.rs"]
mod gated_lore;

/// Every gated field: the play rows, then the lore rows.
pub const GATED: &[(&str, &str)] = &GATED_ALL;
const GATED_ALL: [(&str, &str); gated::GATED_PLAY.len() + gated_lore::GATED_LORE.len()] =
    join(gated::GATED_PLAY, gated_lore::GATED_LORE);

/// The two gated tables as one array, at compile time.
const fn join<const N: usize>(
    a: &[(&'static str, &'static str)],
    b: &[(&'static str, &'static str)],
) -> [(&'static str, &'static str); N] {
    let mut out = [("", ""); N];
    let mut i = 0;
    while i < a.len() {
        out[i] = a[i];
        i += 1;
    }
    let mut j = 0;
    while j < b.len() {
        out[i + j] = b[j];
        j += 1;
    }
    out
}

/// Who calls a gated field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The world's Owner, who runs it.
    GameMaster,
    /// A site admin who is a member with the Player role, so every role check
    /// they pass is the site-admin short-circuit the gate must not share.
    SiteAdmin,
    /// A plain Player.
    Player,
    /// A signed-in account that is not a member, and one that is also a site
    /// admin.
    Newcomer,
    NewcomerSiteAdmin,
}

/// Unless [`CALLED_AS`] says otherwise, every gated field is called by both.
pub const DEFAULT_CALLERS: &[Who] = &[Who::GameMaster, Who::SiteAdmin];

/// Gated fields that one of the default callers cannot reach at all, for a
/// reason that has nothing to do with a pause, and who calls them instead.
///
/// A default caller left out is still called, and must be refused too — so an
/// entry here can narrow who reaches the gate, never who gets through.
pub const CALLED_AS: &[(&str, &[Who], &str)] = &[
    (
        "joinWorld",
        &[Who::Newcomer, Who::NewcomerSiteAdmin],
        "only someone who is not yet a member joins",
    ),
    (
        "claimActor",
        &[Who::Player, Who::SiteAdmin],
        "a Game Master does not claim characters",
    ),
    (
        "createAndClaimActor",
        &[Who::Player, Who::SiteAdmin],
        "a Game Master does not claim characters",
    ),
    (
        "approveSharedRequest",
        &[Who::GameMaster],
        "a request through a shared generator is decided by its sharer, and nobody else (spec 125)",
    ),
    (
        "acceptGeneratedImage",
        &[Who::GameMaster],
        "a picture is used by the person who asked for it, and nobody else (spec 112)",
    ),
    (
        "renameWorld",
        &[Who::GameMaster],
        "renaming is the Owner's alone, with no site-admin bypass",
    ),
    (
        "switchOnCompendium",
        &[Who::GameMaster],
        "managing a world's books has no site-admin bypass (spec 050)",
    ),
    (
        "switchOffCompendium",
        &[Who::GameMaster],
        "managing a world's books has no site-admin bypass (spec 050)",
    ),
    (
        "changeWorldEntry",
        &[Who::GameMaster],
        "managing a world's books has no site-admin bypass (spec 050)",
    ),
    (
        "hideWorldEntry",
        &[Who::GameMaster],
        "managing a world's books has no site-admin bypass (spec 050)",
    ),
    (
        "addWorldEntry",
        &[Who::GameMaster],
        "managing a world's books has no site-admin bypass (spec 050)",
    ),
    (
        "removeKeptAddition",
        &[Who::GameMaster],
        "managing a world's books has no site-admin bypass (spec 050)",
    ),
    (
        "syncBackToCollection",
        &[Who::GameMaster],
        "syncing to a collection is the world owner's alone, with no site-admin bypass (spec 050)",
    ),
    (
        "restoreWorldEntry",
        &[Who::GameMaster],
        "managing a world's books has no site-admin bypass (spec 050)",
    ),
    (
        "adoptStagedContent",
        &[Who::GameMaster],
        "deciding staged content is a content manager's, with no site-admin bypass (spec 048)",
    ),
    (
        "adoptAllStagedContent",
        &[Who::GameMaster],
        "deciding staged content is a content manager's, with no site-admin bypass (spec 048)",
    ),
    (
        "declineStagedContent",
        &[Who::GameMaster],
        "deciding staged content is a content manager's, with no site-admin bypass (spec 048)",
    ),
    (
        "revisitStagedContent",
        &[Who::GameMaster],
        "deciding staged content is a content manager's, with no site-admin bypass (spec 048)",
    ),
];

/// Answered with a per-change report rather than an error (research R5): an
/// error would leave the changes queued and replayed forever. Refused means
/// every change comes back `PLAY_PAUSED`.
pub const REPORTS_INSTEAD: &[&str] = &["reconcileQueuedChanges"];

/// Touches no single world's play, each with the reason. The last group
/// touches a world and is deliberately left open; read it twice.
pub const NOT_WORLD_SCOPED: &[&str] = &[
    // A subscription that counts. No world, no data.
    "tick",
    // Makes a world that did not exist; nothing to be paused.
    "createWorld",
    // A person's own account and sessions.
    "deleteMyData",
    "endSession",
    "endAllSessions",
    // Spec 107: a person's own assistant connections, and consent to one.
    "approveAssistantConsent",
    "declineAssistantConsent",
    "revokeAssistantConnection",
    // Spec 107 US5: opening an assistant's import link, and recording the
    // book it led to on the person's own shelf. Switching the book on in a
    // world is its own mutation, gated as ever.
    "redeemAssistantImportLink",
    "attributeAssistantImport",
    // Spec 107: a world's assistant capabilities are its administration,
    // like its membership; a pause does not stop a Game Master deciding.
    "setWorldAssistantCapabilities",
    // Spec 112: a person's own local AI suite keys, and their own picture
    // jobs: stopping one, throwing one away, following one. None changes a
    // world; using a picture is `acceptGeneratedImage`, gated.
    "createLocalAiKey",
    "revokeLocalAiKey",
    "cancelImageGeneration",
    "discardGeneratedImage",
    // Spec 125: sharing one's own generator with a world is the person's
    // setup of their own connection, like the keys above; it changes nothing
    // in the world. Asking a shared generator is `generateImage`, gated.
    "shareConnection",
    // Spec 125: changing, pausing or stopping one's own share, and declining
    // a request through it: the person's own connection, and a request that
    // then never runs. Approving one starts work: `approveSharedRequest`,
    // gated.
    "updateConnectionShare",
    "stopConnectionShare",
    "declineSharedRequest",
    // Spec 125: whether members share generators with a world, and stopping
    // one share, are the Game Master's administration of the world, like its
    // assistant capabilities: a pause does not stop them deciding.
    "setWorldConnectionSharing",
    "stopWorldConnectionShare",
    // Spec 118: a person's own D&D Beyond connection and sign-in, and their
    // own import jobs: following one, stopping one. Accepting a review only
    // queues it; the job's apply is spec 048's, which refuses a paused world
    // and ends the job FAILED with PLAY_PAUSED.
    "setDndBeyondUsername",
    "removeDndBeyondConnection",
    "setDndBeyondSession",
    "removeDndBeyondSession",
    "acceptDndBeyondImport",
    "cancelDndBeyondImport",
    "dndBeyondImportJobUpdated",
    // Spec 123: a person's own Discord link; a world's registration in a
    // Discord server, which is the Game Master's setup, like the world's
    // assistant capabilities: a pause does not stop them deciding where the
    // world speaks.
    "unlinkDiscord",
    "registerDiscordServer",
    "unregisterDiscordServer",
    // Spec 117: a link to look at one's own waiting picture.
    "imageCandidateLink",
    // Spec 129: a link to look at an approved picture.
    "pictureReferenceLink",
    "imageGenerationJobUpdated",
    // Spec 124 US5: reporting a generated picture tells the administrators
    // and changes nothing in its world.
    "reportGeneratedPicture",
    // A person's own standing, and their route back.
    "fileAppeal",
    "submitCounterNotice",
    // Reporting is open to anybody, about anything, paused or not — a pause is
    // often what a report leads to.
    "submitTakedownNotice",
    "submitLegalEnquiry",
    // `worldId` there is context for the operator reading it, not a write to
    // the world.
    "submitFeedback",
    // The account's own shelf (spec 049). A book on the shelf belongs to its
    // importer, not to any world.
    "createCompendiumFromImport",
    // Collections on that shelf (spec 050 FR-007). A world reading one meets
    // a new version as it meets a re-read book; writing one is not a write to
    // any world.
    "createShelfCollection",
    "writeShelfCollectionEntry",
    "removeShelfCollectionEntry",
    // Restoring an earlier version is a change to the shelf as any write is;
    // worlds reading the collection meet it as a new version.
    "restoreShelfCollectionVersion",
    // --- touches a world, and deliberately not gated -------------------------
    //
    // The shelf again, but removal reaches into worlds: it takes the book off
    // every world's list it is switched on in, paused ones included, with
    // the deltas made against it. Left open because the book is the
    // importer's, and a pause on somebody else's world must not stop a person
    // withdrawing their own content from the instance (the takedown path
    // depends on exactly that).
    "removeCompendium",
    // Deleting a world ends it for good; a pause holds play still while an
    // operator looks, and is not a reason to keep a world its Owner wants
    // gone. Spec 051 names world deletion as staying allowed. The record of
    // the pause keeps its world name for that case (data-model.md).
    "deleteWorld",
    // Spec 123 (research D7): a session's start and end, and what the
    // world's Discord channel hears, are the Game Master's record of the
    // table, not play: ending a session is often what a pause is for.
    "startWorldSession",
    "endWorldSession",
    "setDiscordPostChoices",
    "postRecapToDiscord",
    // Spec 123 US4, US5: a world's Discord invites, role limits and
    // role-loss choice are its Game Master's setup, like its registration
    // above. `joinWithDiscordInvite` does refuse a paused world, in its
    // joining transaction, burning nothing (`discord::invite_tests`); it is
    // here only because the sweep cannot reach it with the feature off.
    "sendDiscordInvite",
    "revokeDiscordInvite",
    "joinWithDiscordInvite",
    "setDiscordRoleLimit",
    "clearDiscordRoleLimit",
    "setDiscordRoleLossChoice",
    "dismissDiscordRoleLoss",
    // No "leave world" mutation exists: `removeMember` refuses self-removal
    // and is gated as a membership change. Were one added, it belongs here —
    // leaving a paused world harms no one.
];

/// The operator's surface, and none of it gated: acting on paused worlds is
/// what an operator is for. Every one is in `admin_surface_tests::ADMIN_ONLY`
/// or guarded by `admin_user`.
pub const OPERATOR: &[&str] = &[
    "pauseWorldPlay",
    // Approving pauses a world, and deciding a request for a world already
    // paused is exactly the case it must not be refused in (FR-036).
    "decidePlayPauseRequest",
    // Lifting is only ever done to a paused world (FR-040).
    "liftWorldPlayPause",
    // Refuses anyone but a site admin: the operator's way to stop a world's
    // repository sync, which a pause should never stand in the way of.
    "deactivateLoreSync",
    "resolveModerationCase",
    // Spec 124 US5: closing a picture report; administrators only.
    "closePictureReport",
    "resolveAppeal",
    "executeTermination",
    "acknowledgeOperatorStatement",
    "updateOauthProvider",
    // Spec 115: tries unsaved sign-in values; instance-wide, never a world's.
    "testOauthProvider",
    "testStorageConnection",
    "updateManifestKey",
    "recalculateDiskUsage",
    "updateTwoFactorPolicy",
    "setInstanceAccessPolicy",
    "createInstanceInvitation",
    "revokeInstanceInvitation",
    "setGithubApplication",
    "checkGithubApplication",
    "updateInstanceSetting",
    // Spec 115: a guided setup's or a feature switch's one write.
    "applyInstanceSettings",
    "sendTestMail",
    "retryOutboxMessage",
    "abandonFeedbackDelivery",
    "resumeFeedbackDelivery",
    "setLegalEnquiryStatus",
];

/// The queries that start play, and so must be gated though they write
/// nothing (contract: *The closed list*).
pub const PLAY_STARTING_QUERIES: &[&str] = &["worldSyncPlan", "worldEventsSince"];
