//! A close request as a window manager sends it, written to the X server
//! by hand.
//!
//! # Theory
//!
//! A window manager does not close a window. For the close button in its
//! frame, or a taskbar's Close, it sends the window's program a client
//! message (`WM_PROTOCOLS` carrying `WM_DELETE_WINDOW`, ICCCM 4.2.8.1) and
//! the program decides. These tests run without a window manager, and the
//! xdotool of the Linux releases they run on (3.2016) has no command that
//! sends that message: its `windowclose` destroys the window, which asks
//! nobody. So the message is written here, in the few requests of the X11
//! core protocol that it takes: the connection's greeting, two
//! `InternAtom`s, one `SendEvent`, and a `GetInputFocus` whose reply says
//! that the server has taken the event in.
//!
//! # Invariants
//!
//! * Everything is little-endian, as the greeting asks for.
//! * A request that the server answers with an error is an `Err`, never a
//!   wrong answer read as a right one: replies are told from errors and
//!   events by their first byte.
//! * No read waits for longer than [`PATIENCE`].

use std::io::{Error, Read, Result, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::time::Duration;

/// How long a read waits for the server.
const PATIENCE: Duration = Duration::from_secs(10);

/// A connection to an X server on this machine.
pub struct Wire(UnixStream);

impl Wire {
    /// Connects to the display named `display` (such as `:57`), without
    /// authorization, which an Xvfb started without `-auth` asks of
    /// nobody who is local. The server's abstract socket is tried first
    /// and the one in `/tmp` after it: a server that could not make the
    /// folder there has only the first.
    pub fn connect(display: &str) -> Result<Self> {
        let path = format!("/tmp/.X11-unix/X{}", display.trim_start_matches(':'));
        let abstract_one =
            SocketAddr::from_abstract_name(&path).and_then(|at| UnixStream::connect_addr(&at));
        let mut stream = abstract_one.or_else(|_| UnixStream::connect(&path))?;
        stream.set_read_timeout(Some(PATIENCE))?;
        // Little-endian ('l'), protocol 11.0, no authorization.
        stream.write_all(&[0x6c, 0, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
        let mut head = [0u8; 8];
        stream.read_exact(&mut head)?;
        let mut rest = vec![0u8; usize::from(u16::from_le_bytes([head[6], head[7]])) * 4];
        stream.read_exact(&mut rest)?;
        if head[0] != 1 {
            return Err(Error::other("the X server refused the connection"));
        }
        Ok(Self(stream))
    }

    /// The next reply, whole. Events that come before it are passed over;
    /// an error is an `Err` with its code.
    fn reply(&mut self) -> Result<Vec<u8>> {
        loop {
            let mut all = vec![0u8; 32];
            self.0.read_exact(&mut all)?;
            match all[0] {
                0 => return Err(Error::other(format!("X error {}", all[1]))),
                1 => {
                    let more = u32::from_le_bytes([all[4], all[5], all[6], all[7]]);
                    let more = usize::try_from(more).map_err(Error::other)? * 4;
                    all.resize(32 + more, 0);
                    self.0.read_exact(&mut all[32..])?;
                    return Ok(all);
                }
                _ => {}
            }
        }
    }

    /// The server's number for the name `name` (`InternAtom`).
    fn atom(&mut self, name: &str) -> Result<u32> {
        let pad = (4 - name.len() % 4) % 4;
        let words = u16::try_from(2 + (name.len() + pad) / 4).map_err(Error::other)?;
        let length = u16::try_from(name.len()).map_err(Error::other)?;
        let mut request = vec![16, 0];
        request.extend(words.to_le_bytes());
        request.extend(length.to_le_bytes());
        request.extend([0, 0]);
        request.extend(name.as_bytes());
        request.resize(request.len() + pad, 0);
        self.0.write_all(&request)?;
        let reply = self.reply()?;
        Ok(u32::from_le_bytes([
            reply[8], reply[9], reply[10], reply[11],
        ]))
    }

    /// Asks the program of `window` to close it, as a window manager does
    /// (module docs), and returns once the server has taken the message
    /// in.
    pub fn delete_window(&mut self, window: u32) -> Result<()> {
        let protocols = self.atom("WM_PROTOCOLS")?;
        let delete = self.atom("WM_DELETE_WINDOW")?;
        // SendEvent, not propagated, eleven words in all; to the window,
        // with no event mask: to the client that made it.
        let mut request = vec![25, 0, 11, 0];
        request.extend(window.to_le_bytes());
        request.extend(0u32.to_le_bytes());
        // The event: a ClientMessage of 32-bit items, of type
        // WM_PROTOCOLS, which names the protocol and the time (none).
        request.extend([33, 32, 0, 0]);
        request.extend(window.to_le_bytes());
        request.extend(protocols.to_le_bytes());
        for item in [delete, 0, 0, 0, 0] {
            request.extend(item.to_le_bytes());
        }
        self.0.write_all(&request)?;
        // GetInputFocus: requests are taken in order, so its reply comes
        // after the event was.
        self.0.write_all(&[43, 0, 1, 0])?;
        self.reply().map(|_| ())
    }
}
