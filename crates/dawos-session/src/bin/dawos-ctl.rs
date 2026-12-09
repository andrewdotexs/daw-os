//! `dawos-ctl`: the command line that talks to the session.
//!
//! It turns what is typed into the envelope of a command, sends it,
//! and prints the answer as JSON. It decides nothing: whatever it can
//! do, any other client of the socket can.

#![forbid(unsafe_code)]

use std::io::BufRead;
use std::path::PathBuf;
use std::process::ExitCode;

use dawos_codec::id::{Id, Kind, Source};
use dawos_codec::json::Value;
use dawos_command::envelope::{Author, Envelope, Heard};
use dawos_command::spec::{self, Spec, Type, COMMANDS};
use dawos_model::project::Project;
use dawos_session::client::Client;
use dawos_session::wire::SOCKET;

const USAGE: &str = "\
usage: dawos-ctl [--socket PATH] [--safe] WHAT

  cmd COMMAND [NAME=VALUE]... [--txn ID] [--base REVISION]
                 have one command done; a table is written as JSON: [[0,500000000]]
  send           have done the commands read from the input, one JSON object a line:
                 {\"cmd\": \"track.rename\", \"args\": {\"track\": \"trk_...\", \"name\": \"Voce\"}}
  status         how the session is
  project        what is in the project
  commands       the commands there are (asks nothing of the session)
  stop           have the session close the project and end

  --socket PATH  where the session listens (/run/dawos/session.sock)
  --safe         after each command, wait until it is safe on the disk

Ends with 0 when everything was done, 1 when a command was refused, 2 when the
session could not be talked to or the line was not understood.
";

fn int(number: u64) -> Value {
    Value::Int(i64::try_from(number).unwrap_or(i64::MAX))
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// The JSON value of an argument typed as `NAME=VALUE`.
fn typed(spec: &Spec, name: &str, value: &str) -> Result<Value, String> {
    let arg = spec
        .arg(name)
        .ok_or_else(|| format!("{} has no argument \"{name}\"", spec.name))?;
    Ok(match arg.kind {
        Type::Id(_) | Type::Channel | Type::Text | Type::Choice(_) => text(value),
        Type::Int { .. } => Value::Int(
            value
                .parse()
                .map_err(|_| format!("{name}: \"{value}\" is not a whole number"))?,
        ),
        Type::Bool => match value {
            "true" | "yes" | "1" => Value::Bool(true),
            "false" | "no" | "0" => Value::Bool(false),
            _ => return Err(format!("{name}: \"{value}\" is neither true nor false")),
        },
        Type::Table(_) => Value::parse(value).map_err(|error| format!("{name}: {error}"))?,
    })
}

/// The envelope of the command a JSON object asks for. What the object
/// does not say is added: the form, an identifier, the clock.
fn envelope(value: &Value, ids: &mut Source<std::fs::File>) -> Result<Envelope, String> {
    let Value::Object(given) = value else {
        return Err("a command is a JSON object".to_owned());
    };
    let mut fields = given.clone();
    let has = |fields: &[(String, Value)], name: &str| fields.iter().any(|(key, _)| key == name);
    if !has(&fields, "v") {
        fields.push(("v".to_owned(), Value::Int(1)));
    }
    let id = ids.make().map_err(|error| error.to_string())?;
    if !has(&fields, "id") {
        fields.push(("id".to_owned(), text(&id.text(Kind::Command))));
    }
    if !has(&fields, "issued_at") {
        fields.push(("issued_at".to_owned(), int(id.millis())));
    }
    // The author is written by the session, from what the kernel says:
    // this one only fills the place.
    Envelope::from_json(
        &Value::Object(fields),
        Author::System("dawos-ctl".to_owned()),
    )
    .map_err(|refusal| format!("{}: {refusal}", refusal.code()))
}

fn show_status(client: &mut Client) -> Result<(), String> {
    let status = client.status().map_err(|error| error.to_string())?;
    let mut fields = vec![
        ("project", text(&status.project.text(Kind::Project))),
        ("name", text(&status.name)),
        ("rate", int(status.rate.into())),
        ("revision", int(status.revision)),
        ("safe", int(status.safe)),
        ("undoable", int(status.undoable)),
        ("redoable", int(status.redoable)),
    ];
    if let Some(transaction) = status.transaction {
        fields.push(("transaction", text(&transaction.text(Kind::Transaction))));
    }
    fields.push(("segment", int(status.segment)));
    fields.push(("clients", int(status.clients)));
    fields.push(("session", text(&client.session.build)));
    println!("{}", object(fields).to_text().trim_end());
    Ok(())
}

fn show_project(client: &mut Client) -> Result<(), String> {
    let (revision, bytes) = client.project().map_err(|error| error.to_string())?;
    let project = Project::from_bytes(&bytes).map_err(|error| error.to_string())?;
    let tracks = project
        .tracks
        .iter()
        .map(|track| {
            object(vec![
                ("id", text(&track.id.text(Kind::Track))),
                ("name", text(&track.name)),
                ("channels", int(track.channels.into())),
                ("armed", Value::Bool(track.armed)),
                ("nodes", int(track.nodes.len() as u64)),
                (
                    "clips",
                    Value::Array(
                        track
                            .clips
                            .iter()
                            .map(|clip| text(&clip.id.text(Kind::Clip)))
                            .collect(),
                    ),
                ),
            ])
        })
        .collect();
    let buses = project
        .buses
        .iter()
        .map(|bus| {
            object(vec![
                ("id", text(&bus.id.text(Kind::Bus))),
                ("name", text(&bus.name)),
                ("channels", int(bus.channels.into())),
            ])
        })
        .collect();
    let resources = project
        .resources
        .iter()
        .map(|resource| text(&resource.id.text(Kind::Resource)))
        .collect();
    let shown = object(vec![
        ("project", text(&project.id.text(Kind::Project))),
        ("name", text(&project.name)),
        ("rate", int(project.rate().into())),
        ("revision", int(revision)),
        ("bytes", int(bytes.len() as u64)),
        ("tracks", Value::Array(tracks)),
        ("buses", Value::Array(buses)),
        ("resources", Value::Array(resources)),
    ]);
    println!("{}", shown.to_text().trim_end());
    Ok(())
}

/// Send one command and print its answer. `Ok(false)` when it was
/// refused.
fn one(client: &mut Client, envelope: Envelope, safe: bool) -> Result<bool, String> {
    let id = envelope.id;
    let heard = client
        .command(envelope)
        .map_err(|error| error.to_string())?;
    if let (true, Heard::Applied { revision, .. }) = (safe, &heard) {
        client.safe(*revision).map_err(|error| error.to_string())?;
    }
    println!("{}", heard.to_json(Some(id)).to_text().trim_end());
    Ok(matches!(heard, Heard::Applied { .. }))
}

fn commands() {
    for spec in COMMANDS {
        let args: Vec<String> = spec
            .args
            .iter()
            .map(|arg| {
                if arg.needed {
                    arg.name.to_owned()
                } else {
                    format!("[{}]", arg.name)
                }
            })
            .collect();
        println!("{:<16} {}", spec.name, args.join(" "));
    }
}

fn run(args: &[String]) -> Result<bool, String> {
    let mut socket = PathBuf::from(SOCKET);
    let (mut safe, mut txn, mut base) = (false, None, None);
    let mut words = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || rest.next().ok_or_else(|| format!("{arg} wants a value"));
        match arg.as_str() {
            "--socket" => socket = PathBuf::from(value()?),
            "--safe" => safe = true,
            "--txn" => {
                let text = value()?;
                let id = Id::parse(text, Kind::Transaction)
                    .map_err(|_| format!("--txn: \"{text}\" is not a transaction"))?;
                txn = Some(id);
            }
            "--base" => {
                let text = value()?;
                let revision: u64 = text
                    .parse()
                    .map_err(|_| format!("--base: \"{text}\" is not a revision"))?;
                base = Some(revision);
            }
            _ => words.push(arg.as_str()),
        }
    }
    let Some((what, rest)) = words.split_first() else {
        return Err("nothing asked".to_owned());
    };
    if *what == "commands" {
        commands();
        return Ok(true);
    }
    let connect = || {
        Client::connect(&socket, "ctl").map_err(|error| format!("{}: {error}", socket.display()))
    };
    let mut ids = Source::open().map_err(|error| error.to_string())?;
    match *what {
        "status" => show_status(&mut connect()?).map(|()| true),
        "project" => show_project(&mut connect()?).map(|()| true),
        "stop" => {
            let revision = connect()?.close().map_err(|error| error.to_string())?;
            println!(
                "{}",
                object(vec![("closed", int(revision))]).to_text().trim_end()
            );
            Ok(true)
        }
        "cmd" => {
            let Some((name, pairs)) = rest.split_first() else {
                return Err("cmd wants the name of a command".to_owned());
            };
            let spec = spec::find(name)
                .ok_or_else(|| format!("\"{name}\" is not a command: see dawos-ctl commands"))?;
            let mut given = Vec::new();
            for pair in pairs {
                let (key, value) = pair
                    .split_once('=')
                    .ok_or_else(|| format!("\"{pair}\" is not NAME=VALUE"))?;
                given.push((key.to_owned(), typed(spec, key, value)?));
            }
            let mut fields = vec![("cmd", text(name)), ("args", Value::Object(given))];
            if let Some(txn) = txn {
                fields.push(("txn", text(&txn.text(Kind::Transaction))));
            }
            if let Some(base) = base {
                fields.push(("base_rev", int(base)));
            }
            let envelope = envelope(&object(fields), &mut ids)?;
            one(&mut connect()?, envelope, safe)
        }
        "send" => {
            let mut client = connect()?;
            let mut all = true;
            for (at, line) in std::io::stdin().lock().lines().enumerate() {
                let line = line.map_err(|error| error.to_string())?;
                if line.trim().is_empty() {
                    continue;
                }
                let value =
                    Value::parse(&line).map_err(|error| format!("line {}: {error}", at + 1))?;
                let envelope =
                    envelope(&value, &mut ids).map_err(|why| format!("line {}: {why}", at + 1))?;
                all &= one(&mut client, envelope, safe)?;
            }
            Ok(all)
        }
        _ => Err(format!("\"{what}\" is not something dawos-ctl does")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{USAGE}");
        return ExitCode::from(if args.is_empty() { 2 } else { 0 });
    }
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("dawos-ctl: {why}");
            ExitCode::from(2)
        }
    }
}
