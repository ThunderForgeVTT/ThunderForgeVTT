//! What assistants may never reach, and why every other root field is not a
//! tool (spec 107 US6, research R2). Read by `mcp_surface_tests` and, for
//! the schema merged with the packs, by the app's twin of it.
//!
//! A root query or mutation is either tagged `@mcp` on its resolver or
//! listed in [`NOT_EXPOSED`] with a reason, never both. The deny lists say
//! what no tag may ever sit on, whatever a scope would allow: running the
//! table (FR-033; ThunderForge never runs a game for anyone), deleting, and
//! the account's and the instance's own administration.

/// Root fields that are not tools, with why. Grouped by why.
const R0: &str = "Runs the table (FR-033): never a tool.";
const R1: &str = "Administers an account, a world's membership or the instance: never a tool.";
const R2: &str = "Deletes what is not content an assistant writes (scenes, worlds, collections, permissions): never a tool.";
const R3: &str = "Uploads a file: an assistant sends no files.";
const R4: &str = "Moderation, legal and operator reads: not an assistant's business.";
const R5: &str = "Play-time state (tokens, scene, rolls, combat, presence): not read in version 1.";
const R6: &str =
    "Account-wide, or the person's own claim: a connection reaches only its granted worlds.";
pub(crate) const R7: &str = "World and scene setup is the Game Master's own: not in version 1.";
const R8: &str =
    "Imports, sharing, sync, staging and rollback are the person's decisions, made in the app.";
const R9: &str = "A content write: US2/US5 decide whether it is tagged.";
const R10: &str = "A read not offered in version 1: tag it when an assistant needs it.";

/// Spec 112: the local AI suite's worker keys. An assistant never mints or
/// sees one; only the person, in the app.
const R11: &str = "A local AI suite's worker key, or the person's own list of jobs: made and read by the person in the app, never an assistant.";

/// Spec 117 (research R11): the web app's search answers whole entries with
/// their text and rendered pages; assistants search with the light
/// `searchLoreEntries` and read what they need by id.
const R12: &str =
    "Answers whole entries, text and rendered page: assistants use searchLoreEntries.";

pub const NOT_EXPOSED: &[(&str, &str)] = &[
    // Spec 123: a person's own Discord link (OAuth consent, made and
    // removed by the person in the app), and the operator's companion card.
    ("myDiscordLink", R1),
    ("unlinkDiscord", R1),
    ("discordCompanion", R4),
    // Spec 123 US4, US5: inviting through Discord and the roles that limit
    // who may be invited are membership administration (owner, 2026-12-21).
    // The role-loss choice is a tool (GM only).
    ("discordInvites", R1),
    ("discordGuildMembers", R1),
    ("discordInvite", R1),
    ("sendDiscordInvite", R1),
    ("revokeDiscordInvite", R1),
    ("joinWithDiscordInvite", R1),
    ("discordRoleLimits", R1),
    ("setDiscordRoleLimit", R1),
    ("clearDiscordRoleLimit", R1),
    ("dismissDiscordRoleLoss", R1),
    // Spec 112: worker keys; the person's own job list (an assistant has
    // the id `generateImage` gave it); the administrator's views.
    ("createLocalAiKey", R11),
    ("revokeLocalAiKey", R11),
    ("myLocalAiKeys", R11),
    ("myImageGenerationJobs", R11),
    ("imageGenerations", R4),
    ("imageGenerationRecord", R4),
    // Spec 124 US5: handling picture reports is the administrator's, in the
    // app (FR-012's intended exception); reporting is a tool.
    ("pictureReports", R4),
    ("closePictureReport", R4),
    ("connectedLocalAiSuites", R4),
    // Answers a Game Master's character connection what only the Game
    // Master sees (found by `player_leak_tests`, T089).
    ("actorKnowledge", R10),
    // Runs the table (FR-033): never a tool.
    ("activateInteractive", R0),
    ("addCombatant", R0),
    ("addLairCombatant", R0),
    ("advanceTurn", R0),
    ("applyActorCondition", R0),
    ("answerSaveModifier", R0),
    ("approveRequest", R0),
    ("attack", R0),
    ("bringPartyToScene", R0),
    ("callForSave", R0),
    ("changeHitPoints", R0),
    ("clearActorCondition", R0),
    ("clearShapes", R0),
    ("clearWorldRolls", R0),
    ("createLightSource", R0),
    ("createShape", R0),
    ("createToken", R0),
    ("createWall", R0),
    ("decidePlayPauseRequest", R0),
    ("deleteLightSource", R0),
    ("deleteShape", R0),
    ("deleteToken", R0),
    ("deleteWall", R0),
    // Spec 126 US2: saves and the effects they start are played at the table.
    ("endActiveEffect", R0),
    ("endCombat", R0),
    ("grantReward", R0),
    ("launchScene", R0),
    ("liftWorldPlayPause", R0),
    ("makeAttack", R0),
    ("moveOwnToken", R0),
    ("moveTokensToLevel", R0),
    ("pauseWorldPlay", R0),
    ("pickUpPlacedItem", R0),
    ("refuseRequest", R0),
    ("removeCombatant", R0),
    ("rerollRoll", R0),
    ("resetInteractive", R0),
    ("resetSceneExploration", R0),
    ("resolveOffer", R0),
    ("reveal", R0),
    // Spec 108: what a player is shown is the Game Master's call at the table.
    ("revealLoreSecret", R0),
    ("revealRoll", R0),
    ("revokeRewardGrant", R0),
    ("rollSave", R0),
    ("rollCheck", R0),
    ("rollDice", R0),
    ("sendChatMessage", R0),
    ("setCombatAutoApply", R0),
    ("setDoorDesignation", R0),
    ("setDoorLock", R0),
    ("setDoorSecret", R0),
    ("setObjectiveStatus", R0),
    ("setOwnPrimaryTokenPhoto", R0),
    ("setSceneExploration", R0),
    ("setSceneTimeOfDay", R0),
    ("setTokenDisclosure", R0),
    ("setTokenLink", R0),
    ("setTokenNameVisibility", R0),
    ("settleObjectiveTask", R0),
    ("startCombat", R0),
    ("updateCombatant", R0),
    ("updateFogMask", R0),
    ("updateLightSource", R0),
    ("updateSceneAmbientLight", R0),
    ("updateShape", R0),
    ("updateToken", R0),
    ("updateWall", R0),
    ("withdrawReveal", R0),
    // Administers an account, a world's membership or the instance: never a tool.
    ("abandonFeedbackDelivery", R1),
    ("abilityPermissions", R1),
    ("abilityShareLink", R1),
    ("acknowledgeOperatorStatement", R1),
    ("actorPermissions", R1),
    ("actorShareLink", R1),
    ("addCollectionMember", R1),
    ("authoringToolGrants", R1),
    ("beginLoreRepositoryConnection", R1),
    ("claimActor", R1),
    ("collectionMembers", R1),
    ("collectionShareLink", R1),
    ("completeLoreRepositoryConnection", R1),
    ("createAbilityShareLink", R1),
    ("createActorShareLink", R1),
    ("createAndClaimActor", R1),
    ("createCollectionShareLink", R1),
    ("createInstanceInvitation", R1),
    ("createItemShareLink", R1),
    ("deactivateLoreSync", R1),
    ("deleteMyData", R1),
    ("deleteWorld", R1),
    ("endAllSessions", R1),
    ("endSession", R1),
    ("executeTermination", R1),
    ("exportMyData", R1),
    // Spec 118: the D&D Beyond username and sign-in are the person's own
    // connection (spec 107 FR-029): never a tool.
    ("myDndBeyondConnection", R1),
    ("setDndBeyondUsername", R1),
    ("removeDndBeyondConnection", R1),
    ("setDndBeyondSession", R1),
    ("removeDndBeyondSession", R1),
    ("fileAppeal", R1),
    ("generateInviteCode", R1),
    ("instanceInvitations", R1),
    ("itemPermissions", R1),
    ("itemShareLink", R1),
    ("joinWorld", R1),
    ("loreEntryPermissions", R1),
    ("mySessions", R1),
    ("myTwoFactorEvents", R1),
    ("recalculateDiskUsage", R1),
    ("removeCollectionMember", R1),
    ("removeLoreRepositoryConnection", R1),
    ("removeMember", R1),
    ("resolveAppeal", R1),
    ("resolveModerationCase", R1),
    ("resumeFeedbackDelivery", R1),
    ("retryOutboxMessage", R1),
    ("revokeAbilityShareLink", R1),
    ("revokeActorShareLink", R1),
    ("revokeCollectionShareLink", R1),
    ("revokeInstanceInvitation", R1),
    ("revokeInviteCode", R1),
    ("revokeItemShareLink", R1),
    ("rotateInviteCode", R1),
    ("sendTestMail", R1),
    ("setAbilityPermission", R1),
    ("setActorPermission", R1),
    ("setAuthoringToolGrant", R1),
    ("setGithubApplication", R1),
    ("setInstanceAccessPolicy", R1),
    ("setItemPermission", R1),
    ("setLegalEnquiryStatus", R1),
    ("setLorePermission", R1),
    ("submitCounterNotice", R1),
    ("submitLegalEnquiry", R1),
    ("submitTakedownNotice", R1),
    ("testOauthProvider", R1),
    ("testStorageConnection", R1),
    ("twoFactorCoverage", R1),
    ("unclaimActor", R1),
    ("updateInstanceSetting", R1),
    ("applyInstanceSettings", R1),
    ("updateManifestKey", R1),
    ("updateMemberRole", R1),
    ("updateOauthProvider", R1),
    ("updateTwoFactorPolicy", R1),
    ("worldByInviteCode", R1),
    ("worldInvites", R1),
    ("worldMember", R1),
    ("worldMembers", R1),
    // Spec 107 US3: consent, connected assistants, world capabilities.
    ("approveAssistantConsent", R1),
    ("assistantConsentRequest", R1),
    ("declineAssistantConsent", R1),
    ("myAssistantConnections", R1),
    ("revokeAssistantConnection", R1),
    ("setWorldAssistantCapabilities", R1),
    // Spec 107 US5: the person opens an assistant's import link in the app.
    ("attributeAssistantImport", R8),
    ("redeemAssistantImportLink", R8),
    // Deletes: never a tool in version 1.
    ("deleteCollection", R2),
    ("deleteInteractive", R2),
    ("deleteScene", R2),
    ("deleteSceneLevel", R2),
    ("removeAbilityPermission", R2),
    ("removeActorPermission", R2),
    ("removeCompendium", R2),
    ("removeItemPermission", R2),
    ("removeKeptAddition", R2),
    ("removeLorePermission", R2),
    ("removeShelfCollectionEntry", R2),
    // Uploads a file: an assistant sends no files.
    ("uploadActorImage", R3),
    ("uploadCanvasImage", R3),
    ("uploadLoreImage", R3),
    ("uploadWorldImage", R3),
    // Moderation, legal and operator reads: not an assistant's business.
    ("accountStanding", R4),
    ("adminAccount", R4),
    ("adminBootstrapSettings", R4),
    ("adminStats", R4),
    ("adminAttention", R4),
    ("adminHealth", R4),
    ("adminFeatures", R4),
    ("assistantUsageByAccount", R4),
    ("adminWelcomeSummary", R4),
    ("allWorlds", R4),
    ("attestationsFor", R4),
    ("authSecuritySettings", R4),
    ("checkGithubApplication", R4),
    ("featureFlags", R4),
    ("feedbackDestinationNotice", R4),
    ("githubApplications", R4),
    ("healthcheck", R4),
    ("instanceAccessEvents", R4),
    ("instanceAccessSettings", R4),
    ("instanceOperatorAcknowledgement", R4),
    ("instanceReadiness", R4),
    ("instanceRepositoryIntegration", R4),
    ("instanceSettingChanges", R4),
    ("instanceSettings", R4),
    ("legalDocumentVersion", R4),
    ("legalEnquiries", R4),
    ("mailAvailability", R4),
    ("mailOutbox", R4),
    ("moderationCase", R4),
    ("moderationCasePictures", R4),
    ("moderationHistoryForAccount", R4),
    ("moderationStatus", R4),
    ("myAttestations", R4),
    ("myNotices", R4),
    ("myStanding", R4),
    ("mySubmissions", R4),
    ("oauthProviders", R4),
    ("openLegalEnquiryCounts", R4),
    ("operatorStatement", R4),
    ("publishedOperatorValues", R4),
    ("repeatInfringerFlags", R4),
    ("serverVersion", R4),
    ("sharingTerms", R4),
    ("submitFeedback", R4),
    ("systemChecks", R4),
    ("telemetryStatus", R4),
    ("undeliveredFeedback", R4),
    // Play-time state (tokens, scene, rolls, combat, presence): not read in version 1.
    ("activeCombat", R5),
    ("baseMaps", R5),
    ("canvasImageAssetsForScene", R5),
    ("defaultBaseMapId", R5),
    ("fogMask", R5),
    ("heartbeat", R5),
    ("interactives", R5),
    ("lightSources", R5),
    ("peerSessions", R5),
    ("pendingInteractionRequests", R5),
    ("pendingOffers", R5),
    ("playFieldClaim", R5),
    ("playPauseCandidates", R5),
    ("playPauseRequests", R5),
    ("playPauses", R5),
    ("previewAttack", R5),
    ("rollsWithAdvantage", R5),
    ("sceneAttacks", R5),
    ("sceneEffects", R5),
    ("sceneSaves", R5),
    ("sceneExploration", R5),
    ("sceneLevels", R5),
    ("sceneUnits", R5),
    ("sendPeerSignal", R5),
    ("shapeCreators", R5),
    ("shapes", R5),
    ("tokenAttributes", R5),
    ("tokenGrid", R5),
    ("tokenStatus", R5),
    ("tokenVision", R5),
    ("tokens", R5),
    ("validateDiceFormula", R5),
    ("walls", R5),
    ("worldChatMessages", R5),
    ("worldEvent", R5),
    ("worldEventsSince", R5),
    ("worldPlayState", R5),
    ("worldPresence", R5),
    ("worldRoll", R5),
    ("worldRollRecords", R5),
    ("worldRolls", R5),
    // Spec 123: whether a session is under way, for the world frame's
    // Start/End control; the tools that start and end one answer it.
    ("worldSession", R5),
    // Spec 123: the app's own switch for showing "Post to Discord" on a
    // recap; `postRecapToDiscord` says why when it cannot post.
    ("worldPostsToDiscord", R10),
    ("worldSyncBackPlan", R5),
    ("worldSyncPlan", R5),
    // Account-wide, or the person's own claim: a connection reaches only its granted worlds.
    ("availableActors", R6),
    ("me", R6),
    ("myActorClaim", R6),
    ("myCharacters", R6),
    ("myDmWorlds", R6),
    ("myLibrary", R6),
    ("myWorldEvents", R6),
    ("myWorlds", R6),
    ("myWorldsWithRole", R6),
    // World and scene setup is the Game Master's own: not in version 1.
    ("createInteractive", R7),
    ("createScene", R7),
    ("createSceneLevel", R7),
    ("createWorld", R7),
    ("renameWorld", R7),
    ("reorderSceneLevels", R7),
    ("setWorldLinkPreviews", R7),
    ("setWorldSystemSetting", R7),
    ("updateInteractive", R7),
    ("updateScene", R7),
    ("updateSceneHidden", R7),
    ("updateSceneLevel", R7),
    ("updateWorldAllowPlayerActorArt", R7),
    ("updateWorldAllowPlayerCreatedActors", R7),
    ("updateWorldAutoApplyNpcDamage", R7),
    ("updateWorldCriticalDamage", R7),
    ("updateWorldDefaultSceneGridType", R7),
    ("updateWorldGameSystem", R7),
    ("updateWorldGenieResourceCarryover", R7),
    ("updateWorldPlayersRollSaves", R7),
    ("updateWorldInterfacePack", R7),
    ("updateWorldPlayersRecap", R7),
    ("updateWorldSessionNotes", R7),
    // Imports, sharing, sync, staging and rollback are the person's decisions, made in the app.
    ("acceptLoreIncomingChange", R8),
    ("acknowledgeLoreSyncNotice", R8),
    ("applySheetImport", R8),
    ("compendiumForFileHash", R8),
    ("compendiumUnattachedDeltas", R8),
    ("compendiumsOfferedToWorld", R8),
    ("copySharedAbilityToWorld", R8),
    ("copySharedActorToWorld", R8),
    ("copySharedCollectionToWorld", R8),
    ("copySharedItemToWorld", R8),
    ("createCompendiumFromImport", R8),
    ("declineLoreIncomingChange", R8),
    ("declineStagedContent", R8),
    ("downloadShelfCollection", R8),
    ("lorePendingChanges", R8),
    ("loreRepositoryConnection", R8),
    ("loreSyncRuns", R8),
    ("reconcileQueuedChanges", R8),
    ("resolveLoreSyncDivergence", R8),
    ("restoreShelfCollectionVersion", R8),
    ("revisitStagedContent", R8),
    ("sharedAbility", R8),
    ("sharedActor", R8),
    ("sharedCollection", R8),
    ("sharedItem", R8),
    ("sheetImportPreview", R8),
    ("shelfCollectionVersionEntries", R8),
    ("shelfCollectionVersions", R8),
    ("switchOffCompendium", R8),
    ("switchOnCompendium", R8),
    ("syncBackToCollection", R8),
    // A content write: US2/US5 decide whether it is tagged.
    ("addWorldEntry", R9),
    ("changeWorldEntry", R9),
    ("createCollection", R9),
    ("createShelfCollection", R9),
    ("hideWorldEntry", R9),
    ("restoreWorldEntry", R9),
    ("setAbilityGmOnly", R9),
    ("setLoreEntryHidden", R9),
    ("updateCollection", R9),
    // A read not offered in version 1: tag it when an assistant needs it.
    ("alreadyMember", R10),
    ("authoringTools", R10),
    ("backlinks", R10),
    ("effectRegistry", R10),
    ("inventoryOrigins", R10),
    ("itemReceipts", R10),
    ("objectiveLog", R10),
    ("rewardUnits", R10),
    ("systemManifest", R10),
    ("worldAdditionsWithoutBook", R10),
    ("worldContentInventory", R10),
    ("worldStatistics", R10),
    ("worldSystemSettings", R10),
    // Spec 117: replaced for assistants by a light search.
    ("searchLore", R12),
];

/// Running the table: turns, rolls, tokens, scenes in play, pause, chat,
/// objective progress and rewards (FR-033). Never a tool.
pub const TABLE_RUNNING: &[&str] = &[
    "activateInteractive",
    "addCombatant",
    "addLairCombatant",
    "advanceTurn",
    "answerSaveModifier",
    "applyActorCondition",
    "approveRequest",
    "attack",
    "bringPartyToScene",
    "callForSave",
    "changeHitPoints",
    "clearActorCondition",
    "clearShapes",
    "clearWorldRolls",
    "createLightSource",
    "createShape",
    "createToken",
    "createWall",
    "decidePlayPauseRequest",
    "deleteLightSource",
    "deleteShape",
    "deleteToken",
    "deleteWall",
    "endActiveEffect",
    "endCombat",
    "grantReward",
    "launchScene",
    "liftWorldPlayPause",
    "makeAttack",
    "moveOwnToken",
    "moveTokensToLevel",
    "pauseWorldPlay",
    "pickUpPlacedItem",
    "refuseRequest",
    "removeCombatant",
    "rerollRoll",
    "resetInteractive",
    "resetSceneExploration",
    "resolveOffer",
    "reveal",
    "revealRoll",
    "revokeRewardGrant",
    "rollCheck",
    "rollDice",
    "rollSave",
    "sendChatMessage",
    "setCombatAutoApply",
    "setDoorDesignation",
    "setDoorLock",
    "setDoorSecret",
    "setObjectiveStatus",
    "setOwnPrimaryTokenPhoto",
    "setSceneExploration",
    "setSceneTimeOfDay",
    "setTokenDisclosure",
    "setTokenLink",
    "setTokenNameVisibility",
    "settleObjectiveTask",
    "startCombat",
    "updateCombatant",
    "updateFogMask",
    "updateLightSource",
    "updateSceneAmbientLight",
    "updateShape",
    "updateToken",
    "updateWall",
    "withdrawReveal",
];

/// Deleting anything. Never a tool in version 1; a field whose name starts
/// with one of [`DELETING_PREFIXES`] counts even when not listed.
pub const DELETING: &[&str] = &["clearShapes", "clearWorldRolls"];

pub const DELETING_PREFIXES: &[&str] = &["delete", "remove", "purge", "destroy"];

/// The account's and the instance's administration, on top of
/// `admin_surface_tests::ADMIN_ONLY`: sessions, two-factor, invitations,
/// membership and roles, consent and connections, and deleting an account
/// or a world.
pub const ACCOUNT_AND_ADMIN: &[&str] = &[
    // Spec 123: a person's Discord link; the companion's operator card.
    "myDiscordLink",
    "unlinkDiscord",
    "discordCompanion",
    // Spec 123 US4, US5: Discord invites and role limits (membership).
    "discordInvites",
    "discordGuildMembers",
    "discordInvite",
    "sendDiscordInvite",
    "revokeDiscordInvite",
    "joinWithDiscordInvite",
    "discordRoleLimits",
    "setDiscordRoleLimit",
    "clearDiscordRoleLimit",
    "dismissDiscordRoleLoss",
    // Spec 118: a person's D&D Beyond connection and sign-in.
    "myDndBeyondConnection",
    "setDndBeyondUsername",
    "removeDndBeyondConnection",
    "setDndBeyondSession",
    "removeDndBeyondSession",
    "approveAssistantConsent",
    "assistantConsentRequest",
    "declineAssistantConsent",
    "myAssistantConnections",
    "revokeAssistantConnection",
    "setWorldAssistantCapabilities",
    "abandonFeedbackDelivery",
    "abilityPermissions",
    "abilityShareLink",
    "acknowledgeOperatorStatement",
    "actorPermissions",
    "actorShareLink",
    "addCollectionMember",
    "authoringToolGrants",
    "beginLoreRepositoryConnection",
    "claimActor",
    "collectionMembers",
    "collectionShareLink",
    "completeLoreRepositoryConnection",
    "createAbilityShareLink",
    "createActorShareLink",
    "createAndClaimActor",
    "createCollectionShareLink",
    "createInstanceInvitation",
    "createItemShareLink",
    "deactivateLoreSync",
    "deleteMyData",
    "deleteWorld",
    "endAllSessions",
    "endSession",
    "executeTermination",
    "exportMyData",
    "fileAppeal",
    "generateInviteCode",
    "instanceInvitations",
    "itemPermissions",
    "itemShareLink",
    "joinWorld",
    "loreEntryPermissions",
    "mySessions",
    "myTwoFactorEvents",
    "recalculateDiskUsage",
    "removeCollectionMember",
    "removeLoreRepositoryConnection",
    "removeMember",
    "resolveAppeal",
    "resolveModerationCase",
    "resumeFeedbackDelivery",
    "retryOutboxMessage",
    "revokeAbilityShareLink",
    "revokeActorShareLink",
    "revokeCollectionShareLink",
    "revokeInstanceInvitation",
    "revokeInviteCode",
    "revokeItemShareLink",
    "rotateInviteCode",
    "sendTestMail",
    "setAbilityPermission",
    "setActorPermission",
    "setAuthoringToolGrant",
    "setGithubApplication",
    "setInstanceAccessPolicy",
    "setItemPermission",
    "setLegalEnquiryStatus",
    "setLorePermission",
    "submitCounterNotice",
    "submitLegalEnquiry",
    "submitTakedownNotice",
    "testOauthProvider",
    "testStorageConnection",
    "twoFactorCoverage",
    "unclaimActor",
    "updateInstanceSetting",
    "updateManifestKey",
    "updateMemberRole",
    "updateOauthProvider",
    "updateTwoFactorPolicy",
    "worldByInviteCode",
    "worldInvites",
    "worldMember",
    "worldMembers",
];

/// Tools named like a removal that edit instead, so they sit outside
/// `content:delete`; each says why. Named one by one: any other `clear…`,
/// `detach…` or deletion still needs that scope.
pub const NOT_A_REMOVAL: &[(&str, &str)] = &[(
    "clearRulesMark",
    "Takes back the mark `setRulesMark` made, under the same `items:write`; the entry stays (owner, 2026-12-24).",
)];

/// Writing tools that name no single piece of content in their answer, so
/// the executor cannot tag them; each says why that is right (spec 113).
pub const WRITES_UNTAGGED: &[(&str, &str)] = &[
    (
        "setRulesMark",
        "A Game Master's note on how an entry is run, not content: nothing to mark as AI-assisted.",
    ),
    (
        "clearRulesMark",
        "Takes a Game Master's note away, not content: nothing to mark as AI-assisted.",
    ),
    (
        "setLoreAutoLink",
        "A world setting, not content: nothing to mark as AI-assisted.",
    ),
    (
        "createLoreRelationshipType",
        "A world's vocabulary, not content; the relationships using it are tagged.",
    ),
    (
        "updateLoreRelationshipType",
        "A world's vocabulary, not content; the relationships using it are tagged.",
    ),
    (
        "retireLoreRelationshipType",
        "A world's vocabulary, not content; the relationships using it are tagged.",
    ),
    (
        "applyLoreLinkProposals",
        "Writes many entries; the resolver tags each one it changed.",
    ),
    (
        "resolveImportedLoreLinks",
        "Writes many entries; the resolver tags each one it changed.",
    ),
    (
        "importLorePage",
        "The entry sits inside the answer; the resolver tags it.",
    ),
    (
        "imageCandidateLink",
        "A link to look at a picture: nothing in a world is written or used.",
    ),
    (
        "pictureReferenceLink",
        "A link to look at an approved picture: nothing in a world is written or used.",
    ),
    (
        "updateActorReferenceSheet",
        "A sheet's short description, which only the picture generator reads: the character is unchanged and players never see it.",
    ),
    (
        "requestActorSheetUpload",
        "An upload ticket: nothing is written until a picture is sent to it, and a sheet is not shown to players.",
    ),
    (
        "requestPlaceViewUpload",
        "An upload ticket: nothing is written until a picture is sent to it, and a view is not shown to players.",
    ),
    (
        "reorderPlaceViews",
        "The order of a location's views, which only the picture generator uses: the entry is unchanged.",
    ),
    (
        "editLoreEntry",
        "A dry run writes nothing; the resolver tags the entry when it saves.",
    ),
    (
        "importSessionRecap",
        "A recap, which carries no AI-assisted mark of its own, as createSessionRecap.",
    ),
    (
        "registerDiscordServer",
        "A world's connection to a Discord server, not content: nothing to mark as AI-assisted.",
    ),
    (
        "unregisterDiscordServer",
        "A world's connection to a Discord server, not content: nothing to mark as AI-assisted.",
    ),
    // Spec 123: the table's record and its Discord channel's choices.
    (
        "startWorldSession",
        "A world event saying a session started: not content.",
    ),
    (
        "endWorldSession",
        "A world event saying a session ended: not content.",
    ),
    (
        "setDiscordPostChoices",
        "A world setting, not content: nothing to mark as AI-assisted.",
    ),
    (
        "postRecapToDiscord",
        "Posts a recap as it stands to Discord; the recap itself is not written.",
    ),
    (
        "setDiscordRoleLossChoice",
        "A world's Discord setting, not content: nothing to mark as AI-assisted.",
    ),
    // Spec 125: ending a connection share and a world's sharing switch.
    (
        "stopConnectionShare",
        "Ends the owner's share of their connection: a sharing setting, not content.",
    ),
    (
        "stopWorldConnectionShare",
        "A Game Master ends a share into their world: a sharing setting, not content.",
    ),
    (
        "setWorldConnectionSharing",
        "A world setting, not content: nothing to mark as AI-assisted.",
    ),
];

/// Spec 121 (G6): every `JSON` argument or input field of a tool, by dotted
/// path, with why it carries no id that reaches a world. Reach reads ids
/// inside a `JSON` value only where the key looks like one, so a value used
/// to find rows would slip past it; each listed here is data the resolver
/// stores or applies, never looks anything up by.
pub const JSON_ARGUMENTS: &[(&str, &str, &str)] = &[
    (
        "acceptDndBeyondImport",
        "input.corrections",
        "The same overrides as the plan's, applied to the reading the plan was made from before it is checked against `planHash`; the actor is the job's (`input.jobId`).",
    ),
    (
        "dndBeyondImportPlan",
        "corrections",
        "Field path to value overrides of the sheet's reading (`abilities.str: 9`), applied to the reading before planning; the job is the caller's own and its actor is reached through `jobId`.",
    ),
    (
        "setAbilityRules",
        "rules",
        "The ability's rules block (a save, its outcomes, repeat, duration), validated against the world's system and stored on the ability `abilityId` reaches; nothing is looked up by it.",
    ),
    (
        "setItemRules",
        "rules",
        "The item's rules block, validated against the world's system and stored on the item `itemId` reaches; nothing is looked up by it.",
    ),
    (
        "updateActorSystemData",
        "input.data",
        "The actor's sheet values of one `dataType`, checked by the game system's validators and stored on the actor `input.actorId` reaches; nothing is looked up by them.",
    ),
    (
        "writeShelfCollectionEntry",
        "fieldValues",
        "The entry's own field values, stored as written in the caller's own collection (`collectionId`, account-scoped and checked by the resolver); nothing is looked up by them.",
    ),
];

/// The dotted paths of every `JSON`-typed argument of `tool`, input objects
/// followed (each once per path, so a recursive input ends).
pub fn json_argument_paths(
    index: &thunderforge_mcp::surface::SchemaIndex,
    tool: &thunderforge_mcp::ToolDescriptor,
) -> Vec<String> {
    fn walk(
        index: &thunderforge_mcp::surface::SchemaIndex,
        path: &str,
        ty: &str,
        visiting: &mut Vec<String>,
        out: &mut Vec<String>,
    ) {
        if ty == "JSON" {
            out.push(path.to_owned());
            return;
        }
        if visiting.iter().any(|v| v == ty) {
            return;
        }
        if let Some(def) = index.get(ty)
            && let async_graphql::parser::types::TypeKind::InputObject(input) = &def.kind
        {
            visiting.push(ty.to_owned());
            for field in &input.fields {
                let field = &field.node;
                let ty = field.ty.node.to_string();
                let base = ty.trim_matches(|c| c == '[' || c == ']' || c == '!');
                walk(
                    index,
                    &format!("{path}.{}", field.name.node),
                    base,
                    visiting,
                    out,
                );
            }
            visiting.pop();
        }
    }
    let mut out = Vec::new();
    for arg in &tool.arguments {
        walk(index, &arg.name, &arg.base_type, &mut Vec::new(), &mut out);
    }
    out
}
