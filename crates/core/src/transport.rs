//! Local IPC transport.
//!
//! Unix uses a per-user Unix domain socket. Windows uses a loopback TCP
//! listener protected by a random 256-bit handshake token stored in the
//! user's private runtime directory, because Rust's standard library does
//! not expose Unix domain sockets on Windows.
#[cfg(unix)]
mod imp {
    use std::{
        io,
        os::unix::net::{UnixListener, UnixStream},
        path::Path,
    };

    pub type Stream = UnixStream;

    pub struct Listener(UnixListener);

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let listener = UnixListener::bind(path)?;
            listener.set_nonblocking(true)?;
            Ok(Self(listener))
        }
        pub fn accept(&self) -> io::Result<Stream> {
            let (stream, _) = self.0.accept()?;
            stream.set_nonblocking(false)?;
            Ok(stream)
        }
    }

    pub fn pair() -> io::Result<(Stream, Stream)> {
        UnixStream::pair()
    }

    pub fn connect(path: &Path) -> io::Result<Stream> {
        let stream = UnixStream::connect(path)?;
        check_peer(&stream)?;
        Ok(stream)
    }

    pub fn check_peer(stream: &Stream) -> io::Result<()> {
        #[cfg(target_os = "linux")]
        if rustix::net::sockopt::socket_peercred(stream)?.uid != rustix::process::geteuid() {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = stream;
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use std::{
        fs,
        io::{self, Read, Write},
        net::{TcpListener, TcpStream},
        path::{Path, PathBuf},
        time::Duration,
    };

    pub type Stream = TcpStream;

    pub struct Listener {
        listener: TcpListener,
        token: [u8; 32],
        endpoint: PathBuf,
    }

    fn hex(bytes: &[u8]) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(bytes.len() * 2);
        for &byte in bytes {
            out.push(DIGITS[(byte >> 4) as usize] as char);
            out.push(DIGITS[(byte & 15) as usize] as char);
        }
        out
    }

    fn unhex(text: &str) -> Option<Vec<u8>> {
        if text.len() % 2 != 0 || text.len() > 256 {
            return None;
        }
        let digit = |b: u8| -> Option<u8> {
            match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            }
        };
        let bytes = text.as_bytes();
        let mut out = Vec::with_capacity(bytes.len() / 2);
        for pair in bytes.chunks_exact(2) {
            out.push((digit(pair[0])? << 4) | digit(pair[1])?);
        }
        Some(out)
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let mut token = [0u8; 32];
            getrandom::fill(&mut token).map_err(io::Error::other)?;
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            listener.set_nonblocking(true)?;
            let port = listener.local_addr()?.port();
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let temp = path.with_extension(format!("tmp{}", std::process::id()));
            fs::write(&temp, format!("v1\n{port}\n{}\n", hex(&token)))?;
            if path.exists() {
                let _ = fs::remove_file(path);
            }
            fs::rename(&temp, path)?;
            Ok(Self {
                listener,
                token,
                endpoint: path.to_path_buf(),
            })
        }

        pub fn accept(&self) -> io::Result<Stream> {
            let (mut stream, _) = self.listener.accept()?;
            stream.set_nonblocking(false)?;
            stream.set_nodelay(true)?;
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            let mut received = [0u8; 32];
            stream.read_exact(&mut received)?;
            stream.set_read_timeout(None)?;
            let mut diff = 0u8;
            for (a, b) in received.iter().zip(&self.token) {
                diff |= a ^ b;
            }
            if diff != 0 {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            Ok(stream)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.endpoint);
        }
    }

    pub fn pair() -> io::Result<(Stream, Stream)> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let address = listener.local_addr()?;
        let client = TcpStream::connect(address)?;
        let (server, _) = listener.accept()?;
        client.set_nodelay(true)?;
        server.set_nodelay(true)?;
        Ok((client, server))
    }

    pub fn connect(path: &Path) -> io::Result<Stream> {
        let text = fs::read_to_string(path)?;
        let mut lines = text.lines();
        if lines.next() != Some("v1") {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad endpoint"));
        }
        let port: u16 = lines
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad endpoint port"))?;
        let token = lines
            .next()
            .and_then(unhex)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad endpoint token"))?;
        if token.len() != 32 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "bad endpoint token",
            ));
        }
        let mut stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.set_nodelay(true)?;
        stream.write_all(&token)?;
        Ok(stream)
    }

    pub fn check_peer(_stream: &Stream) -> io::Result<()> {
        // The connection was authenticated by the handshake token.
        Ok(())
    }
}

pub use imp::{check_peer, connect, pair, Listener, Stream};
