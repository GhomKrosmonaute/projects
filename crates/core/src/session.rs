use crate::agent::AgentDef;
use anyhow::{Context, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub type Output = Arc<dyn Fn(&[u8]) + Send + Sync>;

/// One agent process in a pseudo-terminal. Dropping it stops the agent.
pub struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    screen: Arc<Mutex<vt100::Parser>>,
    exited: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Copy)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
}

impl From<Size> for PtySize {
    fn from(s: Size) -> Self {
        PtySize { rows: s.rows, cols: s.cols, pixel_width: 0, pixel_height: 0 }
    }
}

impl Session {
    /// `headless`: no terminal is attached, so answer cursor position queries ourselves.
    pub fn spawn(def: &AgentDef, argv: &[String], cwd: &Path, size: Size, headless: bool, out: Output) -> Result<Self> {
        let (program, args) = argv.split_first().context("empty command")?;
        let program = which::which(program).with_context(|| format!("'{program}' not found"))?;
        let mut cmd = CommandBuilder::new(program);
        cmd.args(args);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for key in &def.launch.unset_env {
            cmd.env_remove(key);
        }
        for (key, value) in &def.launch.mouse_env {
            cmd.env(key, value);
        }
        let pair = native_pty_system().openpty(size.into())?;
        let mut child = pair.slave.spawn_command(cmd)?;
        drop(pair.slave);
        let killer = child.clone_killer();
        let mut reader = pair.master.try_clone_reader()?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer()?));
        let screen = Arc::new(Mutex::new(vt100::Parser::new(size.rows, size.cols, 0)));
        let exited = Arc::new(AtomicBool::new(false));

        let (screen2, writer2) = (screen.clone(), writer.clone());
        std::thread::spawn(move || {
            let mut buf = [0; 16384];
            while let Ok(n @ 1..) = reader.read(&mut buf) {
                screen2.lock().unwrap().process(&buf[..n]);
                if headless && buf[..n].windows(4).any(|w| w == b"\x1b[6n") {
                    let _ = writer2.lock().unwrap().write_all(b"\x1b[1;1R");
                }
                out(&buf[..n]);
            }
        });
        let failed = Arc::new(AtomicBool::new(false));
        let (exited2, failed2) = (exited.clone(), failed.clone());
        std::thread::spawn(move || {
            failed2.store(child.wait().is_ok_and(|s| !s.success()), Ordering::Release);
            exited2.store(true, Ordering::Release);
        });
        Ok(Self { master: pair.master, writer, killer, screen, exited, failed })
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        let mut w = self.writer.lock().unwrap();
        w.write_all(bytes)?;
        Ok(w.flush()?)
    }

    pub fn resize(&self, size: Size) -> Result<()> {
        self.screen.lock().unwrap().screen_mut().set_size(size.rows, size.cols);
        self.master.resize(size.into())
    }

    /// What is visible now, without escape sequences.
    pub fn screen_text(&self) -> String {
        self.screen.lock().unwrap().screen().contents()
    }

    pub fn exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    /// Exited with an error code.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.exited() {
            let _ = self.killer.kill();
        }
    }
}
