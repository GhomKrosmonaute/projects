use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct RunOptions<'a> {
    pub cwd: Option<&'a Path>,
    pub stdin: &'a [String],
    /// Return the first matching line and stop the process.
    pub until: Option<&'a regex::Regex>,
    pub unset_env: &'a [String],
    pub cancel: Option<&'a AtomicBool>,
}

struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs without a shell and returns stdout. The process never outlives the call.
pub fn run(argv: &[String], timeout: Duration, opts: RunOptions) -> Result<String> {
    let (program, args) = argv.split_first().context("empty command")?;
    // `which` also resolves the .cmd shims npm installs on Windows.
    let program = which::which(program).with_context(|| format!("'{program}' not found"))?;
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    if let Some(cwd) = opts.cwd {
        cmd.current_dir(cwd);
    }
    for key in opts.unset_env {
        cmd.env_remove(key);
    }
    let mut child = KillOnDrop(cmd.spawn()?);
    let mut stdin = child.0.stdin.take();
    if let Some(pipe) = stdin.as_mut() {
        for line in opts.stdin {
            writeln!(pipe, "{line}")?;
        }
        pipe.flush()?;
    }
    if opts.until.is_none() {
        drop(stdin.take());
    }
    let stdout = child.0.stdout.take().context("no stdout")?;
    let mut stderr = child.0.stderr.take().context("no stderr")?;
    let (err_tx, err_rx) = channel();
    std::thread::spawn(move || {
        let mut buf = vec![];
        let _ = stderr.read_to_end(&mut buf);
        let _ = err_tx.send(String::from_utf8_lossy(&buf).trim().to_owned());
    });
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + timeout;
    let mut out = String::new();
    loop {
        if opts.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            bail!("cancelled");
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            bail!("timed out after {}s", timeout.as_secs());
        }
        match rx.recv_timeout(left.min(Duration::from_millis(50))) {
            Ok(line) => {
                if let Some(re) = opts.until {
                    if re.is_match(&line) {
                        return Ok(line);
                    }
                    continue;
                }
                out.push_str(&line);
                out.push('\n');
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if opts.until.is_some() {
        bail!("process ended before the expected line");
    }
    let status = child.0.wait()?;
    if !status.success() {
        // A grandchild may keep stderr open: do not wait for it.
        let err = err_rx.recv_timeout(Duration::from_millis(200)).unwrap_or_default();
        let start = err.char_indices().rev().nth(500).map_or(0, |(i, _)| i);
        bail!("{status}: {}", &err[start..]);
    }
    Ok(out)
}
