//! Spec 105 T041: a world link's card.

use super::*;
use crate::test_support::*;

const PAGE: &str = r#"<!doctype html>
<html><head>
    <meta name="description" content="ThunderForge, a tabletop" />
    <meta property="og:type" content="website" />
    <meta property="og:title" content="ThunderForge" />
    <meta property="og:description" content="ThunderForge, a tabletop" />
    <meta property="og:image" content="/social-card.png" />
    <meta property="og:image:width" content="1200" />
    <meta property="og:image:height" content="630" />
    <meta name="twitter:title" content="ThunderForge" />
    <meta name="twitter:description" content="ThunderForge, a tabletop" />
    <meta name="twitter:image" content="/social-card.png" />
    <title>ThunderForge</title>
</head><body></body></html>"#;

fn set(conn: &mut PgConnection, world_id: Uuid, name: &str, description: &str, previews: bool) {
    use crate::schema::worlds;
    diesel::update(worlds::table.find(world_id))
        .set((
            worlds::name.eq(name),
            worlds::description.eq(Some(description)),
            worlds::link_previews.eq(previews),
        ))
        .execute(conn)
        .expect("update world");
}

fn add_image(conn: &mut PgConnection, world_id: Uuid, by: Uuid, role: &str) -> Uuid {
    use crate::schema::world_images;
    let id = Uuid::now_v7();
    diesel::insert_into(world_images::table)
        .values((
            world_images::id.eq(id),
            world_images::world_id.eq(world_id),
            world_images::role.eq(role),
            world_images::uploaded_by.eq(by),
            world_images::content_type.eq("image/png"),
            world_images::byte_size.eq(10_i64),
            world_images::width.eq(1600),
            world_images::height.eq(400),
        ))
        .execute(conn)
        .expect("insert image");
    id
}

#[test]
fn previews_off_or_an_unknown_world_give_no_card() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let gm = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, gm);
    set(&mut conn, world_id, "Ravenhold", "A cold keep", false);
    add_image(&mut conn, world_id, gm, "header");

    assert_eq!(card_for(&mut conn, world_id).expect("query"), None);
    assert_eq!(card_for(&mut conn, Uuid::now_v7()).expect("query"), None);
}

#[test]
fn previews_on_give_the_name_description_and_header() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let gm = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, gm);
    let long = format!("A cold   keep\non the {}", "north ".repeat(60));
    set(&mut conn, world_id, "Ravenhold", &long, true);
    add_image(&mut conn, world_id, gm, "icon");
    let header = add_image(&mut conn, world_id, gm, "header");
    add_image(&mut conn, world_id, gm, "map");

    let card = card_for(&mut conn, world_id).expect("query").expect("card");
    assert_eq!(card.title, "Ravenhold");
    assert_eq!(card.description.chars().count(), DESCRIPTION_CHARS);
    assert!(card.description.starts_with("A cold keep on the north"));
    assert_eq!(
        card.image,
        Some((format!("/api/world-assets/{header}"), 1600, 400))
    );
}

#[test]
fn the_card_falls_back_to_the_icon() {
    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let gm = insert_test_user(&mut conn);
    let world_id = insert_test_world(&mut conn, gm);
    set(&mut conn, world_id, "Ravenhold", "", true);
    let icon = add_image(&mut conn, world_id, gm, "icon");

    let card = card_for(&mut conn, world_id).expect("query").expect("card");
    assert_eq!(
        card.image.map(|(path, ..)| path),
        Some(format!("/api/world-assets/{icon}"))
    );
}

#[test]
fn the_tags_carry_the_card_and_a_script_in_the_name_comes_out_escaped() {
    let card = WorldCard {
        title: "<script>alert(1)</script> & \"Co\"".into(),
        description: "The keep's story".into(),
        image: Some(("/world-assets/abc".into(), 1600, 400)),
    };
    let page = with_card(PAGE, &card, "https://play.example.org");

    assert!(!page.contains("<script>alert"));
    let escaped = "&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;Co&quot;";
    assert!(page.contains(&format!(
        r#"<meta property="og:title" content="{escaped}" />"#
    )));
    assert!(page.contains(&format!(
        r#"<meta name="twitter:title" content="{escaped}" />"#
    )));
    assert!(page.contains(&format!("<title>{escaped}</title>")));
    assert!(page.contains(r#"<meta property="og:description" content="The keep&#39;s story" />"#));
    assert!(page.contains(r#"<meta name="description" content="The keep&#39;s story" />"#));
    assert!(page.contains(
        r#"<meta property="og:image" content="https://play.example.org/world-assets/abc" />"#
    ));
    assert!(page.contains(r#"<meta property="og:image:width" content="1600" />"#));
    assert!(page.contains(r#"<meta property="og:image:height" content="400" />"#));
    // The page is otherwise untouched.
    assert!(page.contains(r#"<meta property="og:type" content="website" />"#));
}

#[test]
fn without_an_image_the_generic_picture_stays() {
    let card = WorldCard {
        title: "Ravenhold".into(),
        description: String::new(),
        image: None,
    };
    let page = with_card(PAGE, &card, "https://x");
    assert!(page.contains(r#"<meta property="og:image" content="/social-card.png" />"#));
}

/// The route itself: previews off and an unknown world are the plain page
/// byte for byte, previews on carry the card, and every answer says noindex.
#[tokio::test]
async fn the_route_serves_the_card_only_when_on_and_noindex_always() {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    let state = test_app_state();
    let mut conn = state.db_pool.get().expect("connection");
    let gm = insert_test_user(&mut conn);
    let off = insert_test_world(&mut conn, gm);
    set(
        &mut conn,
        off,
        "Quiet Keep",
        "Nobody should see this",
        false,
    );
    let on = insert_test_world(&mut conn, gm);
    set(&mut conn, on, "Ravenhold", "A cold keep", true);
    let header = add_image(&mut conn, on, gm, "header");
    drop(conn);

    let dir = tempfile::tempdir().expect("tempdir");
    let index = dir.path().join("index.html");
    std::fs::write(&index, PAGE).expect("write index");
    let app = router_for_index(index).with_state(state);

    let get = |path: String| {
        let app = app.clone();
        async move {
            let response = app
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header("host", "play.example.org")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .expect("router answers");
            let robots = response
                .headers()
                .get("x-robots-tag")
                .map(|v| v.to_str().unwrap().to_string());
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (robots, String::from_utf8(body.to_vec()).unwrap())
        }
    };

    for path in [
        format!("/world/{off}"),
        format!("/world/{off}/lore"),
        format!("/world/{}", Uuid::now_v7()),
        "/world/not-a-world".to_string(),
    ] {
        let (robots, body) = get(path.clone()).await;
        assert_eq!(robots.as_deref(), Some("noindex, nofollow"), "{path}");
        assert_eq!(body, PAGE, "{path} is the plain page");
    }

    let (robots, body) = get(format!("/world/{on}/lore/some-entry/view")).await;
    assert_eq!(robots.as_deref(), Some("noindex, nofollow"));
    assert!(body.contains(r#"<meta property="og:title" content="Ravenhold" />"#));
    // Absolute, on this host or the configured public URL.
    let image = body
        .split(r#"<meta property="og:image" content=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("og:image");
    assert!(image.starts_with("http"), "{image}");
    assert!(
        image.ends_with(&format!("/api/world-assets/{header}")),
        "{image}"
    );
    assert!(!body.contains("Quiet Keep"));
}
