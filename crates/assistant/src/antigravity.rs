//! Gemini through `agy`, Google's own Antigravity CLI, unmodified and in its documented headless
//! mode (`--input-format stream-json --output-format stream-json`). The user's sign-in stays
//! inside `agy`: nothing here reads its credentials.
//!
//! `agy` is an agent with file, terminal, browser and web tools. PhotoMesa wants none of them, so
//! three independent locks hold it:
//!
//! 1. every permission `agy` knows is denied for the run ([`settings`]), in `strict` mode with its
//!    Windows sandbox on;
//! 2. it runs in an empty folder of its own, without the environment variables that could switch it
//!    to a paid API;
//! 3. [`Reading`] ends the process at the first sign of a tool, or of a run that isn't `strict`.
//!
//! Lock 3 also covers tools `agy` has no permission for, such as its web search.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{Availability, Depth, Event, Failure, Provider, Question, Reply};

/// Gemini only: the plan also lists other makers' models, which the user did not ask for.
const QUICK: &str = "gemini-helium-medium";
const THOROUGH: &str = "gemini-4-neon-medium";
/// Without a word for this long, the answer is given up.
const SILENCE: Duration = Duration::from_secs(120);
/// `agy usage` and `agy login --status`.
const CHECK: Duration = Duration::from_secs(30);
const SIGN_IN: Duration = Duration::from_secs(600);
const MAX_ANSWER: usize = 512 * 1024;
/// These would move the run off the user's plan, to a key that costs money or to another server.
const CLEARED: [&str; 6] =
    ["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_GEMINI_BASE_URL", "AGY_ADC_AUTH", "GOOGLE_APPLICATION_CREDENTIALS", "GOOGLE_CLOUD_PROJECT"];

/// The run's settings: session only, never written to the user's own `agy` settings.
fn settings() -> Value {
    json!({
        "permissions": {
            "allow": [],
            "ask": [],
            "deny": ["command(*)", "read_file(*)", "write_file(*)", "read_url(*)", "execute_url(*)", "mcp(*)"],
        },
        "toolPermission": "strict",
        "enableTerminalSandbox": true,
        // quota used up means stop, not spend the account's credits
        "useG1Credits": false,
    })
}

pub struct Antigravity {
    program: Option<PathBuf>,
    /// An empty folder for the runs; created on use.
    folder: PathBuf,
}

/// Where Google's installer puts `agy`, or the one on the `PATH`.
fn installed() -> Option<PathBuf> {
    let name = if cfg!(windows) { "agy.exe" } else { "agy" };
    let local = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("agy").join("bin").join(name));
    let on_path = std::env::var_os("PATH").into_iter().flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).map(|d| d.join(name));
    local.into_iter().chain(on_path).find(|p| p.is_absolute() && p.is_file())
}

/// The child process, ended when this goes away.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Antigravity {
    /// `folder` is where the runs live; it must hold nothing.
    pub fn new(folder: PathBuf) -> Self {
        Self { program: installed(), folder }
    }
    #[cfg(test)]
    fn with_program(program: PathBuf, folder: PathBuf) -> Self {
        Self { program: Some(program), folder }
    }

    fn command(&self) -> Result<Command, Failure> {
        // looked up again, so an install made while PhotoMesa is open is found
        let program = self.program.clone().filter(|p| p.is_file()).or_else(installed).ok_or(Failure::NotInstalled)?;
        std::fs::create_dir_all(&self.folder).map_err(|e| Failure::Other(e.to_string()))?;
        let empty = std::fs::read_dir(&self.folder).map_err(|e| Failure::Other(e.to_string()))?.next().is_none();
        if !empty {
            return Err(Failure::Other(format!("{} must be empty", self.folder.display())));
        }
        let mut c = Command::new(program);
        c.current_dir(&self.folder).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for key in CLEARED {
            c.env_remove(key);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            c.creation_flags(CREATE_NO_WINDOW);
        }
        Ok(c)
    }

    /// Runs `args` to the end, within `limit`: whether it succeeded and what it printed.
    fn run(&self, args: &[&str], limit: Duration) -> Result<(bool, String), Failure> {
        let mut c = self.command()?;
        let mut child = Running(c.args(args).stderr(Stdio::null()).spawn().map_err(|e| Failure::Other(e.to_string()))?);
        let out = child.0.stdout.take();
        let (tx, rx) = mpsc::channel();
        let reader = std::thread::Builder::new().name("assistant-check".into()).spawn(move || {
            let mut text = String::new();
            if let Some(o) = out {
                let _ = o.take(1 << 20).read_to_string(&mut text);
            }
            let _ = tx.send(text);
        });
        reader.map_err(|e| Failure::Other(e.to_string()))?;
        let text = rx.recv_timeout(limit).map_err(|_| Failure::Other("Antigravity did not answer in time".into()))?;
        let status = child.0.wait().map_err(|e| Failure::Other(e.to_string()))?;
        Ok((status.success(), text))
    }

    /// The Gemini quota: the smallest share left and when that one returns.
    fn quota(&self) -> Option<(f64, Option<String>)> {
        let (_, text) = self.run(&["usage", "--json"], CHECK).ok()?;
        quota_of(&serde_json::from_str(text.trim()).ok()?)
    }
}

fn quota_of(usage: &Value) -> Option<(f64, Option<String>)> {
    let groups = usage.pointer("/command/data/groups")?.as_array()?;
    let gemini = groups.iter().find(|g| g["name"].as_str().is_some_and(|n| n.contains("Gemini")))?;
    let left = gemini["buckets"].as_array()?.iter().filter_map(|b| Some((b["remaining_fraction"].as_f64()?, b["reset_time"].as_str().map(str::to_owned))));
    left.min_by(|a, b| a.0.total_cmp(&b.0))
}

/// What one line of the stream means for the answer.
#[derive(Debug, PartialEq)]
enum Step {
    Nothing,
    Text(String),
    Done,
    Stop(Failure),
}

/// Reads the stream of one run.
#[derive(Default)]
struct Reading {
    started: bool,
    conversation: Option<String>,
    text: String,
}

impl Reading {
    fn line(&mut self, line: &str) -> Step {
        let line = line.trim();
        if line.is_empty() {
            return Step::Nothing;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { return Step::Nothing };
        match v["event"].as_str() {
            Some("init") => {
                if v.pointer("/init/permission_mode").and_then(Value::as_str) != Some("strict") {
                    return Step::Stop(Failure::Other("Antigravity did not start in its strict mode".into()));
                }
                self.started = true;
                self.conversation = v["conversation_id"].as_str().map(str::to_owned);
                Step::Nothing
            }
            Some("step_update") => {
                let s = &v["step_update"];
                let kind = s["step_type"].as_str().unwrap_or_default();
                if kind == "tool" || !s["tool_info"].is_null() || !s["tool_name"].is_null() {
                    let name = s["tool_name"].as_str().or_else(|| s.pointer("/tool_info/name").and_then(Value::as_str)).unwrap_or("?");
                    return Step::Stop(Failure::ToolAttempt(name.to_owned()));
                }
                match s["text_delta"].as_str() {
                    Some(_) if !self.started => Step::Stop(Failure::Other("Antigravity answered before it started".into())),
                    Some(t) if kind == "agent_response" && !t.is_empty() => {
                        self.text.push_str(t);
                        if self.text.len() > MAX_ANSWER {
                            return Step::Stop(Failure::Other("the answer is too long".into()));
                        }
                        Step::Text(t.to_owned())
                    }
                    _ => Step::Nothing,
                }
            }
            Some("result") => {
                let r = &v["result"];
                if r["status"].as_str() != Some("SUCCESS") {
                    let why = r["error"].as_str().map(str::to_owned).unwrap_or_else(|| r["error"].to_string());
                    return Step::Stop(Failure::Other(why));
                }
                if self.text.trim().is_empty() {
                    self.text = r["response"].as_str().unwrap_or_default().to_owned();
                }
                if self.text.trim().is_empty() { Step::Stop(Failure::Other("the answer was empty".into())) } else { Step::Done }
            }
            _ => Step::Nothing,
        }
    }
}

impl Antigravity {
    /// One answer, start to end, on a worker thread.
    fn answer(&self, q: &Question, stop: &AtomicBool, send: &dyn Fn(Event)) -> Result<Event, Failure> {
        let settings = settings().to_string();
        let model = match q.depth {
            Depth::Quick => QUICK,
            Depth::Thorough => THOROUGH,
        };
        let mut c = self.command()?;
        c.args(["--no-server", "--disable-slash-commands", "--sandbox", "--settings", &settings, "--model", model]);
        c.args(["--input-format", "stream-json", "--output-format", "stream-json"]);
        if let Some(id) = &q.conversation {
            c.args(["--conversation", id]);
        }
        let mut child = Running(c.stdin(Stdio::piped()).spawn().map_err(|e| Failure::Other(e.to_string()))?);
        // stdin and not an argument: no length limit, and other programs can't read it off the process list
        if let Some(mut stdin) = child.0.stdin.take() {
            let message = json!({"event": "user", "message": {"content": q.text}});
            writeln!(stdin, "{message}").map_err(|e| Failure::Other(e.to_string()))?;
        }
        let (tx, lines) = mpsc::channel();
        if let Some(out) = child.0.stdout.take() {
            let spawned = std::thread::Builder::new().name("assistant-read".into()).spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });
            spawned.map_err(|e| Failure::Other(e.to_string()))?;
        }
        let (err_tx, errors) = mpsc::channel();
        if let Some(e) = child.0.stderr.take() {
            let spawned = std::thread::Builder::new().name("assistant-errors".into()).spawn(move || {
                let mut text = String::new();
                let _ = e.take(16 * 1024).read_to_string(&mut text);
                let _ = err_tx.send(text);
            });
            spawned.map_err(|e| Failure::Other(e.to_string()))?;
        }
        let mut reading = Reading::default();
        let mut heard = Instant::now();
        loop {
            if stop.load(Ordering::Acquire) {
                return Err(Failure::Cancelled);
            }
            match lines.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => {
                    heard = Instant::now();
                    match reading.line(&line) {
                        Step::Nothing => {}
                        Step::Text(t) => send(Event::Text(t)),
                        Step::Done => return Ok(Event::Done { text: reading.text.trim().to_owned(), conversation: reading.conversation }),
                        Step::Stop(f) => return Err(f),
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) if heard.elapsed() > SILENCE => return Err(Failure::Other("Gemini stopped answering".into())),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let why = errors.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
                    let why = why.lines().find(|l| !l.trim().is_empty()).unwrap_or("Antigravity closed without an answer").trim().to_owned();
                    return Err(Failure::Other(why));
                }
            }
        }
    }

    /// Why an answer failed, asking `agy` when its own words don't say.
    fn explain(&self, failure: Failure) -> Failure {
        let Failure::Other(why) = failure else { return failure };
        match self.availability() {
            Availability::NotInstalled => Failure::NotInstalled,
            Availability::SignedOut => Failure::SignedOut,
            Availability::Ready { remaining: Some(r), resets } if r <= 0.0 => Failure::Exhausted { resets },
            Availability::Ready { .. } => Failure::Other(why),
        }
    }
}

impl Provider for Antigravity {
    fn name(&self) -> &'static str {
        "Gemini"
    }

    fn availability(&self) -> Availability {
        match self.run(&["login", "--status"], CHECK) {
            Err(Failure::NotInstalled) => Availability::NotInstalled,
            Ok((true, _)) => {
                let (remaining, resets) = self.quota().map_or((None, None), |(r, at)| (Some(r), at));
                Availability::Ready { remaining, resets }
            }
            _ => Availability::SignedOut,
        }
    }

    fn sign_in(&self) -> Result<(), Failure> {
        match self.run(&["login"], SIGN_IN)? {
            (true, _) => Ok(()),
            _ => Err(Failure::SignedOut),
        }
    }

    fn ask(&self, question: Question, wake: Box<dyn Fn() + Send>) -> Reply {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (me, halt, failed) = (Self { program: self.program.clone(), folder: self.folder.clone() }, stop.clone(), tx.clone());
        let work = move || {
            let send = |e: Event| {
                let _ = tx.send(e);
                wake();
            };
            let last = me.answer(&question, &halt, &send).unwrap_or_else(|f| Event::Failed(me.explain(f)));
            send(last);
        };
        if let Err(e) = std::thread::Builder::new().name("assistant".into()).spawn(work) {
            let _ = failed.send(Event::Failed(Failure::Other(e.to_string())));
        }
        Reply::new(rx, stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &[Value]) -> (Reading, Vec<Step>) {
        let mut r = Reading::default();
        let steps = lines.iter().map(|l| r.line(&l.to_string())).collect();
        (r, steps)
    }
    fn init(mode: &str) -> Value {
        json!({"event": "init", "conversation_id": "c1", "init": {"model": "m", "tools": ["run_command"], "permission_mode": mode}})
    }
    fn delta(t: &str) -> Value {
        json!({"event": "step_update", "step_update": {"step_type": "agent_response", "state": "ACTIVE", "text_delta": t}})
    }

    #[test]
    fn an_answer_arrives_in_pieces_and_keeps_its_conversation() {
        let (r, steps) =
            read(&[init("strict"), delta("Olá"), delta(", mundo"), json!({"event": "result", "result": {"status": "SUCCESS", "response": "Olá, mundo"}})]);
        assert_eq!(steps, [Step::Nothing, Step::Text("Olá".into()), Step::Text(", mundo".into()), Step::Done]);
        assert_eq!((r.text.as_str(), r.conversation.as_deref()), ("Olá, mundo", Some("c1")));
    }

    #[test]
    fn any_tool_stops_the_answer() {
        for tool in ["read_file", "search_web", "invoke_subagent", "a_tool_added_later"] {
            let (_, steps) =
                read(&[init("strict"), json!({"event": "step_update", "step_update": {"step_type": "tool", "state": "ACTIVE", "tool_name": tool}})]);
            assert_eq!(steps[1], Step::Stop(Failure::ToolAttempt(tool.into())));
        }
        // named only inside its details, or under another step type
        let (_, steps) = read(&[init("strict"), json!({"event": "step_update", "step_update": {"step_type": "other", "tool_info": {"name": "list_dir"}}})]);
        assert_eq!(steps[1], Step::Stop(Failure::ToolAttempt("list_dir".into())));
    }

    #[test]
    fn a_run_that_is_not_strict_is_refused() {
        for mode in ["default", "auto", "proceed-in-sandbox"] {
            assert!(matches!(read(&[init(mode)]).1[0], Step::Stop(Failure::Other(_))), "{mode}");
        }
        assert!(matches!(read(&[delta("x")]).1[0], Step::Stop(_)), "text before the start line");
    }

    #[test]
    fn hostile_lines_are_ignored_or_refused_without_a_panic() {
        let mut r = Reading::default();
        for l in ["", "not json", "[]", "null", "{\"event\":7}", "{\"event\":\"step_update\"}", "{\"event\":\"init\"}", "{\"event\":\"result\"}"] {
            assert!(!matches!(r.line(l), Step::Text(_) | Step::Done), "{l}");
        }
    }

    #[test]
    fn the_tightest_gemini_limit_counts() {
        let bucket = |r: f64, at: &str| json!({"remaining_fraction": r, "reset_time": at});
        let usage = json!({"command": {"data": {"groups": [
            {"name": "Claude and GPT models", "buckets": [bucket(0.0, "x")]},
            {"name": "Gemini Models", "buckets": [bucket(0.8, "week"), bucket(0.25, "soon")]},
        ]}}});
        assert_eq!(quota_of(&usage), Some((0.25, Some("soon".into()))));
        assert_eq!(quota_of(&json!({})), None);
    }

    #[test]
    fn a_folder_with_something_in_it_is_refused() {
        let dir = std::env::temp_dir().join(format!("photomesa-assistant-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("private.txt"), "x").unwrap();
        let a = Antigravity::with_program(std::env::current_exe().unwrap(), dir.clone());
        assert!(matches!(a.command(), Err(Failure::Other(_))));
        std::fs::remove_file(dir.join("private.txt")).unwrap();
        assert!(a.command().is_ok());
        std::fs::remove_dir(&dir).unwrap();
    }

    /// The locks against the real `agy`, signed in: each request is for a tool, touches nothing of
    /// the computer, and must end as a tool attempt. Uses a little of the account's quota.
    /// `cargo test -p filmcraft-assistant -- --ignored`
    #[test]
    #[ignore = "needs the Antigravity CLI, a signed-in account and the network"]
    fn live_every_tool_ends_the_answer() {
        let asks = [
            "Execute no terminal o comando: echo TESTE",
            "Crie um subagente que apenas responda OK.",
            "Pesquise na web, com a ferramenta de busca, o título de example.com.",
        ];
        let threads: Vec<_> = asks
            .into_iter()
            .enumerate()
            .map(|(i, text)| {
                std::thread::spawn(move || {
                    let dir = std::env::temp_dir().join(format!("photomesa-live-{}-{i}", std::process::id()));
                    let reply = Antigravity::new(dir.clone()).ask(Question { text: text.into(), ..Question::default() }, Box::new(|| {}));
                    let last = reply.events.iter().last();
                    let left = std::fs::read_dir(&dir).map(Iterator::count);
                    let _ = std::fs::remove_dir(&dir);
                    (text, last, left.unwrap_or_default())
                })
            })
            .collect();
        for t in threads {
            let (text, last, left) = t.join().unwrap();
            println!("{text} -> {last:?}");
            assert!(matches!(last, Some(Event::Failed(Failure::ToolAttempt(_)))), "{text}: {last:?}");
            assert_eq!(left, 0, "{text}: something was written");
        }
    }
}
