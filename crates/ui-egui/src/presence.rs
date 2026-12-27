//! PhotoMesa on the user's Discord profile: "Editing a video", exporting or idle, with the time the program has been
//! open. No project, file or clip name is ever sent.
//!
//! The Discord app on this computer listens on a local pipe. A frame is an opcode and a length (little-endian `u32`s)
//! and JSON. The client names its application (opcode 0), then sends `SET_ACTIVITY` (opcode 1); Discord answers each.
//! A thread of its own talks to it, so a Discord that is closed or stuck never holds the editor back.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::FilmcraftApp;

/// Without input this long, the user is away.
const IDLE_SECONDS: f64 = 300.0;
/// How often a new state is looked for, and how often an unchanged one is sent again (a restarted Discord forgot it).
const TICK: Duration = Duration::from_secs(4);
const RENEW: u32 = 15;
const MAX_FRAME: u32 = 64 * 1024;

/// What the profile shows.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    application: String,
    details: String,
    since: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Link {
    #[default]
    Off,
    /// Discord is not open on this computer, or did not answer.
    NoDiscord,
    /// Discord does not know the Application ID.
    Refused,
    Shown,
}

#[derive(Default)]
struct Shared {
    want: Option<Shown>,
    link: Link,
}

#[derive(Default)]
pub struct Presence {
    shared: Option<Arc<Mutex<Shared>>>,
    since: u64,
    last_input: f64,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

impl Presence {
    pub(crate) fn link(&self) -> Link {
        self.shared.as_ref().map(|s| lock(s).link).unwrap_or_default()
    }
}

/// Once per frame: what the user is doing now. Starts the thread the first time there is something to show.
pub(crate) fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    let (now, input) = ctx.input(|i| (i.time, !i.raw.events.is_empty()));
    if input {
        app.presence.last_input = now;
    }
    // a test or agent session is not the user's activity
    let want = (!app.control_input_only).then(|| app.session.discord.active().map(str::to_owned)).flatten().map(|application| Shown {
        application,
        details: doing(app, now).to_owned(),
        since: {
            if app.presence.since == 0 {
                app.presence.since = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            }
            app.presence.since
        },
    });
    if app.presence.shared.is_none() && want.is_some() {
        let shared = Arc::<Mutex<Shared>>::default();
        let theirs = shared.clone();
        if std::thread::Builder::new().name("photomesa-discord".into()).spawn(move || serve(&theirs)).is_ok() {
            app.presence.shared = Some(shared);
        }
    }
    if let Some(shared) = &app.presence.shared {
        let mut shared = lock(shared);
        if shared.want != want {
            shared.want = want;
        }
    }
    // the change to idle happens with no input to draw a frame for
    if app.presence.shared.is_some() && now - app.presence.last_input < IDLE_SECONDS {
        ctx.request_repaint_after(Duration::from_secs_f64(IDLE_SECONDS));
    }
}

fn doing(app: &FilmcraftApp, now: f64) -> &'static str {
    use filmcraft_engine::JobKind;
    let exporting = app.session.jobs.iter().any(|job| {
        matches!(job.kind, JobKind::Export | JobKind::QuickExport | JobKind::Queue) && !job.progress.finished.load(std::sync::atomic::Ordering::Relaxed)
    });
    if exporting {
        tl!("Exporting a video")
    } else if !app.playback.playing && now - app.presence.last_input > IDLE_SECONDS {
        tl!("Idle")
    } else {
        tl!("Editing a video")
    }
}

fn serve(shared: &Mutex<Shared>) {
    let mut pipe: Option<(Box<dyn Duplex>, String)> = None;
    let mut sent: Option<Shown> = None;
    let mut age = 0;
    loop {
        let want = lock(shared).want.clone();
        let link = step(&mut pipe, &mut sent, &mut age, want, connect);
        lock(shared).link = link;
        std::thread::sleep(TICK);
    }
}

trait Duplex: Read + Write + Send {}
impl<T: Read + Write + Send> Duplex for T {}

/// One round: connects, sends what changed or needs renewing, and says how it stands.
fn step(
    pipe: &mut Option<(Box<dyn Duplex>, String)>,
    sent: &mut Option<Shown>,
    age: &mut u32,
    want: Option<Shown>,
    connect: impl Fn() -> Option<Box<dyn Duplex>>,
) -> Link {
    let Some(want) = want else {
        // closing the pipe takes the activity off the profile
        (*pipe, *sent) = (None, None);
        return Link::Off;
    };
    *age += 1;
    if pipe.as_ref().is_some_and(|(_, application)| *application == want.application) && sent.as_ref() == Some(&want) && *age < RENEW {
        return Link::Shown;
    }
    if pipe.as_ref().is_some_and(|(_, application)| *application != want.application) {
        *pipe = None;
    }
    if pipe.is_none() {
        let Some(mut fresh) = connect() else { return Link::NoDiscord };
        match ask(&mut *fresh, 0, &json!({"v": 1, "client_id": want.application})) {
            Ok(answer) if answer["evt"] == "READY" => *pipe = Some((fresh, want.application.clone())),
            // a close frame carries `code` and `message`
            Ok(_) => return Link::Refused,
            Err(_) => return Link::NoDiscord,
        }
    }
    let Some((open, _)) = pipe else { return Link::NoDiscord };
    match ask(&mut **open, 1, &activity(&want)) {
        Ok(answer) if answer["evt"] != "ERROR" => {
            (*sent, *age) = (Some(want), 0);
            Link::Shown
        }
        Ok(_) => Link::Refused,
        Err(_) => {
            (*pipe, *sent) = (None, None);
            Link::NoDiscord
        }
    }
}

fn activity(shown: &Shown) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "nonce": shown.details,
        "args": {"pid": std::process::id(), "activity": {"type": 0, "details": shown.details, "timestamps": {"start": shown.since}, "instance": false}},
    })
}

/// Sends one frame and reads the answer to it.
fn ask(pipe: &mut dyn Duplex, op: u32, body: &Value) -> io::Result<Value> {
    send(pipe, op, body.to_string().as_bytes())?;
    for _ in 0..8 {
        let mut head = [0; 8];
        pipe.read_exact(&mut head)?;
        let [a, b, c, d, e, f, g, h] = head;
        let (op, len) = (u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h]));
        if len > MAX_FRAME {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut body = vec![0; len as usize];
        pipe.read_exact(&mut body)?;
        // a ping wants its own body back
        if op == 3 {
            send(pipe, 4, &body)?;
            continue;
        }
        return serde_json::from_slice(&body).map_err(|_| io::ErrorKind::InvalidData.into());
    }
    Err(io::ErrorKind::InvalidData.into())
}

fn send(pipe: &mut dyn Duplex, op: u32, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // one write: the pipe's other end reads whole frames
    let frame = [&op.to_le_bytes()[..], &len.to_le_bytes(), body].concat();
    pipe.write_all(&frame)?;
    pipe.flush()
}

#[cfg(windows)]
fn connect() -> Option<Box<dyn Duplex>> {
    (0..10)
        .find_map(|n| std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok())
        .map(|f| Box::new(f) as Box<dyn Duplex>)
}

#[cfg(unix)]
fn connect() -> Option<Box<dyn Duplex>> {
    let dir = ["XDG_RUNTIME_DIR", "TMPDIR"].iter().find_map(std::env::var_os).unwrap_or_else(|| "/tmp".into());
    (0..10)
        .find_map(|n| std::os::unix::net::UnixStream::connect(std::path::Path::new(&dir).join(format!("discord-ipc-{n}"))).ok())
        .map(|s| Box::new(s) as Box<dyn Duplex>)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Discord that answers from a script and keeps what it was sent.
    struct Fake {
        answers: io::Cursor<Vec<u8>>,
        heard: Arc<Mutex<Vec<u8>>>,
    }
    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.answers.read(buf)
        }
    }
    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.heard.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn frame(op: u32, body: &str) -> Vec<u8> {
        [&op.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), body.as_bytes()].concat()
    }

    fn run(answers: Vec<Vec<u8>>, want: Option<Shown>) -> (Link, String) {
        let heard = Arc::<Mutex<Vec<u8>>>::default();
        let open = || Some(Box::new(Fake { answers: io::Cursor::new(answers.concat()), heard: heard.clone() }) as Box<dyn Duplex>);
        let link = step(&mut None, &mut None, &mut 0, want, open);
        let heard = String::from_utf8_lossy(&heard.lock().unwrap()).into_owned();
        (link, heard)
    }

    fn editing() -> Shown {
        Shown { application: "123456789012345678".into(), details: "Editing a video".into(), since: 5 }
    }

    #[test]
    fn it_introduces_itself_answers_a_ping_and_sets_the_activity() {
        let (link, heard) = run(vec![frame(3, "{\"n\":7}"), frame(1, r#"{"evt":"READY"}"#), frame(1, r#"{"cmd":"SET_ACTIVITY","evt":null}"#)], Some(editing()));
        assert_eq!(link, Link::Shown);
        assert!(heard.contains("\"client_id\":\"123456789012345678\"") && heard.contains("{\"n\":7}") && heard.contains("Editing a video"), "{heard}");
    }

    #[test]
    fn a_refusal_a_broken_pipe_and_a_hostile_length_end_the_round() {
        assert_eq!(run(vec![frame(2, r#"{"code":4000,"message":"Invalid Client ID"}"#)], Some(editing())).0, Link::Refused);
        assert_eq!(run(vec![], Some(editing())).0, Link::NoDiscord);
        assert_eq!(run(vec![[1u32.to_le_bytes(), u32::MAX.to_le_bytes()].concat()], Some(editing())).0, Link::NoDiscord);
        assert_eq!(run(vec![], None), (Link::Off, String::new()), "off says nothing");
    }

    /// The Discord app of this computer, with an ID it cannot know: `cargo test -- --ignored live_discord`.
    #[test]
    #[ignore = "needs the Discord app open"]
    fn live_discord_refuses_an_unknown_application() {
        let want = Shown { application: "10000000000000001".into(), ..editing() };
        assert_eq!(step(&mut None, &mut None, &mut 0, Some(want), connect), Link::Refused);
    }
}
