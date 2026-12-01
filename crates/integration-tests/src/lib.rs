//! Helpers for running a real `livekit-server` in tests, and for building LiveKit JWTs via
//! `server::livekit` (the HTTP `/token` route now requires an account and roda membership,
//! so integration tests build tokens directly instead of calling it over HTTP; see
//! accounts-and-rodas plan Task 3).

use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub const API_KEY: &str = "devkey";
pub const API_SECRET: &str = "devsecretdevsecretdevsecretdevsecret";

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "livekit-server.exe"
    } else {
        "livekit-server"
    }
}

/// Looks for `livekit-server` in `LIVEKIT_SERVER_BIN`, `PATH` and `~/.local/bin`.
pub fn find_livekit_server() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("LIVEKIT_SERVER_BIN").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let from_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|dir| dir.join(exe_name()));
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    let from_home = home.map(|h| Path::new(&h).join(".local").join("bin").join(exe_name()));
    from_path.chain(from_home).find(|p| p.is_file())
}

pub fn free_tcp_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

pub fn free_udp_port() -> std::io::Result<u16> {
    Ok(UdpSocket::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// A `livekit-server` child process bound to localhost; killed on drop.
pub struct LiveKitServer {
    child: Child,
    pub port: u16,
}

impl LiveKitServer {
    pub async fn start(bin: &Path, log_file: &Path) -> std::io::Result<Self> {
        let port = free_tcp_port()?;
        let config = format!(
            "port: {port}\n\
             bind_addresses: [\"127.0.0.1\"]\n\
             rtc:\n  tcp_port: {tcp}\n  udp_port: {udp}\n  use_external_ip: false\n\
             keys:\n  {API_KEY}: {API_SECRET}\n\
             logging:\n  level: info\n",
            tcp = free_tcp_port()?,
            udp = free_udp_port()?,
        );
        let log = std::fs::File::create(log_file)?;
        let child = Command::new(bin)
            .arg("--config-body")
            .arg(&config)
            .arg("--node-ip")
            .arg("127.0.0.1")
            .stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        let mut server = Self { child, port };
        server.wait_ready(Duration::from_secs(30)).await?;
        Ok(server)
    }

    async fn wait_ready(&mut self, limit: Duration) -> std::io::Result<()> {
        let deadline = tokio::time::Instant::now() + limit;
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Err(std::io::Error::other(format!(
                    "livekit-server exited early: {status}"
                )));
            }
            if tokio::net::TcpStream::connect(("127.0.0.1", self.port))
                .await
                .is_ok()
            {
                return Ok(());
            }
            if tokio::time::Instant::now() > deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "livekit-server did not start listening",
                ));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub fn ws_url(&self) -> String {
        format!("ws://127.0.0.1:{}", self.port)
    }

    pub fn http_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for LiveKitServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Builds and signs a LiveKit access token the same way `server`'s eventual `/token` route
/// will, without going over HTTP (that route now requires an account and roda membership;
/// see accounts-and-rodas plan Task 3).
pub fn build_token(api_secret: &str, room: &str, name: &str) -> String {
    let claims = server::livekit::build_claims(
        API_KEY,
        room,
        name,
        Duration::from_secs(600),
        server::livekit::unix_now(),
    );
    server::livekit::encode(&claims, api_secret).expect("signing a token cannot fail")
}
