//! Serving one GraphQL WebSocket: the connection behind `/api/ws`.
//!
//! The axum handler upgrades the request and hands the socket here. This is
//! where a connection is counted, given its caller, and given an idle timeout.

use std::time::Duration;

use async_graphql::{Data, Executor};
use async_graphql_axum::{GraphQLProtocol, GraphQLWebSocket};
use axum::extract::ws::{CloseFrame, Message};

use crate::auth_middleware::AuthenticatedUser;
use crate::graphql::subscription_metrics::OpenSocket;
use crate::resilience::budgets::{Budget, SubscriptionCount};
use crate::resilience::panic::{Contained, Surface};
use crate::resilience::refusal::{Refusal, RefusalReason};
use crate::resilience::shutdown::ShutdownToken;

/// How long a socket may send nothing before the server closes it.
///
/// A client that vanishes without closing (a laptop lid shut, a network that
/// drops without a FIN) leaves a socket the server cannot tell from a quiet
/// one. Nothing is written to a quiet world, so no write fails, and the socket
/// and every subscription on it would otherwise stay open indefinitely.
///
/// Any client message resets the clock, and the web client pings every 15 s
/// (`graphql-ws`'s `keepAlive`), so a minute is four missed pings: a slow or
/// dropped ping never costs a healthy table its connection. The close is
/// `graphql-ws`'s own 3008 "timeout", which its client retries, and a
/// reconnect replays what was missed through the catch-up query.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// Spec 127 US3: the largest message (and frame) a socket may send. Over it,
/// that socket closes with 1009 "message too big"; no other is touched.
pub const WS_MESSAGE_BYTES: usize = 1024 * 1024;

/// The upgrade with the message and frame caps set, so the protocol layer
/// never buffers more than [`WS_MESSAGE_BYTES`] for one message.
pub fn capped(upgrade: axum::extract::ws::WebSocketUpgrade) -> axum::extract::ws::WebSocketUpgrade {
    upgrade
        .max_message_size(WS_MESSAGE_BYTES)
        .max_frame_size(WS_MESSAGE_BYTES)
}

/// Serve one upgraded axum socket with `IDLE_TIMEOUT`: what the handler calls.
pub async fn serve_upgraded<E: Executor>(
    socket: axum::extract::ws::WebSocket,
    executor: E,
    protocol: GraphQLProtocol,
    caller: AuthenticatedUser,
) {
    use futures_util::StreamExt as _;
    let (sink, stream) = socket.split();
    serve(
        sink,
        stream,
        executor,
        protocol,
        caller,
        IDLE_TIMEOUT,
        crate::resilience::shutdown::ShutdownToken::global().clone(),
    )
    .await;
}

fn too_big(item: &Result<Message, axum::Error>) -> bool {
    match item {
        Ok(Message::Text(text)) => text.len() > WS_MESSAGE_BYTES,
        Ok(Message::Binary(bytes)) => bytes.len() > WS_MESSAGE_BYTES,
        Ok(_) => false,
        // The protocol layer refused it first (`capped`): the same refusal.
        Err(e) => {
            let text = e.to_string();
            text.contains("Space limit exceeded")
                || text.contains("too long")
                || text.contains("too big")
        }
    }
}

/// How a served socket ended, beyond the client going.
enum Ended {
    Normally,
    TooBig,
    Panicked,
    ShuttingDown,
}

/// Serve one socket until it closes, times out, or its client goes.
///
/// Takes the socket as its two halves so a test can serve one over channels.
///
/// Spec 127: a panic while serving it (a resolver, a subscription stream)
/// ends this socket alone with 1013 "try again later" (not 1011: graphql-ws
/// treats 1011 as fatal and the page would stop retrying, losing live sync
/// until a reload), counted once as `websocket`; a message
/// over [`WS_MESSAGE_BYTES`] ends it with 1009, counted as `ws_message`;
/// the caller's subscriptions are capped by the budgets extension through
/// the counter put in the connection's data here. When `shutdown` is
/// cancelled the socket closes with 1012 "server restarting", which the web
/// client retries, catching up on what it missed.
pub async fn serve<Si, St, E>(
    mut sink: Si,
    stream: St,
    executor: E,
    protocol: GraphQLProtocol,
    caller: AuthenticatedUser,
    idle_timeout: Duration,
    shutdown: ShutdownToken,
) where
    Si: futures_util::Sink<Message> + Unpin,
    St: futures_util::Stream<Item = Result<Message, axum::Error>> + Unpin,
    E: Executor,
{
    use futures_util::{SinkExt as _, StreamExt as _};

    // Counted, never logged per connection: a reconnect storm is hundreds of
    // these in a second, and the point of the number is to say how many
    // sockets are attached *now*. A guard rather than an add and a subtract
    // around `serve`, so a connection task that panics is still uncounted.
    let _open = OpenSocket::begin();

    // The protocol writes through a channel so this function keeps the real
    // sink, and can close the socket itself with the right code.
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Message>(64);
    let out = Box::pin(futures_util::sink::unfold(
        out_tx,
        |tx, message: Message| async move {
            tx.send(message).await.map_err(|_| "the socket is gone")?;
            Ok::<_, &'static str>(tx)
        },
    ));

    let (over_tx, over_rx) = tokio::sync::oneshot::channel::<()>();
    let mut over_tx = Some(over_tx);
    let stream = stream.take_while(move |item| {
        let refuse = too_big(item);
        if refuse && let Some(tx) = over_tx.take() {
            let _ = tx.send(());
        }
        std::future::ready(!refuse)
    });

    let served = async move {
        let protocol_loop =
            GraphQLWebSocket::new_with_pair(out, Box::pin(stream), executor, protocol)
                .on_connection_init(move |_value| async move {
                    let mut data = Data::default();
                    data.insert(caller);
                    data.insert(Budget::signed_in());
                    data.insert(SubscriptionCount::default());
                    Ok(data)
                })
                .keepalive_timeout(idle_timeout)
                .serve();
        tokio::select! {
            served = Contained::new(Surface::Websocket, protocol_loop) => served.map(|()| false),
            () = shutdown.cancelled() => Ok(true),
        }
    };
    let forward = async {
        while let Some(message) = out_rx.recv().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
    };
    let (result, ()) = tokio::join!(served, forward);

    let ended = if result.is_err() {
        Ended::Panicked
    } else if matches!(result, Ok(true)) {
        Ended::ShuttingDown
    } else if over_rx.await.is_ok() {
        Ended::TooBig
    } else {
        Ended::Normally
    };
    let close = match ended {
        Ended::Normally => None,
        Ended::TooBig => {
            Refusal::new(RefusalReason::WsMessage, WS_MESSAGE_BYTES as u64).count();
            Some((1009, "message too big"))
        }
        Ended::Panicked => Some((1013, "internal error; try again")),
        Ended::ShuttingDown => Some((1012, "server restarting")),
    };
    if let Some((code, reason)) = close {
        let _ = sink
            .send(Message::Close(Some(CloseFrame {
                code,
                reason: reason.into(),
            })))
            .await;
    }
}
