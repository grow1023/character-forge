//! Stop on stdin close or on a stop signal (review M3). The wrapper around stdin tells main
//! when the client closed it; main then gives in-flight calls a short grace and returns. The
//! runtime then drops every in-flight call: the critic guard stops the critic group and
//! removes its work folder, and the snapshot of that call stays as "interrupted".
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::Notify;

/// Time that in-flight calls get after stdin closed or a stop signal came.
pub const GRACE: Duration = Duration::from_secs(2);

pub struct EofWatch<R> {
    inner: R,
    eof: Arc<Notify>,
}

impl<R> EofWatch<R> {
    pub fn new(inner: R, eof: Arc<Notify>) -> Self {
        Self { inner, eof }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for EofWatch<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let wants = buf.remaining() > 0;
        let res = Pin::new(&mut self.inner).poll_read(cx, buf);
        match &res {
            Poll::Ready(Ok(())) if wants && buf.filled().len() == before => self.eof.notify_one(),
            Poll::Ready(Err(_)) => self.eof.notify_one(),
            _ => {}
        }
        res
    }
}

/// Resolves on SIGTERM or SIGINT. If the handlers cannot be installed, it never resolves.
pub async fn stop_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) {
        (Ok(mut term), Ok(mut int)) => {
            tokio::select! {
                _ = term.recv() => {}
                _ = int.recv() => {}
            }
        }
        _ => std::future::pending::<()>().await,
    }
}
