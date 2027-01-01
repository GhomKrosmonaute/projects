//! Command-line harness for the engine, used before the interface exists.

use anyhow::{Context, Result, bail};
use ghom_core::{agent::Registry, completion, conversation::*, quota, session::Size};
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::{Duration, Instant};

const HELP: &str = "ghom-proto agents
ghom-proto quota [agent[:model]]
ghom-proto complete <agent[:model],...> <file> <line>
ghom-proto models <agent>
ghom-proto commit-message <agent[:model],...> <worktree> <file>...
ghom-proto relay|relay-trusted <agent[:model],...> <dir> <prompt>
    Real run: starts the first agent, simulates its exhaustion at the end of its turn,
    lets the next one take over, then simulates the recharge and returns.
    relay-trusted also accepts the agents' trust question for <dir>.";

fn chain(s: &str) -> Vec<(String, Option<String>)> {
    s.split(',')
        .map(|a| match a.split_once(':') {
            Some((id, model)) => (id.into(), Some(model.into())),
            None => (a.into(), None),
        })
        .collect()
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let reg = Registry::load(&Registry::user_dir().context("no config directory")?);
    for (path, e) in &reg.errors {
        eprintln!("ignored {}: {e}", path.display());
    }
    match args[..] {
        ["agents"] => {
            for d in reg.agents.values() {
                println!("{:<10} {:<14} {}", d.id, d.name, d.launch.command.join(" "));
            }
        }
        ["quota"] => {
            // In parallel: each command takes seconds.
            std::thread::scope(|s| {
                for d in reg.agents.values() {
                    s.spawn(|| println!("{}: {:#?}", d.id, quota::read(d, None)));
                }
            });
        }
        ["quota", a] => {
            let (id, model) = chain(a).remove(0);
            println!("{:#?}", quota::read(reg.get(&id)?, model.as_deref())?);
        }
        ["complete", agents, file, line] => {
            let text = std::fs::read_to_string(file)?;
            let at: usize = text.split_inclusive('\n').take(line.parse()?).map(str::len).sum();
            let start = Instant::now();
            let (before, after) = text.split_at(at);
            let (agent, out) =
                completion::complete(&reg, &chain(agents), Path::new(file), before, after, &AtomicBool::new(false))?;
            println!("[{agent}, {} ms]\n{out}", start.elapsed().as_millis());
        }
        ["models", id] => {
            for m in reg.get(id)?.list_models()? {
                println!("{:<32} {}", m.id, m.name);
            }
        }
        ["commit-message", agents, worktree, ref paths @ ..] => {
            let paths: Vec<_> = paths.iter().map(|p| p.to_string()).collect();
            let start = Instant::now();
            let (agent, out) = completion::commit_message(&reg, &chain(agents), Path::new(worktree), &paths)?;
            println!("[{agent}, {} ms]\n{out}", start.elapsed().as_millis());
        }
        [cmd @ ("relay" | "relay-trusted"), agents, dir, prompt] => {
            relay(reg, chain(agents), dir.into(), prompt, cmd == "relay-trusted")?
        }
        _ => bail!("usage:\n{HELP}"),
    }
    Ok(())
}

fn relay(reg: Registry, chain: Vec<(String, Option<String>)>, cwd: PathBuf, prompt: &str, trusted: bool) -> Result<()> {
    let cfg = Config {
        cwd,
        chain,
        handoff_dir: std::env::temp_dir().join("ghom-projects-handoffs"),
        size: Size { rows: 40, cols: 120 },
        headless: true,
        trusted,
    };
    let mut conv = Conversation::new(reg, cfg, Some(prompt.into()), Arc::new(|_| {}))?;
    let start = Instant::now();
    let show = |updates: &[Update]| {
        for u in updates {
            println!("[{:>5.1}s] {u:?}", start.elapsed().as_secs_f32());
        }
    };
    let mut turns = 0;
    while start.elapsed() < Duration::from_secs(75) {
        let updates = conv.step()?;
        show(&updates);
        for _ in updates.iter().filter(|u| matches!(u, Update::TurnEnd { .. })) {
            turns += 1;
            match turns {
                1 => show(&conv.force_exhausted(Some(chrono::Utc::now() + chrono::Duration::seconds(5)))),
                3 => return Ok(()),
                _ => {}
            }
        }
        if updates.iter().any(|u| matches!(u, Update::TrustNeeded { .. })) {
            bail!("the directory is not trusted yet: use relay-trusted to accept");
        }
        if conv.closed() {
            bail!("the agent exited");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let screen = conv.session().map(|s| s.screen_text()).unwrap_or_default();
    bail!("timed out; screen:\n{screen}")
}
