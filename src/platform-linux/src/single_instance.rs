use std::io::{ErrorKind, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_channel::{Receiver, Sender};

const PROTOCOL_VERSION: &str = "v1";
const SHOW_COMMAND: &[u8] = b"show\n";
const ACK_REPLY: &[u8] = b"ok\n";
const IO_TIMEOUT: Duration = Duration::from_millis(500);

pub enum InstanceGuard {
    Primary(PrimaryInstance),
    AlreadyRunning,
}

/// Owns the per-user abstract socket; dropping it releases the socket and stops the accept thread.
pub struct PrimaryInstance {
    name: String,
    stop: Arc<AtomicBool>,
    events: Receiver<()>,
}

impl PrimaryInstance {
    pub fn events(&self) -> Receiver<()> {
        self.events.clone()
    }
}

impl Drop for PrimaryInstance {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = connect_abstract(&self.name);
    }
}

pub fn default_socket_name() -> String {
    socket_name(unsafe { libc::getuid() })
}

pub fn socket_name(uid: u32) -> String {
    format!("sofadec-{uid}-{PROTOCOL_VERSION}")
}

fn abstract_addr(name: &str) -> std::io::Result<SocketAddr> {
    SocketAddr::from_abstract_name(name.as_bytes())
        .map_err(|e| std::io::Error::new(ErrorKind::InvalidInput, e))
}

fn connect_abstract(name: &str) -> std::io::Result<UnixStream> {
    UnixStream::connect_addr(&abstract_addr(name)?)
}

pub fn acquire_default() -> std::io::Result<InstanceGuard> {
    acquire(&default_socket_name())
}

/// First caller becomes `Primary`; subsequent callers forward `show` and return `AlreadyRunning`.
/// If neither bind nor forwarding can be proven, returns an error so callers never race hardware.
pub fn acquire(name: &str) -> std::io::Result<InstanceGuard> {
    let addr = abstract_addr(name)?;
    let mut retries = 0;
    loop {
        match UnixListener::bind_addr(&addr) {
            Ok(listener) => return Ok(InstanceGuard::Primary(spawn_primary(name, listener))),
            Err(e) if e.kind() == ErrorKind::AddrInUse => match forward_show(name) {
                Ok(()) => return Ok(InstanceGuard::AlreadyRunning),
                Err(e) if e.kind() == ErrorKind::ConnectionRefused && retries < 3 => {
                    retries += 1;
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        }
    }
}

fn forward_show(name: &str) -> std::io::Result<()> {
    let mut stream = connect_abstract(name)?;
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.write_all(SHOW_COMMAND)?;
    let mut buf = [0u8; 16];
    let n = stream.read(&mut buf)?;
    if &buf[..n] == ACK_REPLY {
        Ok(())
    } else {
        Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "unexpected single-instance acknowledgement",
        ))
    }
}

fn spawn_primary(name: &str, listener: UnixListener) -> PrimaryInstance {
    let (tx, rx): (Sender<()>, Receiver<()>) = async_channel::bounded(1);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = stop.clone();
    std::thread::Builder::new()
        .name("sofadec-single-instance".into())
        .spawn(move || {
            for stream in listener.incoming() {
                if thread_stop.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                let mut buf = [0u8; 64];
                let Ok(n) = stream.read(&mut buf) else {
                    continue;
                };
                if &buf[..n] == SHOW_COMMAND {
                    let _ = stream.write_all(ACK_REPLY);
                    let _ = tx.try_send(());
                }
            }
        })
        .expect("spawn single-instance listener");

    PrimaryInstance {
        name: name.to_string(),
        stop,
        events: rx,
    }
}
