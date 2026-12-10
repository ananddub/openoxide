//! Host PTY bridge: spawn a program on a pseudo-terminal, stream its output, accept input/resize.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

pub enum PtyEvent {
    Output(Vec<u8>),
    Exit(i32),
}

pub struct Pty {
    writer: Mutex<File>,
    child: Arc<Mutex<Child>>,
}

impl Pty {
    pub fn spawn(
        program: &str,
        args: &[String],
        cols: u16,
        rows: u16,
    ) -> std::io::Result<(Pty, mpsc::Receiver<PtyEvent>)> {
        let (master, slave) = open_pair(cols, rows)?;
        let mut cmd = Command::new(program);
        cmd.args(args)
            .env_clear()
            .env("TERM", "xterm-256color")
            .env("PATH", "/usr/local/bin:/usr/bin:/bin")
            .env("HOME", std::env::var("HOME").unwrap_or_else(|_| "/root".into()))
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave));
        // SAFETY: only async-signal-safe libc calls between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = Arc::new(Mutex::new(cmd.spawn()?));
        drop(cmd); // closes our copies of the slave fd
        let reader_file = File::from(master.try_clone()?);
        let writer = File::from(master);
        let (tx, rx) = mpsc::channel(64);
        let waiter = child.clone();
        std::thread::spawn(move || {
            let mut r = reader_file;
            let mut buf = [0u8; 4096];
            // EIO once the slave side closes.
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 || tx.blocking_send(PtyEvent::Output(buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            let code = loop {
                match waiter.lock().expect("lock").try_wait() {
                    Ok(Some(s)) => break s.code().unwrap_or(-1),
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(5)),
                    Err(_) => break -1,
                }
            };
            let _ = tx.blocking_send(PtyEvent::Exit(code));
        });
        Ok((
            Pty {
                writer: Mutex::new(writer),
                child,
            },
            rx,
        ))
    }

    pub fn write(&self, data: &[u8]) -> std::io::Result<()> {
        self.writer.lock().expect("lock").write_all(data)
    }

    pub fn resize(&self, cols: u16, rows: u16) -> std::io::Result<()> {
        set_winsize(self.writer.lock().expect("lock").as_raw_fd(), cols, rows)
    }

    pub fn kill(&self) {
        let _ = self.child.lock().expect("lock").kill();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
    }
}

fn set_winsize(fd: i32, cols: u16, rows: u16) -> std::io::Result<()> {
    let ws = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    if unsafe { libc::ioctl(fd, libc::TIOCSWINSZ as _, &ws) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn open_pair(cols: u16, rows: u16) -> std::io::Result<(OwnedFd, OwnedFd)> {
    let (mut m, mut s) = (0, 0);
    let ws = libc::winsize {
        ws_row: rows.max(1),
        ws_col: cols.max(1),
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    if unsafe { libc::openpty(&mut m, &mut s, std::ptr::null_mut(), std::ptr::null(), &ws) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: openpty returned fresh descriptors we now own; mark close-on-exec on the master.
    unsafe {
        libc::fcntl(m, libc::F_SETFD, libc::FD_CLOEXEC);
        Ok((OwnedFd::from_raw_fd(m), OwnedFd::from_raw_fd(s)))
    }
}
