//! One dictatingUnicorns per user: the first one listens on a loopback
//! port; a second one launched asks it to show its window, then quits.
//!
//! The port comes from the user's name, so two people logged in on the
//! same computer do not reach each other's app; the first one also checks
//! the name it is given. Only 127.0.0.1: nothing leaves the computer.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

/// What a second instance says, then the user's name.
const ASK: &str = "dictatingUnicorns show";
const YES: &str = "ok";
/// How long a second instance waits for the first one.
const PATIENCE: Duration = Duration::from_millis(500);

/// Whether this app is the first one for its user.
#[derive(Debug)]
pub enum Instance {
    /// The first: show the window when [`Listener::serve`] says so. `None`
    /// when the port is taken by something else: the app runs anyway.
    First(Option<Listener>),
    /// Another one runs, and was asked to show its window.
    Running,
}

/// The first instance's ear.
#[derive(Debug)]
pub struct Listener {
    socket: TcpListener,
    user: String,
}

/// The port for `user`: between 40000 and 59999.
pub fn port_for(user: &str) -> u16 {
    // FNV-1a: stable from one version to the next, unlike std's hasher.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in user.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    // Below 20000: the cast cannot truncate.
    40_000 + (hash % 20_000) as u16
}

/// The user's name, as the system gives it.
pub fn current_user() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default()
}

/// Claims `port` for `user`: the first instance gets it, a second one
/// asks the first to show its window.
pub fn claim(port: u16, user: &str) -> Instance {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    match TcpListener::bind(address) {
        Ok(socket) => Instance::First(Some(Listener {
            socket,
            user: user.to_string(),
        })),
        Err(_) if ask_to_show(address, user) => Instance::Running,
        Err(e) => {
            log::warn!("port {port} déjà pris, sans instance unique : {e}");
            Instance::First(None)
        }
    }
}

/// Whether an instance of this user's answered at `address`.
fn ask_to_show(address: SocketAddr, user: &str) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&address, PATIENCE) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(PATIENCE));
    if writeln!(stream, "{ASK} {user}").is_err() {
        return false;
    }
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).is_ok() && answer.trim() == YES
}

impl Listener {
    /// Answers the next instances, on a thread of its own: each one of the
    /// same user calls `show`.
    pub fn serve(self, show: impl Fn() + Send + 'static) -> std::io::Result<()> {
        std::thread::Builder::new()
            .name("single-instance".into())
            .spawn(move || {
                for stream in self.socket.incoming().flatten() {
                    if is_mine(&stream, &self.user) {
                        // Shown before the answer: once told, the second
                        // instance may quit at once.
                        show();
                        let _ = writeln!(&stream, "{YES}");
                    }
                }
            })
            .map(|_| ())
    }
}

/// Reads one request; whether it came from this user's app.
fn is_mine(stream: &TcpStream, user: &str) -> bool {
    let _ = stream.set_read_timeout(Some(PATIENCE));
    let mut request = String::new();
    BufReader::new(stream).read_line(&mut request).is_ok()
        && request.trim() == format!("{ASK} {user}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// A loopback port nobody uses right now.
    fn free_port() -> u16 {
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|socket| socket.local_addr())
            .map(|address| address.port())
            .expect("a free port")
    }

    fn first(port: u16, user: &str) -> Listener {
        match claim(port, user) {
            Instance::First(Some(listener)) => listener,
            other => panic!("expected the first instance, got {other:?}"),
        }
    }

    #[test]
    fn a_second_instance_shows_the_first_ones_window() {
        let port = free_port();
        let shown = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&shown);
        first(port, "alex")
            .serve(move || flag.store(true, Ordering::SeqCst))
            .expect("thread");
        assert!(matches!(claim(port, "alex"), Instance::Running));
        assert!(shown.load(Ordering::SeqCst));
    }

    #[test]
    fn another_users_app_is_left_alone() {
        let port = free_port();
        let shown = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&shown);
        first(port, "alex")
            .serve(move || flag.store(true, Ordering::SeqCst))
            .expect("thread");
        assert!(matches!(claim(port, "claire"), Instance::First(None)));
        assert!(!shown.load(Ordering::SeqCst));
    }

    #[test]
    fn a_port_taken_by_something_else_still_lets_the_app_run() {
        let port = free_port();
        let _other = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).expect("bind");
        assert!(matches!(claim(port, "alex"), Instance::First(None)));
    }

    #[test]
    fn each_user_has_a_port_of_their_own() {
        assert_eq!(port_for("alex"), port_for("alex"));
        assert_ne!(port_for("alex"), port_for("claire"));
        for user in ["", "alex", "claire", "a-very-long-user-name"] {
            assert!((40_000..60_000).contains(&port_for(user)));
        }
    }
}
