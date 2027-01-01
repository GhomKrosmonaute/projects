//! Runs the conversations: one thread each, talking to the interface through one ordered channel.

use crate::commands::{Answer, blocking, with_db};
use crate::sync::{self, Follower};
use anyhow::{Context, Result};
use ghom_core::agent::{AgentDef, Level, Model, Registry};
use ghom_core::conversation::{Config, Conversation, Saved, State, Update};
use ghom_core::quota::QuotaStatus;
use ghom_core::relay::Reason;
use ghom_core::session::{Output, Size};
use ghom_core::project::Project;
use ghom_core::settings::{Choice, Settings, Use};
use ghom_core::store::{COMPUTER, Entry};
use ghom_core::{completion, process, quota};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager};

const STEP: Duration = Duration::from_millis(200);
const HANDOFF_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

enum Order {
    Input(Vec<u8>),
    Resize(Size),
    Model(Option<String>),
    Stop,
}

struct Running {
    orders: Sender<Order>,
    thread: JoinHandle<()>,
    project: PathBuf,
    worktree: PathBuf,
}

#[derive(Default)]
pub struct Agents(Mutex<HashMap<String, Running>>);

/// Sent as JSON on the channel that also carries the raw terminal output.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event<'a> {
    State {
        #[serde(flatten)]
        state: State,
    },
    /// The next bytes come from this agent.
    Switch { agent: &'a str, name: &'a str, reason: Reason },
    Skipped { agent: &'a str, why: &'a str },
    Title { title: &'a str },
    Error { message: String },
    /// A level or a name; none for the agent's own default.
    Model { model: Option<&'a str> },
    /// Another computer continues it.
    Moved { machine: &'a str },
}

fn send(channel: &Channel<InvokeResponseBody>, event: Event) {
    // Fails only when the window is gone.
    let _ = channel.send(InvokeResponseBody::Json(serde_json::to_string(&event).unwrap()));
}

fn registry() -> Registry {
    Registry::user_dir().map_or_else(Registry::builtin, |dir| Registry::load(&dir))
}

fn user_dir() -> Result<PathBuf> {
    Registry::user_dir().context("no config directory")
}

/// What was said by the user is private: kept in the user's own data directory.
fn handoff_dir() -> Result<PathBuf> {
    Ok(dirs::data_local_dir().context("no data directory")?.join("ghom-projects/handoffs"))
}

pub fn clean_handoffs() {
    let old = |p: &Path| p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < SystemTime::now() - HANDOFF_AGE);
    let Ok(files) = handoff_dir().and_then(|d| Ok(std::fs::read_dir(d)?)) else { return };
    for path in files.flatten().map(|f| f.path()).filter(|p| old(p)) {
        let _ = std::fs::remove_file(path);
    }
}

impl Agents {
    /// Waits for the processes to end, so call it off the interface thread.
    fn stop(&self, which: impl Fn(&str, &Running) -> bool) {
        let mut all = self.0.lock().unwrap();
        let ids: Vec<_> = all.iter().filter(|(id, r)| which(id, r)).map(|(id, _)| id.clone()).collect();
        let stopped: Vec<_> = ids.iter().filter_map(|id| all.remove(id)).collect();
        drop(all);
        for r in &stopped {
            let _ = r.orders.send(Order::Stop);
        }
        for r in stopped {
            let _ = r.thread.join();
        }
    }

    pub fn runs(&self, id: &str) -> bool {
        self.0.lock().unwrap().contains_key(id)
    }

    pub fn stop_project(&self, project: &Path) {
        self.stop(|_, r| r.project == project);
    }

    pub fn stop_worktree(&self, worktree: &Path) {
        self.stop(|_, r| r.worktree == worktree);
    }

    /// The application is closing: ask, wait a little, and let the system end the rest.
    pub fn quit(&self) {
        let all: Vec<_> = self.0.lock().unwrap().drain().map(|(_, r)| r).collect();
        for r in &all {
            let _ = r.orders.send(Order::Stop);
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) && all.iter().any(|r| !r.thread.is_finished()) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn order(&self, id: &str, order: Order) {
        if let Some(r) = self.0.lock().unwrap().get(id) {
            let _ = r.orders.send(order);
        }
    }
}

fn run(app: AppHandle, mut conv: Conversation, mut entry: Entry, orders: Receiver<Order>, ui: Channel<InvokeResponseBody>) {
    let mut count = entry_messages(&app, &entry.id);
    let mut last_state = None;
    let mut next_step = Instant::now();
    // A network drive can take many seconds to answer: never between a key and the agent.
    let link = Follower::of(&app, &entry);
    let mut moved = None;
    loop {
        match orders.recv_timeout(next_step.saturating_duration_since(Instant::now())) {
            Ok(Order::Input(bytes)) => {
                let _ = conv.input(&bytes);
                continue;
            }
            Ok(Order::Resize(size)) => {
                let _ = conv.resize(size);
                continue;
            }
            Ok(Order::Model(model)) => {
                conv.set_model(model);
                continue;
            }
            Ok(Order::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let updates = conv.step().unwrap_or_else(|e| {
            send(&ui, Event::Error { message: format!("{e:#}") });
            vec![]
        });
        next_step = Instant::now() + STEP;

        let (mut known, mut new) = (count, vec![]);
        for update in &updates {
            match update {
                Update::Message(m) => {
                    if entry.title.is_empty() && m.role == ghom_core::handoff::Role::User {
                        entry.title = title(&m.text);
                        send(&ui, Event::Title { title: &entry.title });
                    }
                    new.push(m.clone());
                }
                Update::Cleared => {
                    (known, new) = (0, vec![]);
                    entry.title.clear();
                    send(&ui, Event::Title { title: "" });
                }
                Update::Started { agent, .. } => {
                    entry.agent = agent.clone();
                    send(&ui, Event::Model { model: conv.chosen_model().as_deref() });
                }
                Update::Model(model) => send(&ui, Event::Model { model: model.as_deref() }),
                Update::Skipped { agent, why } => send(&ui, Event::Skipped { agent, why }),
                _ => {}
            }
        }
        entry.ended = conv.closed();
        if !updates.is_empty() {
            count = known + new.len();
            let saved = with_db(&app, |db| db.save_conversation(&entry, &conv.saved(), known, &new));
            if let Err(e) = saved {
                send(&ui, Event::Error { message: format!("{e:#}") });
            }
            link.changed();
        }
        moved = link.asked_by();
        if moved.is_some() {
            break;
        }
        let state = conv.state();
        if last_state != Some(state) {
            last_state = Some(state);
            send(&ui, Event::State { state });
        }
        if conv.closed() {
            break;
        }
    }
    drop(conv);
    if let Err(e) = link.release() {
        send(&ui, Event::Error { message: format!("{e:#}") });
    }
    if let Some(by) = moved {
        app.state::<Agents>().0.lock().unwrap().remove(&entry.id);
        send(&ui, Event::Moved { machine: &by.name });
    }
}

fn entry_messages(app: &AppHandle, id: &str) -> usize {
    with_db(app, |db| Ok(db.conversation(id)?.2.len())).unwrap_or(0)
}

/// Commands typed in an agent are recorded with tags around them.
fn title(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('<')).unwrap_or_default();
    line.chars().take(80).collect()
}

#[derive(Serialize)]
pub struct LaunchOption {
    #[serde(flatten)]
    choice: Choice,
    name: String,
}

/// Agents that can be launched in a project, preferred first.
fn options(reg: &Registry, project: &Path) -> Result<Vec<Choice>> {
    let installed = reg.installed();
    let mut list = Settings::load(&Settings::path()?)?.order(&Project::read(project), Use::Conversation, &installed);
    list.retain(|c| installed.contains(&c.agent));
    Ok(list)
}

#[tauri::command]
pub async fn launch_options(project: PathBuf) -> Answer<Vec<LaunchOption>> {
    blocking(move || {
        let reg = registry();
        let mut list = options(&reg, &project)?;
        for agent in reg.installed() {
            if !list.iter().any(|c| c.agent == agent) {
                list.push(Choice { agent, model: None });
            }
        }
        Ok(list.into_iter().map(|c| LaunchOption { name: reg.agents[&c.agent].name.clone(), choice: c }).collect())
    })
    .await
}

#[tauri::command]
pub async fn conversations(app: AppHandle, project: PathBuf) -> Answer<Vec<Entry>> {
    blocking(move || {
        let mut list = with_db(&app, |db| db.conversations(&project))?;
        list.retain(|e| e.worktree.is_dir());
        Ok(list)
    })
    .await
}

/// Only records it: `run_conversation` starts it once its terminal is on screen.
#[tauri::command]
pub async fn create_conversation(app: AppHandle, project: PathBuf, worktree: PathBuf, choice: Choice) -> Answer<Entry> {
    blocking(move || {
        let mut chain = options(&registry(), &project)?;
        // Without a model, it would take the chosen one and be the same entry twice.
        chain.retain(|c| c.agent != choice.agent || (c.model.is_some() && c.model != choice.model));
        chain.insert(0, choice);
        let entry = Entry {
            id: uuid::Uuid::new_v4().to_string(),
            project,
            worktree,
            title: String::new(),
            agent: chain[0].agent.clone(),
            ended: false,
            elsewhere: None,
        };
        let saved = Saved::new(chain.into_iter().map(|c| (c.agent, c.model)));
        with_db(&app, |db| db.add_conversation(&entry, &saved))?;
        Ok(entry)
    })
    .await
}

/// Returns the other computer that runs it now: it is not started here then.
#[tauri::command]
pub async fn run_conversation(
    app: AppHandle,
    id: String,
    rows: u16,
    cols: u16,
    channel: Channel<InvokeResponseBody>,
) -> Answer<Option<String>> {
    blocking(move || {
        let agents = app.state::<Agents>();
        // The page was reloaded: the old terminal is lost, the session is not.
        agents.stop(|i, _| i == id);
        if let Some(machine) = sync::claim(&app, &id)? {
            return Ok(Some(machine));
        }
        let (entry, saved, messages) = with_db(&app, |db| db.conversation(&id))?;
        anyhow::ensure!(entry.worktree.is_dir(), "missing folder: {}", entry.worktree.display());
        let cfg = Config {
            cwd: entry.worktree.clone(),
            chain: vec![],
            handoff_dir: handoff_dir()?,
            size: Size { rows, cols },
            headless: false,
            trusted: with_db(&app, |db| db.trusted(&entry.project))?,
        };
        let mut reg = registry();
        for id in Settings::load(&Settings::path()?)?.mouse_off {
            if let Some(def) = reg.agents.get_mut(&id) {
                def.launch.mouse_env.clear();
            }
        }
        let ui = channel.clone();
        let out: Output = Arc::new(move |bytes| {
            let _ = ui.send(InvokeResponseBody::Raw(bytes.to_vec()));
        });
        let mut conv = Conversation::restore(reg, cfg, saved, messages, out)?;
        let ui = channel.clone();
        conv.on_start(Box::new(move |def, reason| {
            send(&ui, Event::Switch { agent: &def.id, name: &def.name, reason });
        }));
        let (orders, inbox) = std::sync::mpsc::channel();
        let (project, worktree) = (entry.project.clone(), entry.worktree.clone());
        let app2 = app.clone();
        let thread = std::thread::spawn(move || run(app2, conv, entry, inbox, channel));
        agents.0.lock().unwrap().insert(id, Running { orders, thread, project, worktree });
        Ok(None)
    })
    .await
}

/// What the shared folder knows of a conversation; none without one.
#[tauri::command]
pub async fn shared_conversation(id: String) -> Answer<Option<sync::Remote>> {
    blocking(move || sync::remote_state(&id)).await
}

/// Asks the computer that runs it to let this one continue.
#[tauri::command]
pub async fn take_over(id: String) -> Answer<()> {
    blocking(move || match sync::shared() {
        Some(s) => s.take_over(&id, ghom_core::sync::Machine::this()),
        None => Ok(()),
    })
    .await
}

#[tauri::command]
pub fn write_agent(agents: tauri::State<Agents>, id: String, data: String) {
    agents.order(&id, Order::Input(data.into_bytes()));
}

#[tauri::command]
pub fn resize_agent(agents: tauri::State<Agents>, id: String, rows: u16, cols: u16) {
    agents.order(&id, Order::Resize(Size { rows, cols }));
}

/// Takes effect at the end of the current turn.
#[tauri::command]
pub fn set_model(agents: tauri::State<Agents>, id: String, model: Option<String>) {
    agents.order(&id, Order::Model(model));
}

/// Stops the agent and keeps the conversation, which waits to be resumed.
#[tauri::command]
pub async fn stop_agent(app: AppHandle, id: String) -> Answer<()> {
    blocking(move || {
        app.state::<Agents>().stop(|i, _| i == id);
        with_db(&app, |db| {
            let (mut entry, saved, messages) = db.conversation(&id)?;
            entry.ended = true;
            db.save_conversation(&entry, &saved, messages.len(), &[])
        })
    })
    .await
}

/// Stops the agent and forgets the conversation. The agent keeps its own history.
#[tauri::command]
pub async fn close_conversation(app: AppHandle, id: String) -> Answer<()> {
    blocking(move || {
        app.state::<Agents>().stop(|i, _| i == id);
        sync::delete(&id);
        with_db(&app, |db| db.delete_conversation(&id))
    })
    .await
}

/// Where agents work outside of any project: what owns their conversations, and the user's own folder.
#[derive(Serialize)]
pub struct Computer {
    project: &'static str,
    folder: PathBuf,
}

#[tauri::command]
pub async fn computer(app: AppHandle) -> Answer<Computer> {
    blocking(move || {
        with_db(&app, |db| db.add_computer())?;
        Ok(Computer { project: COMPUTER, folder: dirs::home_dir().context("no home directory")? })
    })
    .await
}

#[tauri::command]
pub async fn trusted(app: AppHandle, project: PathBuf) -> Answer<bool> {
    blocking(move || with_db(&app, |db| db.trusted(&project))).await
}

#[tauri::command]
pub async fn trust_project(app: AppHandle, project: PathBuf) -> Answer<()> {
    blocking(move || with_db(&app, |db| db.trust(&project))).await
}

#[derive(Serialize)]
pub struct AgentInfo {
    id: String,
    name: String,
    color: Option<String>,
    installed: bool,
    builtin: bool,
    /// The user has a file for it.
    custom: bool,
    /// It can answer a single question: completion, commit messages.
    completes: bool,
    /// Its terminal can react to the mouse.
    mouse: bool,
    low: Option<String>,
    medium: Option<String>,
    high: Option<String>,
}

#[derive(Serialize)]
pub struct AgentList {
    agents: Vec<AgentInfo>,
    /// Files that could not be read.
    errors: Vec<(PathBuf, String)>,
}

#[tauri::command]
pub async fn agents() -> Answer<AgentList> {
    blocking(|| {
        let reg = registry();
        let info = |d: &AgentDef| AgentInfo {
            id: d.id.clone(),
            name: d.name.clone(),
            color: d.color.clone(),
            installed: d.installed(),
            custom: Registry::user_dir().is_some_and(|dir| Registry::is_custom(&dir, &d.id)),
            builtin: Registry::is_builtin(&d.id),
            completes: d.headless.is_some(),
            mouse: !d.launch.mouse_env.is_empty(),
            low: d.models.low.clone(),
            medium: d.models.medium.clone(),
            high: d.models.high.clone(),
        };
        Ok(AgentList { agents: reg.agents.values().map(info).collect(), errors: reg.errors })
    })
    .await
}

/// Every model of an agent, for the user to choose.
#[tauri::command]
pub async fn agent_models(id: String) -> Answer<Vec<Model>> {
    blocking(move || registry().get(&id)?.list_models()).await
}

#[tauri::command]
pub async fn agent_source(id: String) -> Answer<String> {
    blocking(move || Registry::source(&user_dir()?, &id)).await
}

/// From the text to the form, and back.
#[tauri::command]
pub fn parse_agent(source: String) -> Answer<AgentDef> {
    AgentDef::parse(&source).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn render_agent(def: AgentDef) -> Answer<String> {
    toml::to_string_pretty(&def).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_agent(source: String) -> Answer<AgentDef> {
    blocking(move || Registry::save(&user_dir()?, &source)).await
}

#[tauri::command]
pub async fn delete_agent(id: String) -> Answer<()> {
    blocking(move || Registry::delete(&user_dir()?, &id)).await
}

#[derive(Serialize)]
pub struct Check {
    what: &'static str,
    /// None: the definition does not have this capability.
    ok: Option<bool>,
    detail: String,
}

fn describe(q: &QuotaStatus) -> String {
    let window = |w: &quota::Window| format!("{} {:.0} %", w.name, w.remaining_percent);
    match (q.windows.is_empty(), q.remaining_percent) {
        (false, _) => q.windows.iter().map(window).collect::<Vec<_>>().join(", "),
        (_, Some(p)) => format!("{p:.0} %"),
        _ => if q.exhausted { "exhausted" } else { "ok" }.into(),
    }
}

/// The names of the three levels must be among the models the agent lists.
fn check_models(def: &AgentDef) -> Result<String> {
    let listed = def.list_models()?;
    if !def.models.list_command.is_empty() {
        let out = process::run(&def.models.list_command, Duration::from_secs(20), process::RunOptions {
            unset_env: &def.launch.unset_env,
            ..Default::default()
        })?;
        let levels = Level::ALL.into_iter().filter_map(|l| def.model(Some(l.name())));
        let unknown: Vec<_> = levels.filter(|m| !out.contains(m.as_str())).collect();
        anyhow::ensure!(unknown.is_empty(), "not listed by the agent: {}", unknown.join(", "));
    }
    Ok(listed.into_iter().map(|m| m.id).collect::<Vec<_>>().join(", "))
}

/// Runs what a definition declares, except the agent itself.
#[tauri::command]
pub async fn test_agent(source: String) -> Answer<Vec<Check>> {
    blocking(move || {
        let def = AgentDef::parse(&source)?;
        let check = |what, r: Result<String>| match r {
            Ok(detail) => Check { what, ok: Some(true), detail },
            Err(e) => Check { what, ok: Some(false), detail: format!("{e:#}") },
        };
        let absent = |what| Check { what, ok: None, detail: String::new() };
        let program = &def.launch.command[0];
        let found = which::which(program).map(|p| p.display().to_string());
        let has_program = found.is_ok();
        let mut checks = vec![check("command", found.with_context(|| format!("'{program}' not found")))];
        if !has_program {
            return Ok(checks);
        }
        let declared = |what, yes: bool| Check { what, ok: yes.then_some(true), detail: String::new() };
        checks.push(declared("resume", def.resume.is_some()));
        checks.push(declared("history", def.transcript.is_some()));
        std::thread::scope(|s| {
            let quota = s.spawn(|| match quota::read(&def, None) {
                Ok(Some(q)) => check("quota", Ok(describe(&q))),
                Ok(None) => absent("quota"),
                Err(e) => check("quota", Err(e)),
            });
            let completion = s.spawn(|| {
                if def.headless.is_none() {
                    return absent("completion");
                }
                let reg = Registry { agents: [(def.id.clone(), def.clone())].into(), errors: vec![] };
                let before = "def add(a, b):\n    \"\"\"Return the sum.\"\"\"\n";
                let start = Instant::now();
                let answer = completion::complete(
                    &reg,
                    &[(def.id.clone(), None)],
                    Path::new("sum.py"),
                    before,
                    "",
                    &AtomicBool::new(false),
                );
                let detail = |(_, text): (String, String)| format!("{:.1} s: {}", start.elapsed().as_secs_f32(), text.trim());
                check("completion", answer.map(detail))
            });
            let models = s.spawn(|| match check_models(&def) {
                Ok(list) if list.is_empty() => absent("models"),
                r => check("models", r),
            });
            checks.push(models.join().unwrap());
            checks.push(quota.join().unwrap());
            checks.push(completion.join().unwrap());
        });
        Ok(checks)
    })
    .await
}
