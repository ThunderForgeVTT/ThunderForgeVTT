//! Spec 127: what happens to one socket stays with that socket.
//!
//! These serve sockets over channels through `websocket::serve`, the
//! function the axum handler hands an upgraded socket to, against the small
//! resilience test schema (a subscription that panics, one that ticks).

use std::time::Duration;

use async_graphql::Executor;
use axum::extract::ws::Message;
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;

use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::subscription_metrics::sockets_open_on_this_thread;
use crate::resilience::panic::{Surface, install_hook, panic_count};
use crate::resilience::refusal::{RefusalReason, refusal_count};
use crate::resilience::test_schema::schema;

/// One served socket: the client's half, and the task serving it.
struct Socket {
    to_server: mpsc::UnboundedSender<Result<Message, axum::Error>>,
    from_server: mpsc::UnboundedReceiver<Message>,
    served: tokio::task::JoinHandle<()>,
}

impl Socket {
    fn send(&self, message: serde_json::Value) {
        let _ = self
            .to_server
            .send(Ok(Message::Text(message.to_string().into())));
    }

    fn send_raw(&self, message: Message) {
        let _ = self.to_server.send(Ok(message));
    }

    async fn until(&mut self, want: impl Fn(&Message) -> bool) -> Message {
        let read = async {
            while let Some(message) = self.from_server.recv().await {
                if want(&message) {
                    return message;
                }
            }
            panic!("the socket ended before the expected message");
        };
        tokio::time::timeout(Duration::from_secs(5), read)
            .await
            .expect("the expected message arrives")
    }

    async fn init(&mut self) {
        self.send(serde_json::json!({ "type": "connection_init" }));
        self.until(text_containing("connection_ack")).await;
    }

    fn subscribe(&self, id: &str, query: &str) {
        self.send(serde_json::json!({
            "id": id,
            "type": "subscribe",
            "payload": { "query": query },
        }));
    }
}

fn text_containing(needle: &'static str) -> impl Fn(&Message) -> bool {
    move |message| matches!(message, Message::Text(text) if text.as_str().contains(needle))
}

fn next_for(id: &'static str) -> impl Fn(&Message) -> bool {
    move |message| {
        matches!(message, Message::Text(text)
            if text.as_str().contains("\"next\"") && text.as_str().contains(&format!("\"id\":\"{id}\"")))
    }
}

async fn graphql_transport_ws() -> async_graphql_axum::GraphQLProtocol {
    use axum::extract::FromRequestParts as _;
    let (mut parts, ()) = axum::http::Request::builder()
        .header("sec-websocket-protocol", "graphql-transport-ws")
        .body(())
        .expect("request")
        .into_parts();
    async_graphql_axum::GraphQLProtocol::from_request_parts(&mut parts, &())
        .await
        .expect("graphql-transport-ws")
}

fn caller() -> AuthenticatedUser {
    AuthenticatedUser {
        user_id: uuid::Uuid::now_v7(),
        session_id: uuid::Uuid::now_v7(),
        expires_at: chrono::Utc::now().naive_utc() + chrono::Duration::hours(1),
        is_admin: false,
        role: "user".into(),
        disabled: false,
    }
}

/// Serve one socket on this thread's runtime.
async fn serve<E: Executor>(executor: E) -> Socket {
    serve_with(executor, crate::resilience::shutdown::ShutdownToken::new()).await
}

/// Serve one socket that closes when `shutdown` is cancelled.
async fn serve_with<E: Executor>(
    executor: E,
    shutdown: crate::resilience::shutdown::ShutdownToken,
) -> Socket {
    let (to_server, server_reads) = mpsc::unbounded_channel();
    let (server_writes, from_server) = mpsc::unbounded_channel::<Message>();
    let sink = futures_util::sink::unfold(server_writes, |tx, message: Message| async move {
        tx.send(message).map_err(|_| "the client is gone")?;
        Ok::<_, &'static str>(tx)
    });
    let protocol = graphql_transport_ws().await;
    let served = tokio::spawn(crate::graphql::websocket::serve(
        Box::pin(sink),
        UnboundedReceiverStream::new(server_reads),
        executor,
        protocol,
        caller(),
        Duration::from_secs(30),
        shutdown,
    ));
    Socket {
        to_server,
        from_server,
        served,
    }
}

/// T012: a subscription that panics closes its own socket; another socket
/// keeps receiving, and the panic is counted as `websocket`.
#[tokio::test]
async fn a_panicking_subscription_ends_only_its_own_socket() {
    let _lock = crate::resilience::COUNTER_TEST_LOCK.lock().await;
    install_hook();
    let schema = schema();
    let baseline = sockets_open_on_this_thread();

    let mut a = serve(schema.clone()).await;
    let mut b = serve(schema.clone()).await;
    a.init().await;
    b.init().await;
    b.subscribe("t", "subscription { ticks }");
    b.until(next_for("t")).await;
    assert_eq!(sockets_open_on_this_thread(), baseline + 2);

    let before = panic_count(Surface::Websocket);
    a.subscribe("x", "subscription { boom }");
    // 1013, which graphql-ws retries; 1011 it treats as fatal, and the page
    // would stop reconnecting.
    let closed = a.until(|m| matches!(m, Message::Close(_))).await;
    let Message::Close(Some(frame)) = closed else {
        panic!("closed with a reason");
    };
    assert_eq!(frame.code, 1013, "try again later");
    let served = tokio::time::timeout(Duration::from_secs(5), &mut a.served)
        .await
        .expect("socket A's task ends");
    assert!(
        served.is_ok(),
        "the panic was contained, not unwound out of the task"
    );
    assert_eq!(panic_count(Surface::Websocket), before + 1);

    // B still receives, after A's panic.
    b.until(next_for("t")).await;
    b.until(next_for("t")).await;
    assert_eq!(sockets_open_on_this_thread(), baseline + 1);
    let _ = &b.send_raw(Message::Close(None));
}

/// T031: a frame over the message budget closes that socket with 1009;
/// another socket keeps receiving.
#[tokio::test]
async fn an_oversized_frame_closes_only_its_own_socket_with_1009() {
    let _lock = crate::resilience::COUNTER_TEST_LOCK.lock().await;
    let schema = crate::resilience::test_schema::budgeted();
    let mut a = serve(schema.clone()).await;
    let mut b = serve(schema.clone()).await;
    a.init().await;
    b.init().await;
    b.subscribe("t", "subscription { ticks }");
    b.until(next_for("t")).await;

    let before = refusal_count(RefusalReason::WsMessage);
    a.send_raw(Message::Text("x".repeat(2 * 1024 * 1024).into()));
    let closed = a.until(|m| matches!(m, Message::Close(_))).await;
    let Message::Close(Some(frame)) = closed else {
        panic!("closed with a reason");
    };
    assert_eq!(frame.code, 1009, "message too big");
    assert_eq!(refusal_count(RefusalReason::WsMessage), before + 1);
    b.until(next_for("t")).await;
    b.until(next_for("t")).await;
}

/// T031: the 65th subscription on one socket is refused with the budget
/// named; the socket stays open, and completing one frees a slot.
#[tokio::test]
async fn the_sixty_fifth_subscription_is_refused_and_the_socket_stays_open() {
    let schema = crate::resilience::test_schema::budgeted();
    let mut s = serve(schema).await;
    s.init().await;
    for i in 0..64 {
        s.subscribe(&format!("s{i}"), "subscription { forever }");
    }
    s.subscribe("over", "subscription { forever }");
    let refused = s
        .until(|m| matches!(m, Message::Text(t) if t.as_str().contains("\"over\"")))
        .await;
    let Message::Text(text) = refused else {
        unreachable!()
    };
    assert!(
        text.as_str().contains("BUDGET_EXCEEDED"),
        "{}",
        text.as_str()
    );
    assert!(text.as_str().contains("subscriptions"), "{}", text.as_str());

    s.send(serde_json::json!({ "id": "s0", "type": "complete" }));
    // Give the server a moment to drop the completed stream.
    tokio::time::sleep(Duration::from_millis(50)).await;
    s.subscribe("again", "subscription { ticks }");
    s.until(next_for("again")).await;
    assert!(!s.served.is_finished(), "the socket is still open");
}

/// T063: on shutdown every socket is told 1012 "server restarting", and
/// the open-socket count drains to where it started.
#[tokio::test]
async fn shutdown_closes_every_socket_with_1012() {
    let _lock = crate::resilience::COUNTER_TEST_LOCK.lock().await;
    let schema = schema();
    let baseline = sockets_open_on_this_thread();
    let token = crate::resilience::shutdown::ShutdownToken::new();
    let mut sockets = Vec::new();
    for i in 0..3 {
        let mut s = serve_with(schema.clone(), token.clone()).await;
        s.init().await;
        let id = format!("t{i}");
        s.subscribe(&id, "subscription { ticks }");
        s.until(text_containing("\"next\"")).await;
        sockets.push(s);
    }
    assert_eq!(sockets_open_on_this_thread(), baseline + 3);

    token.cancel();
    for s in &mut sockets {
        let closed = s.until(|m| matches!(m, Message::Close(_))).await;
        let Message::Close(Some(frame)) = closed else {
            panic!("closed with a reason");
        };
        assert_eq!(frame.code, 1012);
        assert_eq!(frame.reason.as_str(), "server restarting");
    }
    let drained = async {
        while sockets_open_on_this_thread() != baseline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(1), drained)
        .await
        .expect("every socket is uncounted within a second");
}
