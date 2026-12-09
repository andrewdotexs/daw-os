//! `dawos-session`: the process that holds the open project.
//!
//! It opens (or makes) the project in a folder, listens at a socket,
//! does the commands that arrive there, and closes the project when it
//! is asked to: by a client, or by SIGTERM or SIGINT.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use dawos_rt::socket;
use dawos_session::desk::{Desk, Settings};
use dawos_session::serve;
use dawos_session::wire::SOCKET;

const USAGE: &str = "\
usage: dawos-session --project FOLDER [options]

  --project FOLDER       the folder of the project
  --create NAME          make the project, which must not be there, with this name
  --rate HZ              the rate of a project that is made (48000)
  --socket PATH          where to listen (/run/dawos/session.sock)
  --sync-ms MS           the longest a command waits to be safe on the disk (100);
                         0: every command is safe before its answer
  --checkpoint-every N   revisions between two restore points (1000)
  --segment-mib N        the size of the segments of the journal (64)
";

struct Asked {
    project: PathBuf,
    create: Option<String>,
    rate: u32,
    socket: PathBuf,
    settings: Settings,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Asked, String> {
    let (mut project, mut create, mut rate) = (None, None, 48_000);
    let mut socket = PathBuf::from(SOCKET);
    let mut settings = Settings::default();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} wants a value"));
        let number = |text: String| {
            text.parse::<u64>()
                .map_err(|_| format!("{flag}: \"{text}\" is not a whole number"))
        };
        match flag.as_str() {
            "--project" => project = Some(PathBuf::from(value()?)),
            "--create" => create = Some(value()?),
            "--rate" => {
                rate = u32::try_from(number(value()?)?).map_err(|_| "--rate: too large")?;
            }
            "--socket" => socket = PathBuf::from(value()?),
            "--sync-ms" => settings.sync_ms = number(value()?)?,
            "--checkpoint-every" => settings.checkpoint_every = number(value()?)?.max(1),
            "--segment-mib" => {
                settings.segment_bytes = number(value()?)?
                    .checked_mul(1 << 20)
                    .filter(|bytes| *bytes > 0)
                    .ok_or("--segment-mib: not a size")?;
            }
            _ => return Err(format!("\"{flag}\" is not an option")),
        }
    }
    Ok(Asked {
        project: project.ok_or("--project is needed")?,
        create,
        rate,
        socket,
        settings,
    })
}

fn run(asked: Asked) -> Result<(), String> {
    // The socket first: a second session for the same socket stops
    // here, before it touches any project.
    let listener = serve::listen(&asked.socket)
        .map_err(|error| format!("{}: {error}", asked.socket.display()))?;
    let owner = serve::owner_of(&asked.socket).map_err(|error| error.to_string())?;
    let opened = match &asked.create {
        Some(name) => {
            Desk::create(&asked.project, name, asked.rate, asked.settings).inspect(|_| {
                eprintln!(
                    "dawos-session: made {} (\"{name}\", {} Hz)",
                    asked.project.display(),
                    asked.rate
                );
            })
        }
        None => Desk::open(&asked.project, asked.settings).map(|(desk, found)| {
            eprintln!(
                "dawos-session: opened {} at revision {}: restore point {}, {} records done \
                 again, {}{}",
                asked.project.display(),
                desk.revision(),
                found.restore,
                found.replayed,
                if found.clean {
                    "closed as it should"
                } else {
                    "NOT closed as it should"
                },
                if found.discarded > 0 {
                    format!(", {} segments put aside", found.discarded)
                } else {
                    String::new()
                }
            );
            desk
        }),
    };
    let desk = match opened {
        Ok(desk) => desk,
        Err(error) => {
            let _ = std::fs::remove_file(&asked.socket);
            return Err(format!("{}: {error}", asked.project.display()));
        }
    };
    socket::watch_end().map_err(|error| error.to_string())?;
    eprintln!("dawos-session: listening at {}", asked.socket.display());
    let served = serve::serve(desk, &listener, owner, &socket::end_asked);
    let _ = std::fs::remove_file(&asked.socket);
    let revision = served.map_err(|error| format!("closing the project: {error}"))?;
    eprintln!("dawos-session: closed at revision {revision}");
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let asked = match parse(args.into_iter()) {
        Ok(asked) => asked,
        Err(why) => {
            eprint!("dawos-session: {why}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(asked) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("dawos-session: {why}");
            ExitCode::FAILURE
        }
    }
}
