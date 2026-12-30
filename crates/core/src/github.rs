use crate::git::git;
use crate::process::{RunOptions, run};
use crate::project::remote_key;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repo {
    pub full_name: String,
    pub private: bool,
    pub description: Option<String>,
    /// Same format as `Project::remote`.
    #[serde(default)]
    pub remote: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Account {
    LoggedOut,
    /// `own`: through the login of this application, not through gh.
    Connected { repos: Vec<Repo>, own: bool },
}

/// Public by design: the device flow has no secret.
const CLIENT_ID: &str = "Ov23lic05aQMARJECMPB";
const SCOPE: &str = "repo workflow";

/// What GitHub answers to the start of a login. The user types `user_code` at `verification_uri`.
#[derive(Debug, Clone, Deserialize)]
pub struct Login {
    pub user_code: String,
    pub verification_uri: String,
    device_code: String,
    expires_in: u64,
    interval: u64,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent("ghom-projects")
        .build()
        .into()
}

fn post(url: &str, form: &[(&str, &str)]) -> Result<Value> {
    let mut answer = agent().post(url).header("Accept", "application/json").send_form(form.iter().copied())?;
    answer.body_mut().read_json().context("unexpected answer from GitHub")
}

pub fn start_login() -> Result<Login> {
    start_at("https://github.com")
}

fn start_at(host: &str) -> Result<Login> {
    let answer = post(&format!("{host}/login/device/code"), &[("client_id", CLIENT_ID), ("scope", SCOPE)])?;
    serde_json::from_value(answer.clone()).with_context(|| format!("GitHub refused the login: {answer}"))
}

/// Waits until the user has accepted, then keeps the token in the system keyring.
pub fn finish_login(login: &Login, cancel: &AtomicBool) -> Result<()> {
    keyring()?.set_password(&wait_at("https://github.com", login, cancel)?).context("the system keyring refused the token")
}

fn wait_at(host: &str, login: &Login, cancel: &AtomicBool) -> Result<String> {
    let end = Instant::now() + Duration::from_secs(login.expires_in);
    let mut interval = login.interval;
    loop {
        let next = Instant::now() + Duration::from_secs(interval);
        while Instant::now() < next {
            ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
            std::thread::sleep(Duration::from_millis(100));
        }
        ensure!(Instant::now() < end, "the code has expired");
        let form = [
            ("client_id", CLIENT_ID),
            ("device_code", &login.device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ];
        // A network failure must not lose a code the user may be typing.
        let Ok(answer) = post(&format!("{host}/login/oauth/access_token"), &form) else { continue };
        if let Some(token) = answer["access_token"].as_str() {
            return Ok(token.to_owned());
        }
        match answer["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval = answer["interval"].as_u64().unwrap_or(interval + 5),
            Some("expired_token") => bail!("the code has expired"),
            Some("access_denied") => bail!("the login was refused on GitHub"),
            _ => bail!("GitHub refused the login: {answer}"),
        }
    }
}

fn keyring() -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("ghom-projects", "github.com")?)
}

/// No token also when this system has no keyring.
fn token() -> Option<String> {
    keyring().ok()?.get_password().ok()
}

pub fn logout() -> Result<()> {
    match keyring()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Lets git use the token for GitHub, after the credential helpers the user has configured.
/// It goes through the environment: arguments are visible to every process.
pub(crate) fn lend_token(cmd: &mut Command) {
    let Some(token) = token() else { return };
    lend(cmd, &token);
}

fn lend(cmd: &mut Command, token: &str) {
    let helper = r#"!f() { test "$1" = get && echo username=x-access-token && echo "password=$GHOM_GITHUB_TOKEN"; }; f"#;
    cmd.env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "credential.https://github.com.helper")
        .env("GIT_CONFIG_VALUE_0", helper)
        .env("GHOM_GITHUB_TOKEN", token);
}

fn gh(args: &[&str], timeout: u64) -> Result<String> {
    let argv: Vec<String> = std::iter::once("gh").chain(args.iter().copied()).map(str::to_owned).collect();
    run(&argv, Duration::from_secs(timeout), RunOptions::default())
}

/// Every repository the user can push to or was invited to, most recently pushed first.
pub fn account() -> Result<Account> {
    if which::which("gh").is_ok() {
        let fields = ".[] | {full_name, private, description}";
        match gh(&["api", "--paginate", "user/repos?per_page=100&sort=pushed", "--jq", fields], 60) {
            Ok(out) => return Ok(Account::Connected { repos: parse(&out)?, own: false }),
            // Logged out or expired session. `gh auth token` cannot tell: it may still print a token.
            Err(e) if e.to_string().contains("gh auth login") => {}
            Err(e) => return Err(e),
        }
    }
    let Some(token) = token() else { return Ok(Account::LoggedOut) };
    match repos_at("https://api.github.com", &token)? {
        Some(repos) => Ok(Account::Connected { repos, own: true }),
        None => {
            logout()?;
            Ok(Account::LoggedOut)
        }
    }
}

/// None when the token is no longer valid.
fn repos_at(host: &str, token: &str) -> Result<Option<Vec<Repo>>> {
    let mut all = Vec::new();
    for page in 1.. {
        let mut answer = agent()
            .get(format!("{host}/user/repos?per_page=100&sort=pushed&page={page}"))
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/vnd.github+json")
            .call()?;
        if answer.status() == 401 {
            return Ok(None);
        }
        ensure!(answer.status().is_success(), "GitHub answered {}", answer.status());
        let repos: Vec<Repo> = answer.body_mut().read_json().context("unexpected answer from GitHub")?;
        let last = repos.len() < 100;
        all.extend(repos.into_iter().map(with_remote));
        if last {
            break;
        }
    }
    Ok(Some(all))
}

fn with_remote(mut repo: Repo) -> Repo {
    repo.remote = remote_key(&format!("https://github.com/{}", repo.full_name));
    repo
}

fn parse(out: &str) -> Result<Vec<Repo>> {
    let parse = |line| Ok(with_remote(serde_json::from_str(line).context("unexpected answer from gh")?));
    out.lines().filter(|l| !l.is_empty()).map(parse).collect()
}

/// Clones into `<workspace>/<repo>` and returns that path.
pub fn clone(full_name: &str, workspace: &Path) -> Result<PathBuf> {
    let valid = |s: &str| {
        !s.is_empty() && !s.starts_with(['-', '.']) && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    let (owner, name) = full_name.split_once('/').context("invalid repository name")?;
    // Names such as ".github" are legitimate, ".." is not.
    ensure!(valid(owner) && valid(name.trim_start_matches('.')), "invalid repository name");
    ensure!(workspace.is_dir(), "{} does not exist", workspace.display());
    let dest = workspace.join(name);
    if dest.exists() {
        bail!("{} already exists", dest.display());
    }
    if token().is_none() && which::which("gh").is_ok() {
        gh(&["repo", "clone", full_name, &dest.to_string_lossy()], 1800)?;
    } else {
        git(workspace, &["clone", &format!("https://github.com/{full_name}"), &dest.to_string_lossy()])?;
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repos_and_bad_names() {
        let repos = parse("{\"full_name\":\"Me/App\",\"private\":true,\"description\":null}\n").unwrap();
        assert_eq!(repos[0].remote.as_deref(), Some("github.com/me/app"));
        let tmp = tempfile::tempdir().unwrap();
        for name in ["a/..", "../b", "a/b/c", "-x/y", "a", "a/--upload-pack=x"] {
            assert!(clone(name, tmp.path()).unwrap_err().to_string().contains("invalid"), "{name}");
        }
    }

    /// Answers the given bodies in order and returns the requests.
    fn server(answers: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let answer = |(status, body): (u16, String)| {
                let (mut stream, _) = listener.accept().unwrap();
                let (mut request, mut buf) = (String::new(), [0; 4096]);
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    request.push_str(&String::from_utf8_lossy(&buf[..n]));
                    let Some((head, body)) = request.split_once("\r\n\r\n") else { continue };
                    let head = head.to_lowercase();
                    let len = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |l| l.parse().unwrap());
                    if body.len() >= len {
                        break;
                    }
                }
                let len = body.len();
                write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n{body}").unwrap();
                request
            };
            answers.into_iter().map(answer).collect()
        });
        (host, seen)
    }

    #[test]
    fn device_login() {
        let ok = |s: &str| (200, s.to_owned());
        let (host, seen) = server(vec![
            ok(r#"{"device_code":"dc","user_code":"AB-CD","verification_uri":"u","expires_in":900,"interval":0}"#),
            ok(r#"{"error":"authorization_pending"}"#),
            ok(r#"{"error":"slow_down","interval":0}"#),
            ok(r#"{"access_token":"tok"}"#),
            ok(r#"{"error":"access_denied"}"#),
        ]);
        let go = AtomicBool::new(false);
        let login = start_at(&host).unwrap();
        assert_eq!(login.user_code, "AB-CD");
        assert_eq!(wait_at(&host, &login, &go).unwrap(), "tok");
        assert!(wait_at(&host, &login, &go).unwrap_err().to_string().contains("refused"));
        let seen = seen.join().unwrap();
        assert!(seen[0].contains("scope=repo") && seen[1].contains("device_code=dc"), "{seen:?}");
        assert!(wait_at(&host, &Login { interval: 5, ..login }, &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn repos_by_token() {
        let page = |n: usize| {
            let repo = |i| serde_json::json!({ "full_name": format!("me/r{i}"), "private": false, "description": null });
            (200, Value::from_iter((0..n).map(repo)).to_string())
        };
        let (host, seen) = server(vec![page(100), page(3), (401, "{}".into()), (500, "{}".into())]);
        assert_eq!(repos_at(&host, "tok").unwrap().unwrap().len(), 103);
        assert!(repos_at(&host, "tok").unwrap().is_none());
        assert!(repos_at(&host, "tok").is_err());
        let seen = seen.join().unwrap();
        assert!(seen[0].to_lowercase().contains("authorization: bearer tok") && seen[1].contains("page=2"));
    }

    #[test]
    fn git_gets_the_token_for_github_only() {
        let ask = |host: &str| {
            let mut cmd = Command::new("git");
            cmd.args(["credential", "fill"]).env("GIT_TERMINAL_PROMPT", "0");
            // The machine's own configuration must not answer instead.
            cmd.env("GIT_CONFIG_GLOBAL", "").env("GIT_CONFIG_NOSYSTEM", "1").env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS");
            lend(&mut cmd, "tok");
            let input = ["protocol=https".to_owned(), format!("host={host}"), String::new()].join("\n");
            let mut child = cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
            std::io::Write::write_all(child.stdin.as_mut().unwrap(), format!("{input}\n").as_bytes()).unwrap();
            String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
        };
        assert!(ask("github.com").contains("password=tok"));
        assert!(!ask("example.com").contains("tok"));
    }

    /// Needs an unlocked desktop session: cargo test -- --ignored
    #[test]
    #[ignore]
    fn system_keyring() {
        let entry = || keyring::Entry::new("ghom-projects-test", "github.com").unwrap();
        entry().set_password("tok").unwrap();
        assert_eq!(entry().get_password().unwrap(), "tok");
        entry().delete_credential().unwrap();
        assert!(matches!(entry().get_password(), Err(keyring::Error::NoEntry)));
    }
}
