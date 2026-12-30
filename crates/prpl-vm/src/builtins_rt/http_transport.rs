//! Verified HTTPS streams and the trust settings that bound connection reuse.
use crate::VmConfig;
use native_tls::{Certificate, Protocol, TlsConnector, TlsStream};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

pub(super) struct Trust {
    bundle: Option<PathBuf>,
    sandbox: bool,
}

#[derive(PartialEq, Eq)]
pub(super) enum Identity {
    Plain,
    Platform,
    Bundle {
        modified: SystemTime,
        size: u64,
        #[cfg(unix)]
        inode: u64,
        #[cfg(unix)]
        device: u64,
    },
}

impl Trust {
    pub(super) fn new(cfg: &VmConfig) -> Self {
        Self {
            bundle: cfg
                .environment(prpl_constants::env::HTTP_CA_FILE)
                .map(PathBuf::from),
            sandbox: cfg.sandbox_fs,
        }
    }

    pub(super) fn identity(&self, tls: bool) -> Option<Identity> {
        if !tls {
            return Some(Identity::Plain);
        }
        if self.sandbox {
            return None;
        }
        let Some(path) = self.bundle.as_ref() else {
            return Some(Identity::Platform);
        };
        let meta = path.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Identity::Bundle {
            modified: meta.modified().ok()?,
            size: meta.len(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(&meta),
            #[cfg(unix)]
            device: std::os::unix::fs::MetadataExt::dev(&meta),
        })
    }

    fn connector(&self) -> Option<TlsConnector> {
        let mut builder = TlsConnector::builder();
        builder.min_protocol_version(Some(Protocol::Tlsv12));
        if let Some(path) = &self.bundle {
            let data = std::fs::read(path).ok()?;
            let certs = Certificate::stack_from_pem(&data).ok()?;
            if certs.is_empty() {
                return None;
            }
            builder.disable_built_in_roots(true);
            for cert in certs {
                builder.add_root_certificate(cert);
            }
        }
        builder.build().ok()
    }

    pub(super) fn connect(
        &self,
        host: &str,
        port: u16,
        identity: &Identity,
        timeout: Duration,
    ) -> Option<Connection> {
        let stream = connect_with_timeout(host, port, timeout)?;
        if matches!(identity, Identity::Plain) {
            return Some(Connection::Plain(stream));
        }
        stream.set_read_timeout(Some(timeout)).ok()?;
        stream.set_write_timeout(Some(timeout)).ok()?;
        let connector = self.connector()?;
        if self.identity(true)?.ne(identity) {
            return None;
        }
        let secure = connector.connect(host, stream).ok()?;
        Some(Connection::Secure(Box::new(secure)))
    }
}

fn connect_with_timeout(host: &str, port: u16, timeout: Duration) -> Option<TcpStream> {
    let addrs = (host, port).to_socket_addrs().ok()?;
    for addr in addrs {
        if let Ok(stream) = TcpStream::connect_timeout(&addr, timeout) {
            return Some(stream);
        }
    }
    None
}

pub(super) enum Connection {
    Plain(TcpStream),
    Secure(Box<TlsStream<TcpStream>>),
}

pub(super) trait Duplex: Read + Write {}
impl<T: Read + Write> Duplex for T {}

impl Read for Connection {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(tcp) => tcp.read(buf),
            Self::Secure(tls) => tls.read(buf),
        }
    }
}

impl Connection {
    pub(super) fn stream(&mut self, timeout: Duration) -> Option<&mut dyn Duplex> {
        let tcp = match self {
            Self::Plain(tcp) => &*tcp,
            Self::Secure(tls) => tls.get_ref(),
        };
        tcp.set_read_timeout(Some(timeout)).ok()?;
        tcp.set_write_timeout(Some(timeout)).ok()?;
        Some(match self {
            Self::Plain(tcp) => tcp,
            Self::Secure(tls) => tls.as_mut(),
        })
    }
}
