//! Starting only with a site to serve, and stopping without cutting a visitor
//! off (research R10).

use std::fmt;
use std::future::{Future, IntoFuture as _};
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Router;
use axum::serve::{Listener, ListenerExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

use crate::site::HOMEPAGE;

/// How long running requests may take to finish. Kubernetes waits 30 seconds
/// before it ends the process itself.
pub const FINISH_WITHIN: Duration = Duration::from_secs(25);

/// The folder has no homepage in it.
#[derive(Debug, PartialEq, Eq)]
pub struct NoHomepage(PathBuf);

impl fmt::Display for NoHomepage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "there is no homepage at {}", self.0.display())
    }
}

impl std::error::Error for NoHomepage {}

/// Checked before listening: a server with nothing to serve must fail its
/// rollout, not answer 404 to everyone.
///
/// # Errors
///
/// [`NoHomepage`], with the file that is missing.
pub fn check_site(folder: &Path) -> Result<(), NoHomepage> {
    let homepage = folder.join(HOMEPAGE);
    if homepage.is_file() {
        Ok(())
    } else {
        Err(NoHomepage(homepage))
    }
}

/// Listens on `address`. Every connection sends what it has at once: a small
/// file is two writes, headers then body, and the system would otherwise hold
/// the second until the browser acknowledges the first, 40 ms later.
///
/// # Errors
///
/// What the system says when the address cannot be used, and which one it is.
pub async fn listen(
    address: SocketAddr,
) -> io::Result<impl Listener<Io = TcpStream, Addr = SocketAddr>> {
    let listener = TcpListener::bind(address)
        .await
        .map_err(|error| io::Error::new(error.kind(), format!("{address}: {error}")))?;
    Ok(listener.tap_io(|connection| {
        if let Err(error) = connection.set_nodelay(true) {
            tracing::debug!(%error, "a connection may be slower than it should be");
        }
    }))
}

/// Serves until `stop`. Then it accepts nothing more, and returns when what is
/// running has finished or `finish_within` has passed, whichever is first.
///
/// # Errors
///
/// What `axum::serve` reports.
pub async fn serve<L>(
    listener: L,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
    finish_within: Duration,
) -> io::Result<()>
where
    L: Listener,
    L::Addr: fmt::Debug,
{
    let (stopping, stopped) = oneshot::channel();
    let server = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            stop.await;
            let _ = stopping.send(());
        })
        .into_future();
    let bound = async {
        if stopped.await.is_err() {
            // The server ended without being asked to; its own result says why.
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(finish_within).await;
    };
    tokio::select! {
        result = server => result,
        () = bound => {
            tracing::warn!("some requests did not finish in time; stopping without them");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use axum::routing::get;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream, duplex};
    use tokio::sync::{Notify, mpsc};
    use tokio::time::Instant;

    /// Connections in memory: with no real socket in play, the paused clock
    /// moves only when every task waits for it.
    struct InMemory(mpsc::Receiver<DuplexStream>);

    impl Listener for InMemory {
        type Io = DuplexStream;
        type Addr = ();

        async fn accept(&mut self) -> (DuplexStream, ()) {
            match self.0.recv().await {
                Some(io) => (io, ()),
                None => std::future::pending().await,
            }
        }

        fn local_addr(&self) -> io::Result<()> {
            Ok(())
        }
    }

    async fn ask(connect: &mpsc::Sender<DuplexStream>) -> DuplexStream {
        let (mut client, server) = duplex(4096);
        connect.send(server).await.unwrap();
        client
            .write_all(b"GET / HTTP/1.1\r\nhost: test\r\n\r\n")
            .await
            .unwrap();
        client
    }

    #[tokio::test(start_paused = true)]
    async fn a_running_request_finishes_and_the_server_waits_no_longer() {
        let (connect, connections) = mpsc::channel(1);
        let (started, stop) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (tell, stopped) = (started.clone(), stop.clone());
        let app = Router::new().route(
            "/",
            get(async move || {
                tell.notify_one();
                tokio::time::sleep(Duration::from_secs(10)).await;
                "finished"
            }),
        );
        let server = tokio::spawn(serve(
            InMemory(connections),
            app,
            async move { stopped.notified().await },
            FINISH_WITHIN,
        ));
        let mut client = ask(&connect).await;
        started.notified().await;
        let asked_to_stop = Instant::now();
        stop.notify_one();

        let mut answer = String::new();
        client.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(answer.ends_with("finished"), "{answer}");
        server.await.unwrap().unwrap();
        assert_eq!(asked_to_stop.elapsed().as_secs(), 10);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stuck_request_is_dropped_at_the_bound() {
        let (connect, connections) = mpsc::channel(1);
        let (started, stop) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (tell, stopped) = (started.clone(), stop.clone());
        let app = Router::new().route(
            "/",
            get(async move || {
                tell.notify_one();
                std::future::pending::<()>().await;
            }),
        );
        let server = tokio::spawn(serve(
            InMemory(connections),
            app,
            async move { stopped.notified().await },
            FINISH_WITHIN,
        ));
        let _client = ask(&connect).await;
        started.notified().await;
        let asked_to_stop = Instant::now();
        stop.notify_one();

        server.await.unwrap().unwrap();
        assert_eq!(asked_to_stop.elapsed(), FINISH_WITHIN);
    }

    #[tokio::test]
    async fn a_connection_never_holds_back_a_small_answer() {
        let mut listener = listen(([127, 0, 0, 1], 0).into()).await.unwrap();
        let address = listener.local_addr().unwrap();
        let (_client, (connection, _)) =
            tokio::join!(TcpStream::connect(address), listener.accept());
        assert!(connection.nodelay().unwrap());
    }

    #[tokio::test]
    async fn an_address_in_use_is_named() {
        let taken = listen(([127, 0, 0, 1], 0).into()).await.unwrap();
        let address = taken.local_addr().unwrap();
        let Err(error) = listen(address).await else {
            panic!("listened twice on {address}");
        };
        assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
        assert!(error.to_string().contains(&address.to_string()), "{error}");
    }

    #[test]
    fn a_folder_without_a_homepage_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let error = check_site(folder.path()).unwrap_err();
        assert!(error.to_string().contains("index.html"));

        std::fs::write(folder.path().join("index.html"), "home").unwrap();
        assert_eq!(check_site(folder.path()), Ok(()));
    }
}
