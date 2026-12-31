//! The lore rows of `play_pause_surface_tables`'s gated table: every
//! world-scoped lore root field and the request that calls it. Split from
//! `play_pause_surface_gated` for length; read `play_pause_surface_tests`
//! first.

/// World-scoped: each calls the gate, and each is run against a paused world.
/// `{name}` placeholders are the rows `seed` makes before the pause.
pub const GATED_LORE: &[(&str, &str)] = &[
    // --- lore (T034) ---------------------------------------------------------
    (
        "createLoreEntry",
        r#"mutation { createLoreEntry(input: { worldId: "{world}", title: "x" }) { __typename } }"#,
    ),
    (
        "updateLoreEntry",
        r#"mutation { updateLoreEntry(input: { loreEntryId: "{lore}", title: "y" }) { __typename } }"#,
    ),
    // Spec 117 US3: an edit by quotes (a dry run is refused alike).
    (
        "editLoreEntry",
        r#"mutation { editLoreEntry(input: { loreEntryId: "{lore}", baseRevisionId: "{loreRevision}", replacements: [{ oldText: "a", newText: "b" }] }) { __typename } }"#,
    ),
    (
        "deleteLoreEntry",
        r#"mutation { deleteLoreEntry(loreEntryId: "{lore}") }"#,
    ),
    (
        "restoreLoreRevision",
        r#"mutation { restoreLoreRevision(revisionId: "{loreRevision}") { __typename } }"#,
    ),
    (
        "setLorePermission",
        r#"mutation { setLorePermission(input: { loreEntryId: "{lore}", userId: "{player}", level: VIEWER }) { __typename } }"#,
    ),
    (
        "removeLorePermission",
        r#"mutation { removeLorePermission(loreEntryId: "{lore}", userId: "{player}") }"#,
    ),
    ("uploadLoreImage", r#"UPLOAD uploadLoreImage"#),
    // --- spec 105: hidden lore, reveals, the world's look and recap -------
    (
        "setLoreEntryHidden",
        r#"mutation { setLoreEntryHidden(loreEntryId: "{lore}", hidden: true) { __typename } }"#,
    ),
    (
        "reveal",
        r#"mutation { reveal(worldId: "{world}", target: LORE_ENTRY, targetId: "{lore}") { __typename } }"#,
    ),
    (
        "withdrawReveal",
        r#"mutation { withdrawReveal(revealId: "{reveal}") }"#,
    ),
    ("uploadWorldImage", r#"UPLOAD uploadWorldImage"#),
    (
        "removeWorldImage",
        r#"mutation { removeWorldImage(worldId: "{world}", role: ICON) }"#,
    ),
    (
        "setWorldLinkPreviews",
        r#"mutation { setWorldLinkPreviews(worldId: "{world}", enabled: true) { __typename } }"#,
    ),
    (
        "updateWorldPlayersRecap",
        r#"mutation { updateWorldPlayersRecap(worldId: "{world}", recap: "x") { __typename } }"#,
    ),
    (
        "moveLoreEntry",
        r#"mutation { moveLoreEntry(input: { loreEntryId: "{lore}" }) { __typename } }"#,
    ),
    (
        "addLoreTag",
        r#"mutation { addLoreTag(input: { loreEntryId: "{lore}", tag: "x" }) }"#,
    ),
    (
        "removeLoreTag",
        r#"mutation { removeLoreTag(input: { loreEntryId: "{lore}", tag: "x" }) }"#,
    ),
    // --- spec 108: the lore wiki --------------------------------------------
    // Spec 110: refuses as `uploadLoreImage` does.
    (
        "requestLoreImageUpload",
        r#"mutation { requestLoreImageUpload(loreEntryId: "{lore}") { __typename } }"#,
    ),
    // Spec 111: each refuses as its target's upload or update does.
    (
        "requestActorImageUpload",
        r#"mutation { requestActorImageUpload(actorId: "{actor}", role: "portrait") { __typename } }"#,
    ),
    (
        "requestWorldImageUpload",
        r#"mutation { requestWorldImageUpload(worldId: "{world}", role: ICON) { __typename } }"#,
    ),
    (
        "requestSceneImageUpload",
        r#"mutation { requestSceneImageUpload(sceneId: "{scene}") { __typename } }"#,
    ),
    (
        "setSceneBackground",
        r#"mutation { setSceneBackground(sceneId: "{scene}", assetId: "{scene}") { __typename } }"#,
    ),
    // Spec 112: asking for a picture runs the target's own upload check,
    // and using one runs the upload itself.
    (
        "generateImage",
        r#"mutation { generateImage(input: { target: { kind: ACTOR, id: "{actor}", role: "portrait" }, prompt: "a knight" }) { __typename } }"#,
    ),
    // Spec 129: a character's sheet refuses as its art does, a location's
    // views as its entry does.
    (
        "requestActorSheetUpload",
        r#"mutation { requestActorSheetUpload(actorId: "{actor}", subject: "a knight", depictedAs: MAN) { __typename } }"#,
    ),
    (
        "updateActorReferenceSheet",
        r#"mutation { updateActorReferenceSheet(actorId: "{actor}", subject: "a knight", depictedAs: MAN) { __typename } }"#,
    ),
    (
        "removeActorReferenceSheet",
        r#"mutation { removeActorReferenceSheet(actorId: "{actor}") }"#,
    ),
    (
        "requestPlaceViewUpload",
        r#"mutation { requestPlaceViewUpload(viewId: "{placeView}") { __typename } }"#,
    ),
    (
        "addPlaceView",
        r#"mutation { addPlaceView(entryId: "{place}", name: "The yard", words: "a yard") { __typename } }"#,
    ),
    (
        "updatePlaceView",
        r#"mutation { updatePlaceView(id: "{placeView}", name: "The gate", words: "a gate") { __typename } }"#,
    ),
    (
        "reorderPlaceViews",
        r#"mutation { reorderPlaceViews(entryId: "{place}", ids: ["{placeView}"]) { __typename } }"#,
    ),
    (
        "removePlaceView",
        r#"mutation { removePlaceView(id: "{placeView}") }"#,
    ),
    (
        "acceptGeneratedImage",
        r#"mutation { acceptGeneratedImage(jobId: "{imageJob}") { __typename } }"#,
    ),
    // Spec 125: approving a request through a shared generator starts work
    // in the world; deciding against it (declining) does not, and is open.
    (
        "approveSharedRequest",
        r#"mutation { approveSharedRequest(sharedRequestId: "{sharedRequest}") { __typename } }"#,
    ),
    (
        "clearSceneBackground",
        r#"mutation { clearSceneBackground(sceneId: "{scene}") }"#,
    ),
    (
        "removeLoreImage",
        r#"mutation { removeLoreImage(loreImageId: "{loreImage}") }"#,
    ),
    (
        "setLoreEntryImagery",
        r#"mutation { setLoreEntryImagery(input: { loreEntryId: "{lore}" }) { __typename } }"#,
    ),
    (
        "createLoreKind",
        r#"mutation { createLoreKind(worldId: "{world}", name: "x", fields: []) { __typename } }"#,
    ),
    (
        "updateLoreKind",
        r#"mutation { updateLoreKind(id: "{loreKind}", name: "y") { __typename } }"#,
    ),
    (
        "deleteLoreKind",
        r#"mutation { deleteLoreKind(id: "{loreKind}") }"#,
    ),
    (
        "setLoreEntryKind",
        r#"mutation { setLoreEntryKind(input: { loreEntryId: "{lore}", kind: "location" }) { __typename } }"#,
    ),
    (
        "createSessionRecap",
        r#"mutation { createSessionRecap(worldId: "{world}", title: "x", body: "x") { __typename } }"#,
    ),
    (
        "updateSessionRecap",
        r#"mutation { updateSessionRecap(id: "{recap}", title: "y", body: "y") { __typename } }"#,
    ),
    (
        "deleteSessionRecap",
        r#"mutation { deleteSessionRecap(id: "{recap}") }"#,
    ),
    (
        // The pause is checked before the key is, so no secret is seeded.
        "revealLoreSecret",
        r#"mutation { revealLoreSecret(loreEntryId: "{lore}", secretKey: "x") { __typename } }"#,
    ),
    (
        // A player's own note, but on a world's entry: written while paused
        // it is a write to the world, as moving one's own token is.
        "setMyLoreNote",
        r#"mutation { setMyLoreNote(loreEntryId: "{lore}", body: "x") { __typename } }"#,
    ),
    (
        "setWorldCalendar",
        r#"mutation { setWorldCalendar(worldId: "{world}", input: { months: [{ name: "x", days: 1 }] }) { __typename } }"#,
    ),
    (
        "setLoreEntryDate",
        r#"mutation { setLoreEntryDate(loreEntryId: "{lore}", start: { year: 1 }) { __typename } }"#,
    ),
    (
        "setLoreMapPin",
        r#"mutation { setLoreMapPin(loreEntryId: "{lore}", x: 0.5, y: 0.5) { __typename } }"#,
    ),
    (
        // A pin is keyed by its entry, and the pause is checked before the
        // pin is looked for, so none is seeded.
        "removeLoreMapPin",
        r#"mutation { removeLoreMapPin(loreEntryId: "{lore}") }"#,
    ),
    (
        "addLoreAlias",
        r#"mutation { addLoreAlias(loreEntryId: "{lore}", alias: "x") { __typename } }"#,
    ),
    (
        "removeLoreAlias",
        r#"mutation { removeLoreAlias(aliasId: "{loreAlias}") }"#,
    ),
    (
        // The pause is checked beside the role check, before the mention is
        // looked for, so an entry naming itself reaches it.
        "linkLoreMention",
        r#"mutation { linkLoreMention(input: { sourceEntryId: "{lore}", targetEntryId: "{lore}", occurrence: 0 }) { __typename } }"#,
    ),
    // --- spec 113: lore that links itself -----------------------------------
    (
        "setLoreAutoLink",
        r#"mutation { setLoreAutoLink(worldId: "{world}", on: false) }"#,
    ),
    (
        // The pause is checked before the revision is compared or the
        // target looked for.
        "undoLoreAutoLink",
        r#"mutation { undoLoreAutoLink(loreEntryId: "{lore}", targetEntryId: "{lore}") { __typename } }"#,
    ),
    (
        "applyLoreLinkProposals",
        r#"mutation { applyLoreLinkProposals(worldId: "{world}", decisions: []) { __typename } }"#,
    ),
    (
        // The pause is checked before the type is resolved.
        "addLoreRelationship",
        r#"mutation { addLoreRelationship(input: { sourceEntryId: "{lore}", targetEntryId: "{loreOther}", type: "member_of" }) { __typename } }"#,
    ),
    (
        "updateLoreRelationship",
        r#"mutation { updateLoreRelationship(relationshipId: "{loreRelationship}", note: "x") { __typename } }"#,
    ),
    (
        "removeLoreRelationship",
        r#"mutation { removeLoreRelationship(relationshipId: "{loreRelationship}") }"#,
    ),
    (
        "createLoreRelationshipType",
        r#"mutation { createLoreRelationshipType(worldId: "{world}", forward: "sworn to", reverse: "holds the oath of", bothWays: false) { __typename } }"#,
    ),
    (
        "updateLoreRelationshipType",
        r#"mutation { updateLoreRelationshipType(typeId: "{loreRelationshipType}", forward: "y") { __typename } }"#,
    ),
    (
        "retireLoreRelationshipType",
        r#"mutation { retireLoreRelationshipType(typeId: "{loreRelationshipType}", retired: true) { __typename } }"#,
    ),
    (
        "moveLoreRelationships",
        r#"mutation { moveLoreRelationships(fromTypeId: "{loreRelationshipType}", toType: "ally_of") { __typename } }"#,
    ),
    (
        "deleteLoreRelationshipType",
        r#"mutation { deleteLoreRelationshipType(typeId: "{loreRelationshipType}") }"#,
    ),
    (
        "importLorePage",
        r#"mutation { importLorePage(input: { worldId: "{world}", source: "wiki", path: "/a", title: "A", content: "x" }) { __typename } }"#,
    ),
    (
        "importSessionRecap",
        r#"mutation { importSessionRecap(input: { worldId: "{world}", source: "wiki", path: "/s", title: "S", body: "x" }) { __typename } }"#,
    ),
    (
        "resolveImportedLoreLinks",
        r#"mutation { resolveImportedLoreLinks(worldId: "{world}", source: "wiki") { __typename } }"#,
    ),
];
