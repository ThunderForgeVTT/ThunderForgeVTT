use super::*;

fn at(days_ago: i64) -> DateTime<Utc> {
    Utc::now() - chrono::Duration::days(days_ago)
}

#[test]
fn a_connection_used_recently_is_live() {
    assert_eq!(liveness(None, at(89), Utc::now()), Ok(()));
}

#[test]
fn ninety_days_unused_ends_it() {
    assert_eq!(liveness(None, at(91), Utc::now()), Err(NotLive::Idle));
}

#[test]
fn a_revoked_connection_stays_revoked() {
    assert_eq!(
        liveness(Some(at(1)), at(0), Utc::now()),
        Err(NotLive::Revoked)
    );
}

#[test]
fn no_row_means_players_off_and_game_masters_on() {
    let defaults = WorldCapabilities::default();
    assert!(!defaults.players_connect);
    assert!(!defaults.players_write);
    assert!(defaults.game_masters_connect);
    assert!(!defaults.gm_character_write);
}

#[test]
fn players_cannot_write_where_they_cannot_connect() {
    let caps = WorldCapabilities::from_flags(false, true, true, false);
    assert!(!caps.players_write);
    let caps = WorldCapabilities::from_flags(true, true, true, false);
    assert!(caps.players_write);
}

#[test]
fn perspectives_round_trip() {
    for p in [Perspective::GameMaster, Perspective::Character] {
        assert_eq!(Perspective::parse(p.as_str()), Some(p));
    }
    assert_eq!(Perspective::parse("owner"), None);
}

#[test]
fn the_cache_serves_for_five_seconds_and_no_longer() {
    let cache = TtlCache::new(CACHE_FOR);
    let start = Instant::now();
    cache.put("world", 1, start);
    assert_eq!(cache.get(&"world", start + Duration::from_secs(4)), Some(1));
    assert_eq!(cache.get(&"world", start + Duration::from_secs(5)), None);
}

#[test]
fn forgetting_takes_effect_at_once() {
    let cache = TtlCache::new(CACHE_FOR);
    let now = Instant::now();
    cache.put(7, "grant", now);
    cache.forget(&7);
    assert_eq!(cache.get(&7, now), None);
}

#[test]
fn a_grant_finds_its_worlds() {
    let world = Uuid::new_v4();
    let grant = McpGrant {
        connection_id: Uuid::new_v4(),
        user_id: Uuid::new_v4(),
        client_name: "Claude".into(),
        scopes: BTreeSet::from(["world:read".to_owned()]),
        worlds: vec![WorldGrant {
            world_id: world,
            perspective: Perspective::GameMaster,
            actor_id: None,
        }],
    };
    assert!(grant.world(world).is_some());
    assert!(grant.world(Uuid::new_v4()).is_none());
}
