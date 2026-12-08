//! The list of the commands as lines of text, a tab between fields: to
//! look at it, and to start the document of the commands from.
//!
//! ```text
//! cargo run -q -p dawos-command --example commands-list
//! ```
//!
//! A line for each command (`name`, what it makes, `about`), then one
//! for each of its arguments (`key`, `name`, type, needed, `about`).

use dawos_command::spec::{Type, COMMANDS};

fn main() {
    for spec in COMMANDS {
        let makes = spec.makes.map_or("-", |kind| kind.prefix());
        println!("{}\t{makes}\t{}", spec.name, spec.about);
        for arg in spec.args {
            let kind = match arg.kind {
                Type::Id(kind) => format!("id:{}", kind.prefix()),
                Type::Channel => "channel".to_owned(),
                Type::Int { min, max } => format!("int:{min}:{max}"),
                Type::Bool => "bool".to_owned(),
                Type::Text => "text".to_owned(),
                Type::Choice(words) => format!("choice:{}", words.join(",")),
                Type::Table(columns) => format!("table:{columns}"),
            };
            println!(
                "\t{}\t{}\t{kind}\t{}\t{}",
                arg.key, arg.name, arg.needed, arg.about
            );
        }
    }
}
