//! Tor for GStream alone. Arti, the Tor project's own client in Rust, runs inside of the app;
//! Windows and other programs keep their connections.
//!
//! `Tor` decides the network route of the whole app (`gstream_api::net`). It is closed from the
//! first moment, opens once a request really came out of the Tor network, and closes again as
//! soon as that stops working. Only `Tor::off` leads back to direct connections.

mod gateway;

use std::io;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arti_client::config::{BoolOrAuto, TorClientConfigBuilder};
use arti_client::status::BlockageKind;
use arti_client::{BootstrapBehavior, ErrorKind, HasKind, StreamPrefs, TorClient};
use futures_util::StreamExt;
use gstream_api::net::{self, Proxy, Route};
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use tokio::time::{Instant, timeout};
use tor_rtcompat::PreferredRuntime;

pub use gateway::{Dialer, Dialing, Gateway, Stream, random};

/// Lets every connection fail, to see what happens then. Only exists in development builds.
#[cfg(debug_assertions)]
pub static OUTAGE: AtomicBool = AtomicBool::new(false);

fn outage() -> bool {
    #[cfg(debug_assertions)]
    return OUTAGE.load(Ordering::Relaxed);
    #[cfg(not(debug_assertions))]
    false
}

type Arti = TorClient<PreferredRuntime>;

/// Why there is no connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Offline,
    /// The network lets connections through, but not those to Tor.
    Filtered,
    /// The PC's clock is wrong.
    Clock,
    /// Tor runs, but nothing comes out at the other end.
    NoExit,
    /// Another GStream uses the same Tor data, or it can't be written.
    Storage,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Status {
    /// The app's network is direct.
    #[default]
    Off,
    /// Building up the connection, from 0 to 1.
    Connecting(f32),
    /// Asking the Tor project where a request comes out.
    Checking,
    /// Requests come out at this address of the Tor network.
    Connected(IpAddr),
    /// Not working at the moment, and blocked for that reason. It keeps trying.
    Blocked(Trouble),
    /// Blocked for too long, and the user prefers no protection to no connection.
    GaveUp(Trouble),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Stay blocked for as long as Tor doesn't work.
    pub kill_switch: bool,
    /// Allow servers without encryption.
    pub plain: bool,
}

struct Shared {
    status: Mutex<Status>,
    options: Mutex<Options>,
    gateway: Mutex<Option<Gateway>>,
    changed: Box<dyn Fn() + Send + Sync>,
    /// Asks for another look at the connection.
    look: Notify,
    /// Attempts in a row that failed inside of Tor.
    failures: AtomicU32,
    /// Use other relays from now on.
    renew: AtomicBool,
}

pub struct Tor {
    shared: Arc<Shared>,
    task: AbortHandle,
}

/// Without `off`, the network stays closed.
impl Drop for Tor {
    fn drop(&mut self) {
        self.task.abort();
        close();
        self.shared.gateway().take();
    }
}

fn close() {
    if let Err(e) = net::set_route(Route::Closed) {
        log::error!("closing the network: {e}");
    }
}

impl Tor {
    /// Closes the network right away and connects in the background. Must be called inside of a
    /// tokio runtime. `changed` is called with every new status.
    pub fn on(dir: PathBuf, options: Options, changed: impl Fn() + Send + Sync + 'static) -> Self {
        close();
        let shared = Arc::new(Shared {
            status: Mutex::new(Status::Connecting(0.0)),
            options: Mutex::new(options),
            gateway: Mutex::new(None),
            changed: Box::new(changed),
            look: Notify::new(),
            failures: AtomicU32::new(0),
            renew: AtomicBool::new(false),
        });
        let task = tokio::spawn(run(shared.clone(), dir)).abort_handle();
        Self { shared, task }
    }

    /// Back to direct connections.
    pub fn off(self) {
        drop(self);
        if let Err(e) = net::set_route(Route::Direct) {
            log::error!("opening the network: {e}");
        }
    }

    pub fn status(&self) -> Status {
        *self.shared.status()
    }

    pub fn set_options(&self, o: Options) {
        let mut old = self
            .shared
            .options
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if *old != o {
            *old = o;
            drop(old);
            if matches!(self.status(), Status::Connected(_)) {
                self.shared.open();
            }
        }
    }

    /// Other relays, and usually another address at the end.
    pub fn renew(&self) {
        self.shared.renew.store(true, Ordering::Relaxed);
        self.shared.look.notify_one();
    }

    /// Tries again right away instead of waiting.
    pub fn retry(&self) {
        self.shared.look.notify_one();
    }
}

impl Shared {
    fn status(&self) -> std::sync::MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn gateway(&self) -> std::sync::MutexGuard<'_, Option<Gateway>> {
        self.gateway.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn options(&self) -> Options {
        *self.options.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, s: Status) {
        let mut now = self.status();
        if *now != s {
            // Not every percent is worth a line.
            if !matches!((&*now, &s), (Status::Connecting(_), Status::Connecting(_))) {
                // The address at the end stays out of the log.
                let name = format!("{s:?}");
                log::info!("tor: {}", name.split('(').next().unwrap_or_default());
            }
            *now = s;
            drop(now);
            (self.changed)();
        }
    }

    fn proxy(&self) -> Option<Proxy> {
        let plain = self.options().plain;
        self.gateway().as_ref().map(|g| g.proxy(plain))
    }

    fn open(&self) {
        if let Some(p) = self.proxy()
            && let Err(e) = net::set_route(Route::Proxy(p))
        {
            log::error!("opening the route through Tor: {e}");
        }
    }
}

/// How long a connection may be gone before everything is stopped.
const GRACE: Duration = Duration::from_secs(12);
/// Without the kill switch: how long to try before giving up.
const PATIENCE: Duration = Duration::from_secs(90);

async fn run(shared: Arc<Shared>, dir: PathBuf) {
    let mut wait = 3;
    let mut down_since = Instant::now();
    loop {
        let trouble = match arti(&dir).await {
            Ok(arti) => session(&shared, &arti, &mut down_since, &mut wait).await,
            Err(e) => {
                log::warn!("tor could not start: {:?}", e.kind());
                Trouble::Storage
            }
        };
        block(&shared, trouble, down_since);
        pause(&shared, &mut wait).await;
    }
}

fn block(shared: &Shared, trouble: Trouble, down_since: Instant) {
    close();
    shared.gateway().take();
    let gave_up = !shared.options().kill_switch && down_since.elapsed() > PATIENCE;
    shared.set(if gave_up {
        Status::GaveUp(trouble)
    } else {
        Status::Blocked(trouble)
    });
}

/// Waits longer after every failure, unless somebody asks for a try.
async fn pause(shared: &Shared, wait: &mut u64) {
    let _ = timeout(Duration::from_secs(*wait), shared.look.notified()).await;
    *wait = (*wait * 2).min(60);
}

async fn arti(dir: &std::path::Path) -> Result<Arc<Arti>, arti_client::Error> {
    // Shared by everything that uses rustls. An earlier call wins, which is fine.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let config = TorClientConfigBuilder::from_directories(dir.join("state"), dir.join("cache"))
        .build()
        .expect("only values that exist");
    let runtime = PreferredRuntime::current().expect("started inside of tokio");
    TorClient::with_runtime(runtime)
        .config(config)
        .bootstrap_behavior(BootstrapBehavior::Manual)
        // The previous one may still be shutting down.
        .local_resource_timeout(Duration::from_secs(5))
        .create_unbootstrapped_async()
        .await
}

fn trouble(arti: &Arti) -> Trouble {
    match arti.bootstrap_status().blocked().map(|b| b.kind()) {
        Some(BlockageKind::Offline) => Trouble::Offline,
        Some(BlockageKind::Filtering | BlockageKind::CantReachTor) => Trouble::Filtered,
        Some(BlockageKind::ClockSkewed) => Trouble::Clock,
        _ => Trouble::Unknown,
    }
}

/// One life of the Tor client. Returns once a fresh start is the better idea.
async fn session(
    shared: &Arc<Shared>,
    arti: &Arc<Arti>,
    down_since: &mut Instant,
    wait: &mut u64,
) -> Trouble {
    let mut events = arti.bootstrap_events();
    if !matches!(*shared.status(), Status::Blocked(_)) {
        shared.set(Status::Connecting(0.0));
    }
    // Without progress for this long, something is wrong.
    let quiet = Duration::from_secs(45);
    let boot = arti.bootstrap();
    tokio::pin!(boot);
    let mut best = 0.0;
    let mut last = Instant::now();
    loop {
        tokio::select! {
            r = &mut boot => match r {
                Ok(()) => break,
                Err(e) => {
                    log::warn!("tor bootstrap: {:?}", e.kind());
                    return match trouble(arti) {
                        Trouble::Unknown if e.kind() == ErrorKind::TorAccessFailed => Trouble::Offline,
                        t => t,
                    };
                }
            },
            Some(s) = events.next() => {
                if s.as_frac() > best {
                    best = s.as_frac();
                    last = Instant::now();
                    shared.set(Status::Connecting(best));
                }
            }
            () = tokio::time::sleep_until(last + quiet) => return trouble(arti),
        }
    }
    let mut client = arti.clone();
    // Connected until something says otherwise. Nothing here runs on a schedule.
    let mut attempts = 0;
    loop {
        if shared.renew.swap(false, Ordering::Relaxed) {
            client = client.isolated_client();
            close();
            shared.gateway().take();
        }
        if shared.gateway().is_none() {
            match Gateway::start(dialer(client.clone(), shared.clone())).await {
                Ok(g) => *shared.gateway() = Some(g),
                Err(_) => return Trouble::Unknown,
            }
        }
        let Some(proxy) = shared.proxy() else {
            return Trouble::Unknown;
        };
        shared.set(Status::Checking);
        match exit(&proxy).await {
            Some(ip) => {
                attempts = 0;
                *wait = 3;
                shared.failures.store(0, Ordering::Relaxed);
                shared.open();
                shared.set(Status::Connected(ip));
                watch(shared, arti, &mut events).await;
                *down_since = Instant::now();
            }
            None => {
                let t = trouble(arti);
                let t = if t == Trouble::Unknown {
                    Trouble::NoExit
                } else {
                    t
                };
                block(shared, t, *down_since);
                attempts += 1;
                if attempts > 3 {
                    return t;
                }
                // Another way through the network, the last one may be the problem.
                client = client.isolated_client();
                pause(shared, wait).await;
            }
        }
    }
}

/// Returns when the connection needs another look.
async fn watch(shared: &Shared, arti: &Arti, events: &mut arti_client::status::BootstrapEvents) {
    let mut bad_since: Option<Instant> = None;
    loop {
        let until = bad_since.map(|t| t + GRACE);
        tokio::select! {
            () = shared.look.notified() => return,
            s = events.next() => {
                let Some(s) = s else { return };
                if s.ready_for_traffic() {
                    bad_since = None;
                } else {
                    bad_since.get_or_insert_with(Instant::now);
                }
            }
            () = tokio::time::sleep_until(until.unwrap_or_else(Instant::now)), if until.is_some() => {
                if arti.bootstrap_status().ready_for_traffic() {
                    bad_since = None;
                } else {
                    return;
                }
            }
        }
    }
}

fn dialer(client: Arc<Arti>, shared: Arc<Shared>) -> Dialer {
    let mut prefs = StreamPrefs::new();
    prefs.connect_to_onion_services(BoolOrAuto::Explicit(true));
    Arc::new(move |host, port| {
        let (client, shared, prefs) = (client.clone(), shared.clone(), prefs.clone());
        Box::pin(async move {
            if outage() {
                shared.look.notify_one();
                return Err(io::Error::other("simulated outage"));
            }
            match client.connect_with_prefs((host, port), &prefs).await {
                Ok(s) => {
                    shared.failures.store(0, Ordering::Relaxed);
                    Ok(Box::new(s) as Box<dyn Stream>)
                }
                Err(e) => {
                    let kind = e.kind();
                    // Never names the host.
                    log::info!("tor connection failed: {kind:?}");
                    // Problems of Tor itself, not of the server.
                    let ours = matches!(
                        kind,
                        ErrorKind::TorAccessFailed
                            | ErrorKind::TorNetworkTimeout
                            | ErrorKind::RemoteNetworkTimeout
                            | ErrorKind::ExitTimeout
                            | ErrorKind::CircuitCollapse
                            | ErrorKind::LocalNetworkError
                            | ErrorKind::NoPath
                            | ErrorKind::TorDirectoryUnusable
                    );
                    if ours && shared.failures.fetch_add(1, Ordering::Relaxed) >= 2 {
                        shared.failures.store(0, Ordering::Relaxed);
                        shared.look.notify_one();
                    }
                    Err(io::Error::other("no connection through Tor"))
                }
            }
        })
    })
}

/// Asks the Tor project where a request through `proxy` comes out. `None` unless that is Tor.
async fn exit(proxy: &Proxy) -> Option<IpAddr> {
    #[derive(serde::Deserialize)]
    struct Answer {
        #[serde(rename = "IsTor")]
        is_tor: bool,
        #[serde(rename = "IP")]
        ip: IpAddr,
    }
    let ask = net::ask(
        Route::Proxy(proxy.clone()),
        "https://check.torproject.org/api/ip",
    );
    match timeout(Duration::from_secs(60), ask).await {
        Ok(Ok(body)) => serde_json::from_slice::<Answer>(&body)
            .ok()
            .filter(|a| a.is_tor)
            .map(|a| a.ip),
        Ok(Err(e)) => {
            log::info!("tor check: {e}");
            None
        }
        Err(_) => None,
    }
}
