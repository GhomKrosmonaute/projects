//! Whole relay with fake agents, defined only through the public TOML format.
#![cfg(unix)]

use ghom_core::agent::{AgentDef, Registry};
use ghom_core::conversation::{Config, Conversation, Update};
use ghom_core::session::Size;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Writes its transcript like a real agent, then stays open. `$1` is the session id, `$3` the prompt.
fn fake(dir: &Path, id: &str, body: &str, quota: &str) -> AgentDef {
    let script = dir.join(format!("{id}.sh"));
    let log = dir.join(format!("{id}-$1.jsonl"));
    let source = format!(
        "log={}\nprintf '{{\"t\":\"user\",\"x\":\"%s\"}}\\n' \"$3\" >> $log\n{body}\nsleep 60\n",
        log.display()
    );
    std::fs::write(&script, source).unwrap();
    let toml = format!(
        r#"
schema = 1
id = "{id}"
name = "{id}"
[launch]
command = ["sh", "{script}"]
session_args = ["{{session_id}}"]
prompt_args = ["{{prompt}}"]
skip_permissions_args = []
[resume]
args = ["{{session_id}}"]
[transcript]
glob = "{dir}/{id}-{{session_id}}.jsonl"
rules = [
  {{ event = "user", when = {{ "/t" = "user" }}, text = "/x" }},
  {{ event = "assistant", when = {{ "/t" = "say" }}, text = "/x" }},
  {{ event = "turn_end", when = {{ "/t" = "end" }} }},
]
[quota]
{quota}
"#,
        script = script.display(),
        dir = dir.display()
    );
    // The skip-permissions argument is $2.
    let toml = toml.replace("skip_permissions_args = []", "skip_permissions_args = [\"-y\"]");
    AgentDef::parse(&toml).unwrap()
}

fn run(defs: Vec<AgentDef>, dir: &Path, trusted: bool, until: impl Fn(&[Update]) -> bool) -> Vec<Update> {
    let mut reg = Registry::default();
    let chain = defs.iter().map(|d| (d.id.clone(), None)).collect();
    reg.agents.extend(defs.into_iter().map(|d| (d.id.clone(), d)));
    let cfg = Config {
        cwd: dir.into(),
        chain,
        handoff_dir: dir.join("handoffs"),
        size: Size { rows: 24, cols: 80 },
        headless: true,
        trusted,
    };
    let mut conv = Conversation::new(reg, cfg, Some("fix the bug".into()), Arc::new(|_| {})).unwrap();
    let (mut all, start) = (vec![], Instant::now());
    while !until(&all) {
        assert!(start.elapsed() < Duration::from_secs(15), "stuck: {all:#?}");
        all.extend(conv.step().unwrap());
        std::thread::sleep(Duration::from_millis(30));
    }
    all
}

fn starts(updates: &[Update]) -> Vec<String> {
    let start = |u: &Update| match u {
        Update::Started { agent, reason, resumed } => Some(format!("{agent} {reason:?} {resumed}")),
        _ => None,
    };
    updates.iter().filter_map(start).collect()
}

const SAY: &str = r#"printf '{"t":"say","x":"half done"}\n' >> $log"#;
const END: &str = r#"printf '{"t":"end"}\n' >> $log"#;

#[test]
fn exhausted_agent_is_relayed_then_comes_back() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let limit = format!("{SAY}\nsleep 0.3\n[ -e {0}/again ] || echo 'usage limit reached'\ntouch {0}/again", dir.display());
    let a = fake(dir, "a", &limit, "exhausted_patterns = ['usage limit reached']\nretry_after_secs = 1");
    let b = fake(dir, "b", &format!("sleep 1.5\n{SAY}\n{END}"), "");
    let all = run(vec![a, b], dir, false, |u| starts(u).len() == 3);
    assert_eq!(starts(&all), ["a First false", "b Relay false", "a Return true"]);

    let mut files: Vec<_> = std::fs::read_dir(dir.join("handoffs")).unwrap().flatten().collect();
    files.sort_by_key(|f| f.metadata().unwrap().modified().unwrap());
    let read = |i: usize| std::fs::read_to_string(files[i].path()).unwrap();
    assert!(read(0).contains("UNFINISHED") && read(0).contains("fix the bug") && read(0).contains("half done"));
    assert!(read(1).contains("completed") && !read(1).contains("### User"), "only what happened meanwhile");
}

#[test]
fn already_exhausted_agents_are_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let quota = r#"command = ["echo", '{"exhausted":true,"resets_at":"2999-01-01T00:00:00Z"}']"#;
    let all = run(vec![fake(dir, "a", END, quota), fake(dir, "b", END, "")], dir, false, |u| !starts(u).is_empty());
    assert_eq!(starts(&all), ["b First false"]);

    let all = run(vec![fake(dir, "a", END, quota)], dir, false, |u| u.iter().any(|u| matches!(u, Update::Waiting { .. })));
    assert!(starts(&all).is_empty());
}

#[test]
fn session_id_is_read_from_the_log() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    // $1 is the skip-permissions argument, $2 the log file.
    let mut a = fake(dir, "a", END, "");
    let body = format!("echo 'Created conversation abc-1' > \"$2\"\nlog={}/a-abc-1.jsonl\n{SAY}\n{END}\nsleep 60\n", dir.display());
    std::fs::write(dir.join("a.sh"), body).unwrap();
    a.launch.session_args.clear();
    a.discover = Some(toml::from_str("log_args = ['{log_file}']\npattern = 'conversation (?P<id>\\S+)'").unwrap());
    let all = run(vec![a], dir, false, |u| u.iter().any(|u| matches!(u, Update::TurnEnd { .. })));
    assert!(all.iter().any(|u| matches!(u, Update::SessionId { id, .. } if id == "abc-1")));
}

#[test]
fn trust_menu_is_answered_only_when_approved() {
    let menu = r#"i=0
stty -icanon -echo
while :; do
  if [ $i = 0 ]; then printf '\033[2J\033[HTrust?\r\n> No\r\n  Yes'; else printf '\033[2J\033[HTrust?\r\n  No\r\n> Yes'; fi
  k=$(dd bs=1 count=1 2>/dev/null)
  case "$k" in n) i=1;; y) [ $i = 1 ] && break; exit 1;; esac
done
"#;
    for trusted in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let mut a = fake(tmp.path(), "a", END, "");
        let script = tmp.path().join("a.sh");
        let source = std::fs::read_to_string(&script).unwrap();
        std::fs::write(&script, format!("{menu}{source}")).unwrap();
        let toml = "pattern = 'Trust\\?'\nselected = '> Yes'\nnext = 'n'\naccept = 'y'";
        a.trust = Some(toml::from_str(toml).unwrap());
        let done = |u: &Update| matches!(u, Update::TurnEnd { .. } | Update::TrustNeeded { .. } | Update::Exited { .. });
        let all = run(vec![a], tmp.path(), trusted, |u| u.iter().any(done));
        let last = all.iter().find(|u| done(u)).unwrap();
        assert_eq!(matches!(last, Update::TurnEnd { .. }), trusted, "{all:#?}");
        assert_eq!(matches!(last, Update::TrustNeeded { .. }), !trusted, "{all:#?}");
    }
}

fn conv_config(dir: &Path) -> Config {
    Config {
        cwd: dir.into(),
        chain: vec![],
        handoff_dir: dir.join("handoffs"),
        size: Size { rows: 24, cols: 80 },
        headless: true,
        trusted: false,
    }
}

fn step_until(conv: &mut Conversation, until: impl Fn(&[Update]) -> bool) -> Vec<Update> {
    let (mut all, start) = (vec![], Instant::now());
    while !until(&all) {
        assert!(start.elapsed() < Duration::from_secs(15), "stuck: {all:#?}");
        all.extend(conv.step().unwrap());
        std::thread::sleep(Duration::from_millis(30));
    }
    all
}

#[test]
fn reopening_resumes_without_a_prompt() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let registry = |body: &str| {
        let mut reg = Registry::default();
        reg.agents.insert("a".into(), fake(dir, "a", body, ""));
        reg
    };
    let ended = |u: &[Update]| u.iter().any(|u| matches!(u, Update::TurnEnd { .. }));
    let reg = registry(&format!("{SAY}\n{END}"));
    let cfg = Config { chain: vec![("a".into(), None)], ..conv_config(dir) };
    let mut conv = Conversation::new(reg, cfg, Some("fix the bug".into()), Arc::new(|_| {})).unwrap();
    let all = step_until(&mut conv, ended);
    let messages: Vec<_> = all.iter().filter_map(|u| if let Update::Message(m) = u { Some(m.clone()) } else { None }).collect();
    let saved = conv.saved();
    assert_eq!((messages.len(), saved.slots[0].seen), (2, 2));
    drop(conv);

    let args = format!("printf '%s|' \"$#\" \"$1\" > {}/args", dir.display());
    let mut conv = Conversation::restore(registry(&args), conv_config(dir), saved.clone(), messages.clone(), Arc::new(|_| {})).unwrap();
    let all = step_until(&mut conv, |u| !starts(u).is_empty());
    assert_eq!(starts(&all), ["a First true"]);
    std::thread::sleep(Duration::from_millis(300));
    let id = saved.slots[0].session_id.clone().unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("args")).unwrap(), format!("2|{id}|"), "no prompt");
    drop(conv);

    // The agent refuses the old session: a new one starts with the handoff.
    let refuse = format!("[ $1 = {id} ] && exit 1");
    let mut conv = Conversation::restore(registry(&refuse), conv_config(dir), saved, messages, Arc::new(|_| {})).unwrap();
    let all = step_until(&mut conv, |u| starts(u).len() == 2);
    assert_eq!(starts(&all), ["a First true", "a First false"]);
}

#[test]
fn a_session_changed_inside_the_agent_is_followed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut a = fake(dir, "a", END, "");
    // Arguments: session id, -y, log file.
    let body = format!(
        "echo id=$1. >> \"$3\"\nlog={0}/a-$1.jsonl\n{SAY}\n{END}\nsleep 0.5\necho id=new. >> \"$3\"\nlog={0}/a-new.jsonl\n{SAY}\n{END}\nsleep 60\n",
        dir.display()
    );
    std::fs::write(dir.join("a.sh"), body).unwrap();
    a.discover = Some(toml::from_str("follow = true\nlog_args = ['{log_file}']\npattern = 'id=(?P<id>[^.]+)'").unwrap());
    let mut reg = Registry::default();
    reg.agents.insert("a".into(), a);
    let cfg = Config { chain: vec![("a".into(), None)], ..conv_config(dir) };
    let mut conv = Conversation::new(reg, cfg, None, Arc::new(|_| {})).unwrap();
    step_until(&mut conv, |u| u.iter().filter(|u| matches!(u, Update::TurnEnd { .. })).count() == 2);
    let saved = conv.saved();
    assert_eq!((saved.slots[0].session_id.as_deref(), saved.slots[0].seen), (Some("new"), 1), "only what follows the change");
}

/// Two agents that write the model they were given, `$1` being the session id.
fn with_models(dir: &Path, switch: &str) -> Registry {
    let mut reg = Registry::default();
    for id in ["a", "b"] {
        let body = format!("echo \"$*\" >> {}/{id}.args\n{END}\ncat > {}/{id}.keys", dir.display(), dir.display());
        let mut def = fake(dir, id, &body, "");
        def.launch.model_args = vec!["--model={model}".into()];
        let models = format!("low = '{id}-small'\nhigh = '{id}-big'\nswitch = [{switch}]");
        def.models = toml::from_str(&models).unwrap();
        reg.agents.insert(id.into(), def);
    }
    reg
}

fn last_args(dir: &Path, id: &str) -> String {
    std::thread::sleep(Duration::from_millis(300));
    let all = std::fs::read_to_string(dir.join(format!("{id}.args"))).unwrap();
    all.lines().last().unwrap().split(' ').filter(|a| a.starts_with("--model")).collect()
}

fn chain(model: &str) -> Vec<(String, Option<String>)> {
    vec![("a".into(), Some(model.into())), ("b".into(), None)]
}

#[test]
fn the_next_agent_takes_an_equivalent_model() {
    // By level, by the agent's own name for it, or unknown: the next agent's default.
    for (model, a, b) in [("high", "a-big", "b-big"), ("a-small", "a-small", "b-small"), ("other", "other", "")] {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = Config { chain: chain(model), ..conv_config(tmp.path()) };
        let reg = with_models(tmp.path(), "");
        let mut conv = Conversation::new(reg, cfg, Some("go".into()), Arc::new(|_| {})).unwrap();
        step_until(&mut conv, |u| u.iter().any(|u| matches!(u, Update::TurnEnd { .. })));
        assert_eq!(last_args(tmp.path(), "a"), format!("--model={a}"));
        conv.force_exhausted(None);
        step_until(&mut conv, |u| starts(u) == ["b Relay false"]);
        let expected = if b.is_empty() { String::new() } else { format!("--model={b}") };
        assert_eq!(last_args(tmp.path(), "b"), expected);
    }
}

#[test]
fn changing_the_model_resumes_the_session() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config { chain: chain("low"), ..conv_config(tmp.path()) };
    let mut conv = Conversation::new(with_models(tmp.path(), ""), cfg, Some("go".into()), Arc::new(|_| {})).unwrap();
    step_until(&mut conv, |u| u.iter().any(|u| matches!(u, Update::TurnEnd { .. })));
    conv.set_model(Some("high".into()));
    step_until(&mut conv, |u| starts(u) == ["a First true"]);
    assert_eq!(last_args(tmp.path(), "a"), "--model=a-big");
    assert_eq!(conv.chosen_model().as_deref(), Some("high"));
    assert!(conv.saved().slots.iter().all(|s| s.model.as_deref() == Some("high")));
}

#[test]
fn changing_the_model_types_in_an_agent_that_can() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config { chain: chain("low"), ..conv_config(tmp.path()) };
    let reg = with_models(tmp.path(), r#""/model {model}", "\r""#);
    let mut conv = Conversation::new(reg, cfg, Some("go".into()), Arc::new(|_| {})).unwrap();
    step_until(&mut conv, |u| u.iter().any(|u| matches!(u, Update::TurnEnd { .. })));
    conv.set_model(Some("high".into()));
    let keys = tmp.path().join("a.keys");
    let all = step_until(&mut conv, |_| std::fs::read_to_string(&keys).is_ok_and(|k| k.contains('\n')));
    assert_eq!(std::fs::read_to_string(&keys).unwrap(), "/model a-big\n");
    assert!(starts(&all).is_empty(), "the session goes on");
}
