//! One continuous conversation, whichever agent is currently carrying it.

use crate::agent::{AgentDef, Discover, LaunchRequest, Level, Registry, RuleEvent};
use crate::handoff::{self, Message, Role};
use crate::quota::{self, QuotaStatus};
use crate::relay::{Action, Reason, Relay, Slot};
use crate::session::{Output, Session, Size};
use crate::transcript::{Discovery, Event, Found, Tail};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use regex::{Regex, RegexSet};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

const QUOTA_POLL: Duration = Duration::from_secs(60);
/// Leaves the menu time to redraw.
const TRUST_RETRY: Duration = Duration::from_millis(600);
/// Agents animate their screen while they work: this long without a change, the turn was interrupted.
const SILENCE: Duration = Duration::from_secs(60);
/// The same, for an agent whose transcript does not tell when a turn ends.
const SILENCE_UNTRACKED: Duration = Duration::from_secs(3);
/// The screen of an agent that waits for its user no longer changes.
const SETTLED: Duration = Duration::from_millis(500);
/// A resumed session that fails this early was refused by the agent.
const RESUME_FAILURE: Duration = Duration::from_secs(15);

pub struct Config {
    pub cwd: PathBuf,
    /// `(agent, model)`, preferred first.
    pub chain: Vec<(String, Option<String>)>,
    pub handoff_dir: PathBuf,
    pub size: Size,
    pub headless: bool,
    /// The user approved this directory: answer the agents' trust question for them.
    pub trusted: bool,
}

#[derive(Debug, Clone)]
pub enum Update {
    Started { agent: String, reason: Reason, resumed: bool },
    Skipped { agent: String, why: String },
    SessionId { agent: String, id: String },
    Message(Message),
    TurnEnd { agent: String },
    /// The agent asks whether the directory is trusted and only the user may answer.
    TrustNeeded { agent: String },
    Exhausted { agent: String, until: DateTime<Utc> },
    Waiting { until: DateTime<Utc> },
    /// The user started over inside the agent: what was said before no longer counts.
    Cleared,
    Exited { agent: String },
    /// The user's choice of model is applied.
    Model(Option<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum State {
    Starting,
    Working,
    Idle,
    /// The agent's trust question is on screen.
    Trust,
    /// Every agent is exhausted.
    Waiting { until: DateTime<Utc> },
    Exited,
}

/// What is needed, with the messages, to continue after the application was closed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub slots: Vec<SavedSlot>,
    pub unfinished: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSlot {
    pub agent: String,
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub seen: usize,
    pub blocked_until: Option<DateTime<Utc>>,
}

impl Saved {
    pub fn new(chain: impl IntoIterator<Item = (String, Option<String>)>) -> Self {
        let slot = |(agent, model)| SavedSlot { agent, model, session_id: None, seen: 0, blocked_until: None };
        Self { slots: chain.into_iter().map(slot).collect(), unfinished: false }
    }
}

/// Called just before an agent takes the terminal over.
pub type OnStart = Box<dyn Fn(&AgentDef, Reason) + Send>;

/// What a slot keeps between two stints.
#[derive(Default, Clone)]
struct Past {
    session_id: Option<String>,
    /// Number of messages this agent already knows.
    seen: usize,
}

struct Live {
    session: Session,
    discovery: Option<Discovery>,
    tail: Option<Tail>,
    patterns: RegexSet,
    last_screen: String,
    quota: Option<Receiver<Option<QuotaStatus>>>,
    next_quota: Instant,
    next_confirm: Instant,
    trust: Option<TrustMenu>,
    resumed: bool,
    started: Instant,
    last_output: Arc<Mutex<Instant>>,
    /// Cleared when another agent takes over: late output must not land on its screen.
    shown: Arc<AtomicBool>,
}

struct TrustMenu {
    pattern: Regex,
    selected: Regex,
    next_try: Instant,
    reported: bool,
}

pub struct Conversation {
    reg: Registry,
    cfg: Config,
    relay: Relay,
    past: Vec<Past>,
    messages: Vec<Message>,
    first_prompt: Option<String>,
    unfinished: bool,
    live: Option<Live>,
    waiting: Option<DateTime<Utc>>,
    closed: bool,
    out: Output,
    on_start: Option<OnStart>,
    /// The model asked for during a turn.
    wanted: Option<Option<String>>,
    keys: VecDeque<String>,
}

impl Conversation {
    pub fn new(reg: Registry, cfg: Config, first_prompt: Option<String>, out: Output) -> Result<Self> {
        anyhow::ensure!(!cfg.chain.is_empty(), "no agent selected");
        let slot = |(agent, model): &(String, Option<String>)| -> Result<Slot> {
            let retry = reg.get(agent)?.quota.as_ref().map_or(1800, |q| q.retry_after_secs);
            Ok(Slot {
                agent: agent.clone(),
                model: model.clone(),
                retry_after: chrono::Duration::seconds(retry as i64),
                blocked_until: None,
            })
        };
        let slots = cfg.chain.iter().map(slot).collect::<Result<Vec<_>>>()?;
        Ok(Self {
            past: vec![Past::default(); slots.len()],
            relay: Relay::new(slots),
            reg,
            cfg,
            messages: vec![],
            first_prompt,
            unfinished: false,
            live: None,
            waiting: None,
            closed: false,
            out,
            on_start: None,
            wanted: None,
            keys: VecDeque::new(),
        })
    }

    /// `cfg.chain` is replaced by the saved one, minus the agents that no longer exist.
    pub fn restore(reg: Registry, mut cfg: Config, saved: Saved, messages: Vec<Message>, out: Output) -> Result<Self> {
        let slots: Vec<_> = saved.slots.into_iter().filter(|s| reg.agents.contains_key(&s.agent)).collect();
        cfg.chain = slots.iter().map(|s| (s.agent.clone(), s.model.clone())).collect();
        let mut conv = Self::new(reg, cfg, None, out)?;
        for (i, s) in slots.into_iter().enumerate() {
            // An agent does not save a session in which nothing was said.
            let empty = messages.is_empty() && conv.def(i).transcript.is_some();
            conv.past[i] = Past { session_id: s.session_id.filter(|_| !empty), seen: s.seen };
            conv.relay.slots[i].blocked_until = s.blocked_until;
        }
        conv.messages = messages;
        conv.unfinished = saved.unfinished;
        Ok(conv)
    }

    pub fn saved(&self) -> Saved {
        let slot = |(i, s): (usize, &Slot)| SavedSlot {
            agent: s.agent.clone(),
            model: s.model.clone(),
            session_id: self.past[i].session_id.clone(),
            seen: if self.relay.active() == Some(i) { self.messages.len() } else { self.past[i].seen },
            blocked_until: s.blocked_until,
        };
        Saved { slots: self.relay.slots.iter().enumerate().map(slot).collect(), unfinished: self.unfinished }
    }

    pub fn on_start(&mut self, f: OnStart) {
        self.on_start = Some(f);
    }

    pub fn state(&self) -> State {
        match (&self.live, self.waiting) {
            _ if self.closed => State::Exited,
            (_, Some(until)) => State::Waiting { until },
            (None, _) => State::Starting,
            (Some(l), _) if l.trust.as_ref().is_some_and(|t| t.reported) => State::Trust,
            _ if self.relay.working() => State::Working,
            _ => State::Idle,
        }
    }

    /// The agent that is running, or the last one that did.
    pub fn active(&self) -> Option<&AgentDef> {
        self.relay.active().map(|slot| self.def(slot))
    }

    pub fn resize(&mut self, size: Size) -> Result<()> {
        self.cfg.size = size;
        self.session().map_or(Ok(()), |s| s.resize(size))
    }

    pub fn session(&self) -> Option<&Session> {
        self.live.as_ref().map(|l| &l.session)
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    /// Keyboard input from the user.
    pub fn input(&mut self, bytes: &[u8]) -> Result<()> {
        // Escape sequences are often sent by the terminal itself (focus, replies to queries).
        if !bytes.starts_with(b"\x1b") {
            self.relay.set_typing(true);
        }
        self.session().context("no agent is running")?.write(bytes)
    }

    /// For tests and for a manual "switch agent" button.
    pub fn force_exhausted(&mut self, until: Option<DateTime<Utc>>) -> Vec<Update> {
        let mut updates = vec![];
        self.on_exhausted(until, &mut updates);
        updates
    }

    /// Call regularly (about every 200 ms). Blocks only while a new agent is being chosen.
    pub fn step(&mut self) -> Result<Vec<Update>> {
        let mut updates = vec![];
        if self.closed {
            return Ok(updates);
        }
        self.watch(&mut updates);
        self.type_keys()?;
        self.apply_model(&mut updates);
        while !self.closed {
            let now = Utc::now();
            match self.relay.next(now) {
                None => break,
                Some(Action::Wait { until }) => {
                    if self.waiting != Some(until) {
                        self.waiting = Some(until);
                        updates.push(Update::Waiting { until });
                    }
                    break;
                }
                Some(Action::Start { slot, reason }) => {
                    self.waiting = None;
                    if let Err(why) = self.try_start(slot, reason, &mut updates) {
                        // Never leave the running agent for one that does not start.
                        self.relay.block(slot, why.until, now);
                        updates.push(Update::Skipped { agent: self.agent(slot), why: why.text });
                    }
                }
            }
        }
        Ok(updates)
    }

    fn agent(&self, slot: usize) -> String {
        self.relay.slots[slot].agent.clone()
    }

    fn def(&self, slot: usize) -> &AgentDef {
        &self.reg.agents[&self.relay.slots[slot].agent]
    }

    /// The model of a slot, as its agent calls it. A slot without a choice takes the level of the first one that
    /// has a choice: the agent that takes over works with an equivalent model.
    fn model(&self, slot: usize) -> Option<String> {
        let own = self.relay.slots[slot].model.as_deref();
        let first = || self.relay.slots.iter().enumerate().find_map(|(i, s)| Some((i, s.model.as_deref()?)));
        let level = || first().and_then(|(i, m)| self.def(i).level_of(m)).map(Level::name);
        self.def(slot).model(own.or_else(level))
    }

    /// What the user chose for the agent that runs: a level, a name, or nothing.
    pub fn chosen_model(&self) -> Option<String> {
        let slot = self.relay.active().unwrap_or(0);
        let model = self.relay.slots[slot].model.clone();
        model.or_else(|| {
            let name = self.model(slot)?;
            self.def(slot).level_of(&name).map(|l| l.name().into())
        })
    }

    /// Applies at the end of the current turn. A level is kept by the agents that take over.
    pub fn set_model(&mut self, wanted: Option<String>) {
        self.wanted = Some(wanted.filter(|w| !w.is_empty()));
    }

    fn apply_model(&mut self, updates: &mut Vec<Update>) {
        let busy = self.relay.working() || self.state() == State::Trust;
        let slot = self.relay.active().unwrap_or(0);
        // Keys typed while the agent still draws its screen would be lost.
        let typed = !self.def(slot).models.switch.is_empty();
        let settled = self.live.as_ref().is_none_or(|l| l.last_output.lock().unwrap().elapsed() > SETTLED);
        if busy || (typed && !settled) {
            return;
        }
        let Some(wanted) = self.wanted.take() else { return };
        let before = self.model(slot);
        let level = wanted.as_deref().map(|w| self.def(slot).level_of(w));
        if level != Some(None) {
            let level = level.flatten().map(|l| l.name().to_owned());
            self.relay.slots.iter_mut().for_each(|s| s.model = level.clone());
        }
        self.relay.slots[slot].model = wanted;
        updates.push(Update::Model(self.chosen_model()));
        let after = self.model(slot);
        if before == after || self.live.is_none() {
            return;
        }
        let keys = self.def(slot).models.switch.clone();
        if let (Some(model), false) = (&after, keys.is_empty()) {
            self.keys = keys.iter().map(|k| k.replace("{model}", model)).collect();
            return;
        }
        self.stop_live();
        // An agent does not save a session in which nothing was said.
        if self.messages.is_empty() && self.def(slot).transcript.is_some() {
            self.past[slot] = Past::default();
        }
        self.past[slot].seen = self.messages.len();
        self.relay.stopped();
    }

    /// One sequence per step: sent together, agents take them for pasted text.
    fn type_keys(&mut self) -> Result<()> {
        let Some(keys) = self.keys.pop_front() else { return Ok(()) };
        self.session().map_or(Ok(()), |s| s.write(keys.as_bytes()))
    }

    fn try_start(&mut self, slot: usize, reason: Reason, updates: &mut Vec<Update>) -> Result<(), Refusal> {
        let def = self.def(slot).clone();
        let model = self.model(slot);
        // An unreadable quota does not prevent a start: the limit will show up by itself.
        if let Ok(Some(q)) = quota::read(&def, model.as_deref())
            && q.exhausted
        {
            return Err(Refusal { text: "quota exhausted".into(), until: q.resets_at });
        }
        let past = self.past[slot].clone();
        let resume = past.session_id.is_some() && def.resume.is_some();
        let (prompt, working) = if self.messages.is_empty() {
            (self.first_prompt.clone(), self.first_prompt.is_some())
        } else if reason == Reason::First && resume && past.seen >= self.messages.len() {
            (None, false)
        } else {
            let from = if resume { past.seen.min(self.messages.len()) } else { 0 };
            let text = handoff::render(&self.cfg.cwd, &self.messages[from..], self.unfinished);
            let (_, prompt) = handoff::write(&self.cfg.handoff_dir, &text, self.unfinished)?;
            (Some(prompt), true)
        };
        let session_id = if resume {
            past.session_id
        } else {
            (!def.launch.session_args.is_empty()).then(|| uuid::Uuid::new_v4().to_string())
        };
        std::fs::create_dir_all(&self.cfg.handoff_dir).map_err(anyhow::Error::from)?;
        let log = self.cfg.handoff_dir.join(format!("{}.log", uuid::Uuid::new_v4()));
        let follow = matches!(&def.discover, Some(Discover::Log(d)) if d.follow);
        // Forward slashes work everywhere, and need no escaping in an argument that is itself JSON.
        let log_text = log.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
        let log_file = (follow || session_id.is_none()).then_some(log_text);
        let argv = def.argv(&LaunchRequest { model, prompt, session_id: session_id.clone(), resume, log_file })?;
        let tail = |id: &str, resumed| def.transcript.as_ref().map(|t| Tail::new(t, id, resumed));
        let new_tail = session_id.as_deref().and_then(|id| tail(id, resume));
        let discovery = match (&session_id, &def.discover) {
            (id, Some(d)) if follow || id.is_none() => Some(Discovery::before_launch(d, &self.cfg.cwd, &log)?),
            _ => None,
        };
        let patterns = def.quota.as_ref().map(|q| q.exhausted_patterns.clone()).unwrap_or_default();
        let patterns = RegexSet::new(patterns).map_err(anyhow::Error::from)?;
        let trust = match &def.trust {
            Some(t) => Some(TrustMenu {
                pattern: Regex::new(&t.pattern).map_err(anyhow::Error::from)?,
                selected: Regex::new(&t.selected).map_err(anyhow::Error::from)?,
                next_try: Instant::now(),
                reported: false,
            }),
            None => None,
        };

        // Two agents must not write to the worktree at the same time.
        self.stop_live();
        if let Some(f) = &self.on_start {
            f(&def, reason);
        }
        let (shown, last_output) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Instant::now())));
        let (shown2, last2, out) = (shown.clone(), last_output.clone(), self.out.clone());
        let out: Output = Arc::new(move |bytes| {
            *last2.lock().unwrap() = Instant::now();
            if shown2.load(Ordering::Acquire) {
                out(bytes);
            }
        });
        let session = Session::spawn(&def, &argv, &self.cfg.cwd, self.cfg.size, self.cfg.headless, out);
        let session = match session {
            Ok(s) => s,
            Err(e) => {
                if let Some(active) = self.relay.active() {
                    self.past[active].seen = self.messages.len();
                }
                return Err(e.into());
            }
        };
        if let Some(active) = self.relay.active() {
            self.past[active].seen = self.messages.len();
        }
        self.past[slot].session_id = session_id.clone();
        self.live = Some(Live {
            session,
            discovery,
            tail: new_tail,
            patterns,
            last_screen: String::new(),
            quota: None,
            next_quota: Instant::now() + QUOTA_POLL,
            next_confirm: Instant::now(),
            trust,
            resumed: resume,
            started: Instant::now(),
            last_output,
            shown,
        });
        self.relay.started(slot, working);
        updates.push(Update::Started { agent: def.id.clone(), reason, resumed: resume });
        if let Some(id) = session_id {
            updates.push(Update::SessionId { agent: def.id, id });
        }
        Ok(())
    }

    fn watch(&mut self, updates: &mut Vec<Update>) {
        let (Some(slot), Some(mut live)) = (self.relay.active(), self.live.take()) else { return };
        let def = self.def(slot).clone();
        let model = self.model(slot);

        let current = self.past[slot].session_id.clone();
        if let Some(Found { id, known }) = live.discovery.as_mut().and_then(Discovery::poll)
            && current.as_deref() != Some(&*id)
        {
            if current.is_some() {
                self.messages.clear();
                self.past.fill(Past::default());
                self.unfinished = false;
                self.relay.turn_ended();
                updates.push(Update::Cleared);
            }
            live.discovery = live.discovery.filter(Discovery::follows);
            live.tail = def.transcript.as_ref().map(|t| Tail::new(t, &id, known));
            self.past[slot].session_id = Some(id.clone());
            updates.push(Update::SessionId { agent: def.id.clone(), id });
        }

        let mut exhausted = None;
        let events = live.tail.as_mut().map(Tail::poll).unwrap_or_default();
        if !events.is_empty() {
            live.trust = None; // from now on the same words can only be a quote
        }
        self.watch_trust(&def, &mut live, updates);
        for event in events {
            let (role, text) = match event {
                Event::User(t) => {
                    self.relay.turn_started();
                    self.unfinished = true;
                    (Role::User, t)
                }
                Event::Assistant(t) => {
                    self.relay.set_working(true);
                    (Role::Assistant, t)
                }
                Event::TurnEnd => {
                    self.relay.turn_ended();
                    self.unfinished = false;
                    updates.push(Update::TurnEnd { agent: def.id.clone() });
                    continue;
                }
                Event::Exhausted { resets_at } => {
                    exhausted = Some(resets_at);
                    break;
                }
            };
            // Our own handoff prompts are not part of the conversation.
            if role == Role::User && text.contains(&*self.cfg.handoff_dir.to_string_lossy()) {
                continue;
            }
            let message = Message { role, agent: def.id.clone(), text };
            self.messages.push(message.clone());
            updates.push(Update::Message(message));
        }

        if exhausted.is_none() {
            exhausted = self.watch_quota(&def, model, &mut live);
        }
        let tracked = def.transcript.iter().flat_map(|t| &t.rules).any(|r| r.event == RuleEvent::TurnEnd);
        let silence = live.last_output.lock().unwrap().elapsed();
        if !tracked {
            self.relay.set_working(silence < SILENCE_UNTRACKED);
        } else if silence > SILENCE {
            self.relay.set_working(false);
        }

        if exhausted.is_none() && live.session.exited() {
            if live.resumed && live.session.failed() && live.started.elapsed() < RESUME_FAILURE {
                // Start over in a new session, with what we know of the conversation.
                self.past[slot] = Past::default();
                self.relay.stopped();
                return;
            }
            self.closed = true;
            updates.push(Update::Exited { agent: def.id });
            return;
        }
        self.live = Some(live);
        if let Some(until) = exhausted {
            self.on_exhausted(until, updates);
        }
    }

    fn watch_trust(&self, def: &AgentDef, live: &mut Live, updates: &mut Vec<Update>) {
        let (Some(menu), Some(keys)) = (&mut live.trust, &def.trust) else { return };
        if Instant::now() < menu.next_try {
            return;
        }
        let screen = live.session.screen_text();
        if !menu.pattern.is_match(&screen) {
            menu.reported = false;
            return;
        }
        if self.cfg.trusted {
            // One key at a time, checking the highlighted choice: the default may be "exit".
            let key = if menu.selected.is_match(&screen) { &keys.accept } else { &keys.next };
            let _ = live.session.write(key.as_bytes());
            menu.next_try = Instant::now() + TRUST_RETRY;
        } else if !menu.reported {
            menu.reported = true;
            updates.push(Update::TrustNeeded { agent: def.id.clone() });
        }
    }

    /// `Some(reset time)` once the agent is known to be exhausted.
    fn watch_quota(&self, def: &AgentDef, model: Option<String>, live: &mut Live) -> Option<Option<DateTime<Utc>>> {
        let q = def.quota.as_ref()?;
        let has_command = !q.command.is_empty();
        if let Some(rx) = &live.quota {
            match rx.try_recv() {
                Ok(Some(s)) if s.exhausted => return Some(s.resets_at),
                Err(TryRecvError::Empty) => return None,
                _ => live.quota = None,
            }
        }
        let screen = live.session.screen_text();
        let seen = screen != live.last_screen && live.patterns.is_match(&screen);
        live.last_screen = screen;
        if seen && !has_command {
            let re = q.reset_pattern.as_ref().and_then(|p| Regex::new(p).ok());
            let reset = re.and_then(|re| re.captures(&live.last_screen)?.name("reset").map(|m| m.as_str().to_owned()));
            return Some(reset.and_then(|r| quota::parse_reset(&r, Utc::now())));
        }
        // A transcript that reports limits is more reliable than polling.
        let reported = def.transcript.iter().flat_map(|t| &t.rules).any(|r| r.event == RuleEvent::Exhausted);
        let due = !reported && self.relay.working() && Instant::now() >= live.next_quota;
        // The agent may merely be quoting the message, so the command has the last word.
        if has_command && (due || (seen && Instant::now() >= live.next_confirm)) {
            live.next_quota = Instant::now() + QUOTA_POLL;
            live.next_confirm = live.next_quota;
            let (tx, rx) = channel();
            let def = def.clone();
            std::thread::spawn(move || tx.send(quota::read(&def, model.as_deref()).ok().flatten()));
            live.quota = Some(rx);
        }
        None
    }

    fn stop_live(&mut self) {
        self.keys.clear();
        if let Some(live) = self.live.take() {
            live.shown.store(false, Ordering::Release);
        }
    }

    fn on_exhausted(&mut self, until: Option<DateTime<Utc>>, updates: &mut Vec<Update>) {
        let Some(slot) = self.relay.active() else { return };
        self.stop_live();
        self.past[slot].seen = self.messages.len();
        self.relay.exhausted(until, Utc::now());
        let until = self.relay.slots[slot].blocked_until.unwrap_or_else(Utc::now);
        updates.push(Update::Exhausted { agent: self.agent(slot), until });
    }
}

struct Refusal {
    text: String,
    until: Option<DateTime<Utc>>,
}

impl From<anyhow::Error> for Refusal {
    fn from(e: anyhow::Error) -> Self {
        Self { text: format!("{e:#}"), until: None }
    }
}
