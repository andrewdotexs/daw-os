//! The two programs as they are run: `dawos-session` made to end in
//! every way a process can end, and `dawos-ctl` talking to it.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use dawos_codec::json::Value;

const SESSION: &str = env!("CARGO_BIN_EXE_dawos-session");
const CTL: &str = env!("CARGO_BIN_EXE_dawos-ctl");

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dawos-programs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("a folder");
        Self(path)
    }

    fn project(&self) -> PathBuf {
        self.0.join("song")
    }

    fn socket(&self) -> PathBuf {
        self.0.join("s.sock")
    }

    /// Start a session; `more` are options after those of the place.
    fn session(&self, socket: &Path, more: &[&str]) -> Child {
        let child = Command::new(SESSION)
            .arg("--project")
            .arg(self.project())
            .arg("--socket")
            .arg(socket)
            .args(["--segment-mib", "1"])
            .args(more)
            .stderr(Stdio::piped())
            .spawn()
            .expect("started");
        child
    }

    /// Wait until somebody listens at the socket.
    fn listening(&self) {
        let begun = Instant::now();
        while !self.ctl(&["status"]).status.success() {
            assert!(begun.elapsed() < Duration::from_secs(10), "no session");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn ctl(&self, words: &[&str]) -> Output {
        Command::new(CTL)
            .arg("--socket")
            .arg(self.socket())
            .args(words)
            .output()
            .expect("run")
    }

    /// What `dawos-ctl` printed, read as JSON; it must have ended well.
    fn asked(&self, words: &[&str]) -> Value {
        let output = self.ctl(words);
        let printed = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "{words:?}: {printed}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Value::parse(&printed).expect("JSON")
    }

    fn revision(&self) -> i64 {
        self.asked(&["status"])
            .get("revision")
            .and_then(Value::as_int)
            .expect("a revision")
    }
}

/// What a session that ended wrote on its error stream, and how it
/// ended.
fn ended(child: Child) -> (Option<i32>, String) {
    let output = child.wait_with_output().expect("ended");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn signal(child: &Child, name: &str) {
    let done = Command::new("kill")
        .args([name, &child.id().to_string()])
        .status()
        .expect("kill");
    assert!(done.success());
}

#[test]
fn a_session_killed_loses_nothing_that_was_answered_as_safe() {
    let place = Place::new("killed");
    let session = place.session(&place.socket(), &["--create", "Canzone", "--rate", "96000"]);
    place.listening();
    let status = place.asked(&["status"]);
    assert_eq!(status.get("name").and_then(Value::as_text), Some("Canzone"));
    assert_eq!(status.get("rate").and_then(Value::as_int), Some(96_000));

    // Commands, each waited for until it is safe.
    let bus = place.asked(&["--safe", "cmd", "bus.add", "name=Master", "channels=2"]);
    let made = bus.get("applied").and_then(|applied| applied.get("made"));
    let bus = made.and_then(Value::as_array).expect("made")[0]
        .as_text()
        .expect("an identifier")
        .to_owned();
    assert!(bus.starts_with("bus_"), "{bus}");
    for name in ["Voce", "Basso", "Batteria"] {
        place.asked(&["--safe", "cmd", "track.add", &format!("name={name}")]);
    }
    assert_eq!(place.revision(), 4);

    // A command refused ends with 1 and says why; a line that is not
    // understood ends with 2 and asks nothing of the session.
    let refused = place.ctl(&["cmd", "project.rename", "name="]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stdout).contains("\"refused\""));
    assert_eq!(place.ctl(&["cmd", "track.explode"]).status.code(), Some(2));
    assert_eq!(
        place.ctl(&["cmd", "track.add", "nome=x"]).status.code(),
        Some(2)
    );
    assert_eq!(place.revision(), 4);

    // A second session at the same socket, and one on the same
    // project at another socket: neither starts, neither harms.
    let (code, said) = ended(place.session(&place.socket(), &[]));
    assert_eq!(code, Some(1), "{said}");
    let other = place.0.join("other.sock");
    let (code, said) = ended(place.session(&other, &[]));
    assert_eq!(code, Some(1), "{said}");
    assert!(
        !other.exists(),
        "the socket of a session that did not start"
    );
    assert_eq!(place.revision(), 4);

    // Killed with the signal nothing can catch.
    signal(&session, "-KILL");
    let (code, _) = ended(session);
    assert_eq!(code, None);
    assert!(place.socket().exists(), "nobody removed the socket");
    assert_eq!(place.ctl(&["status"]).status.code(), Some(2));

    // Started again: the socket left behind is in nobody's way, and
    // everything is there.
    let session = place.session(&place.socket(), &[]);
    place.listening();
    assert_eq!(place.revision(), 4);
    let project = place.asked(&["project"]);
    let tracks = project
        .get("tracks")
        .and_then(Value::as_array)
        .expect("tracks");
    let names: Vec<&str> = tracks
        .iter()
        .map(|track| track.get("name").and_then(Value::as_text).expect("a name"))
        .collect();
    assert_eq!(names, ["Voce", "Basso", "Batteria"]);

    // The journal read from the disk while the session has it open:
    // who asked for what, and that the session was opened twice and
    // never closed.
    let folder = place.project();
    let log = place.ctl(&["log", folder.to_str().expect("a path"), "50"]);
    assert!(log.status.success());
    let printed = String::from_utf8_lossy(&log.stdout).into_owned();
    assert!(
        printed.starts_with("segments: 1  records: 7\n"),
        "{printed}"
    );
    assert_eq!(
        printed.matches("session     opened").count(),
        2,
        "{printed}"
    );
    assert_eq!(
        printed.matches("session     closed").count(),
        0,
        "{printed}"
    );
    assert_eq!(printed.matches("  track.add").count(), 3, "{printed}");
    assert_eq!(printed.matches("commit      user ").count(), 4, "{printed}");
    assert_eq!(
        place.ctl(&["log", "/nowhere/at/all"]).status.code(),
        Some(2)
    );

    // Commands from the input, one a line; then undone.
    let mut send = Command::new(CTL)
        .arg("--socket")
        .arg(place.socket())
        .args(["--safe", "send"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("started");
    {
        use std::io::Write;
        let mut input = send.stdin.take().expect("its input");
        writeln!(
            input,
            "{{\"cmd\": \"project.rename\", \"args\": {{\"name\": \"Altra\"}}}}"
        )
        .expect("written");
        writeln!(input, "{{\"cmd\": \"history.undo\"}}").expect("written");
    }
    let output = send.wait_with_output().expect("ended");
    assert!(output.status.success());
    assert_eq!(place.revision(), 6);
    assert_eq!(
        place
            .asked(&["status"])
            .get("name")
            .and_then(Value::as_text),
        Some("Canzone")
    );

    // Asked to end as the system asks: it closes the project.
    signal(&session, "-TERM");
    let (code, said) = ended(session);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("NOT closed as it should"), "{said}");
    assert!(said.contains("4 records done again"), "{said}");
    assert!(said.contains("closed at revision 6"), "{said}");
    assert!(!place.socket().exists(), "the socket was left behind");

    // And asked to end by a client.
    let session = place.session(&place.socket(), &[]);
    place.listening();
    let closed = place.asked(&["stop"]);
    assert_eq!(closed.get("closed").and_then(Value::as_int), Some(6));
    let (code, said) = ended(session);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains(", closed as it should"), "{said}");
    assert!(said.contains("0 records done again"), "{said}");
    std::fs::remove_dir_all(&place.0).expect("removed");
}

#[test]
fn the_command_line_says_what_it_can_do_without_a_session() {
    let place = Place::new("alone");
    let commands = place.ctl(&["commands"]);
    assert!(commands.status.success());
    let printed = String::from_utf8_lossy(&commands.stdout).into_owned();
    assert_eq!(printed.lines().count(), 45);
    assert!(printed.contains("track.rename     track name"));
    let nobody = place.ctl(&["status"]);
    assert_eq!(nobody.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&nobody.stderr).contains("s.sock"));
    // A project that is not there.
    let (code, said) = ended(place.session(&place.socket(), &[]));
    assert_eq!(code, Some(1), "{said}");
    assert!(!place.socket().exists());
    std::fs::remove_dir_all(&place.0).expect("removed");
}
