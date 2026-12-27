//! The entrance to Tor for the rest of GStream: a SOCKS5 proxy on 127.0.0.1 with a random
//! password, so no other program on the PC can use it.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub type Dialing = Pin<Box<dyn Future<Output = io::Result<Box<dyn Stream>>> + Send>>;
/// Opens a connection to a host and port. The host is passed on as it came, never looked up here.
pub type Dialer = Arc<dyn Fn(String, u16) -> Dialing + Send + Sync>;

/// Runs until it is dropped, which also ends all connections through it.
pub struct Gateway {
    addr: SocketAddr,
    user: String,
    password: String,
    task: JoinHandle<()>,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Gateway {
    pub async fn start(dial: Dialer) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let addr = listener.local_addr()?;
        let (user, password) = (random()?, random()?);
        let login = Arc::new((user.clone(), password.clone()));
        let task = tokio::spawn(async move {
            // Belongs to this task and ends with it, connections included.
            let mut open = JoinSet::new();
            loop {
                tokio::select! {
                    c = listener.accept() => match c {
                        Ok((s, _)) => {
                            let (dial, login) = (dial.clone(), login.clone());
                            open.spawn(async move { drop(serve(s, &login, &dial).await) });
                        }
                        Err(_) => tokio::time::sleep(std::time::Duration::from_millis(100)).await,
                    },
                    Some(_) = open.join_next() => {}
                }
            }
        });
        Ok(Self {
            addr,
            user,
            password,
            task,
        })
    }

    pub fn proxy(&self, plain: bool) -> gstream_api::net::Proxy {
        gstream_api::net::Proxy {
            addr: self.addr,
            user: self.user.clone(),
            password: self.password.clone(),
            plain,
        }
    }
}

/// 128 random bits from the system.
pub fn random() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn wrong() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

async fn text(s: &mut TcpStream) -> io::Result<String> {
    let mut buf = vec![0; usize::from(s.read_u8().await?)];
    s.read_exact(&mut buf).await?;
    String::from_utf8(buf).map_err(|_| wrong())
}

/// SOCKS5 (RFC 1928) with a password (RFC 1929), only for outgoing connections.
async fn serve(mut s: TcpStream, login: &(String, String), dial: &Dialer) -> io::Result<()> {
    let _ = s.set_nodelay(true);
    let hello = async {
        if s.read_u8().await? != 5 {
            return Err(wrong());
        }
        let mut methods = vec![0; usize::from(s.read_u8().await?)];
        s.read_exact(&mut methods).await?;
        if !methods.contains(&2) {
            s.write_all(&[5, 0xff]).await?;
            return Err(wrong());
        }
        s.write_all(&[5, 2]).await?;
        s.read_u8().await?;
        let given = (text(&mut s).await?, text(&mut s).await?);
        if given != *login {
            s.write_all(&[1, 1]).await?;
            return Err(wrong());
        }
        s.write_all(&[1, 0]).await?;
        let mut ask = [0; 3];
        s.read_exact(&mut ask).await?;
        let host = match s.read_u8().await? {
            1 => Ipv4Addr::from_bits(s.read_u32().await?).to_string(),
            3 => text(&mut s).await?,
            4 => Ipv6Addr::from_bits(s.read_u128().await?).to_string(),
            _ => return Err(wrong()),
        };
        Ok((ask[1], host, s.read_u16().await?))
    };
    let limit = std::time::Duration::from_secs(10);
    let (command, host, port) = tokio::time::timeout(limit, hello).await??;
    let reply = |code: u8| [5, code, 0, 1, 0, 0, 0, 0, 0, 0];
    if command != 1 {
        return s.write_all(&reply(7)).await;
    }
    match dial(host, port).await {
        Ok(mut far) => {
            s.write_all(&reply(0)).await?;
            tokio::io::copy_bidirectional(&mut s, &mut far).await?;
        }
        Err(_) => s.write_all(&reply(4)).await?,
    }
    Ok(())
}
