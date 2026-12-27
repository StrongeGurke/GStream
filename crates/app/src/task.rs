//! Bridge between async work and the immediate-mode UI.

use std::future::Future;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::Context;
use gstream_api::Error;

/// Spawns futures and repaints once they finish.
#[derive(Clone)]
pub struct Rt {
    rt: Arc<tokio::runtime::Runtime>,
    pub ctx: Context,
}

impl Rt {
    pub fn new(ctx: Context) -> std::io::Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .thread_keep_alive(std::time::Duration::from_secs(5))
            .thread_name("gstream-worker")
            .enable_all()
            .build()?;
        Ok(Self {
            rt: Arc::new(rt),
            ctx,
        })
    }

    pub fn load<T: Send + 'static>(
        &self,
        f: impl Future<Output = Result<T, Error>> + Send + 'static,
    ) -> Load<T> {
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let _ = tx.send(f.await);
            ctx.request_repaint();
        });
        Load::Pending(rx, None)
    }

    /// Like `load`, for reading only: dropping the result closes the connection, so nobody waits
    /// for answers that aren't needed any more.
    pub fn fetch<T: Send + 'static>(
        &self,
        f: impl Future<Output = Result<T, Error>> + Send + 'static,
    ) -> Load<T> {
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        let task = self.rt.spawn(async move {
            let _ = tx.send(f.await);
            ctx.request_repaint();
        });
        Load::Pending(rx, Some(Cancel(task.abort_handle())))
    }

    pub fn spawn(&self, f: impl Future<Output = ()> + Send + 'static) {
        self.rt.spawn(f);
    }

    /// For code that needs to be inside of the runtime.
    pub fn enter(&self) -> tokio::runtime::EnterGuard<'_> {
        self.rt.enter()
    }

    /// Only for things that never wait for anybody.
    pub fn block<T>(&self, f: impl Future<Output = T>) -> T {
        self.rt.block_on(f)
    }

    /// Waits for a short task, used for the last report before exiting.
    pub fn finish<T>(&self, f: impl Future<Output = T>) -> Option<T> {
        self.rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(2), f)
                .await
                .ok()
        })
    }
}

/// Ends a task when dropped.
pub struct Cancel(tokio::task::AbortHandle);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Result of a request that may still be running.
#[derive(Default)]
pub enum Load<T> {
    #[default]
    Idle,
    Pending(
        Receiver<Result<T, Error>>,
        #[allow(dead_code, reason = "only its drop matters")] Option<Cancel>,
    ),
    Ready(T),
    Failed(Error),
}

impl<T> Load<T> {
    /// Call once per frame. Returns true in the frame the result arrives.
    pub fn poll(&mut self) -> bool {
        let Self::Pending(rx, _) = self else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(v)) => *self = Self::Ready(v),
            Ok(Err(e)) => *self = Self::Failed(e),
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                *self = Self::Failed(Error::Unreachable)
            }
        }
        true
    }

    pub fn ready(&self) -> Option<&T> {
        if let Self::Ready(v) = self {
            Some(v)
        } else {
            None
        }
    }

    pub fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Pending(..))
    }

    /// Takes the outcome once finished and goes back to idle.
    pub fn take(&mut self) -> Option<Result<T, Error>> {
        self.poll();
        if matches!(self, Self::Idle | Self::Pending(..)) {
            return None;
        }
        match std::mem::take(self) {
            Self::Ready(v) => Some(Ok(v)),
            Self::Failed(e) => Some(Err(e)),
            _ => None,
        }
    }
}
