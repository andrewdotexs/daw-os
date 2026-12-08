//! `manifest.json`: who a project is and where to begin reading it
//! (specification 2.6).
//!
//! The journal is the truth; the manifest is the door. It is written
//! again only at restore points, and what it says of the head of the
//! journal is a hint: opening a project looks at the segments that are
//! there, and believes them.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use dawos_codec::id::{Id, Kind};
use dawos_codec::json::Value;

/// The `format` of a manifest of ours.
pub const FORMAT: &str = "dawos-project";

/// The form of the folder this program writes: major and minor. A
/// program opens the major forms it knows.
pub const FORMAT_VERSION: (i64, i64) = (1, 0);

/// Ticks in a quarter note: written in the manifest so that a reader
/// that is not this program knows it without knowing us.
pub const TICKS_PER_QUARTER: i64 = 15_360;

/// What a manifest says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The project.
    pub project: Id,
    /// Its name, as it was at the last restore point.
    pub name: String,
    /// When it was made, as `2026-12-08T10:00:00Z`.
    pub created: String,
    /// The program that wrote this manifest: its version and its build.
    pub written_by: (String, String),
    /// Frames per second.
    pub rate: u32,
    /// The revision of the last restore point.
    pub revision: u64,
    /// The segment that begins with it, as `journal/000002.dwj`.
    pub segment: String,
    /// The file of the restore point, as
    /// `journal/checkpoints/0000001000.cbor`.
    pub checkpoint: String,
}

/// Why a text is not a manifest this program can open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// Not JSON, or not the JSON of a manifest: what is wrong.
    Shape(String),
    /// A manifest of a major form this program does not know.
    Version(i64),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape(what) => write!(f, "not a manifest of a dawOS project: {what}"),
            Self::Version(major) => write!(
                f,
                "a project of form {major}: this program knows form {}",
                FORMAT_VERSION.0
            ),
        }
    }
}

impl std::error::Error for ManifestError {}

fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

impl Manifest {
    /// The text of the manifest.
    #[must_use]
    pub fn to_text(&self) -> String {
        object(vec![
            ("format", text(FORMAT)),
            (
                "format_version",
                object(vec![
                    ("major", Value::Int(FORMAT_VERSION.0)),
                    ("minor", Value::Int(FORMAT_VERSION.1)),
                ]),
            ),
            ("project_id", Value::Text(self.project.text(Kind::Project))),
            ("name", text(&self.name)),
            ("created", text(&self.created)),
            (
                "written_by",
                object(vec![
                    ("dawos", text(&self.written_by.0)),
                    ("build", text(&self.written_by.1)),
                ]),
            ),
            ("sample_rate", Value::Int(self.rate.into())),
            ("ticks_per_quarter", Value::Int(TICKS_PER_QUARTER)),
            (
                "head",
                object(vec![
                    // A revision beyond 2^63 is not of this world.
                    (
                        "revision",
                        Value::Int(i64::try_from(self.revision).unwrap_or(i64::MAX)),
                    ),
                    ("segment", text(&self.segment)),
                    ("checkpoint", text(&self.checkpoint)),
                ]),
            ),
            (
                "requires",
                object(vec![("modules", Value::Array(Vec::new()))]),
            ),
        ])
        .to_text()
    }

    /// The manifest this text is.
    ///
    /// # Errors
    ///
    /// A [`ManifestError`].
    pub fn from_text(manifest: &str) -> Result<Self, ManifestError> {
        let shape = |what: &str| ManifestError::Shape(what.to_owned());
        let value =
            Value::parse(manifest).map_err(|error| ManifestError::Shape(error.to_string()))?;
        if value.get("format").and_then(Value::as_text) != Some(FORMAT) {
            return Err(shape("no \"format\": \"dawos-project\""));
        }
        // The form first: of a later one nothing else is asked.
        let major = value
            .get("format_version")
            .and_then(|version| version.get("major"))
            .and_then(Value::as_int)
            .ok_or_else(|| shape("no format_version.major"))?;
        if major != FORMAT_VERSION.0 {
            return Err(ManifestError::Version(major));
        }
        let word = |value: &Value, name: &'static str| {
            value
                .get(name)
                .and_then(Value::as_text)
                .map(str::to_owned)
                .ok_or_else(|| ManifestError::Shape(format!("no text \"{name}\"")))
        };
        let number = |value: &Value, name: &'static str| {
            value
                .get(name)
                .and_then(Value::as_int)
                .ok_or_else(|| ManifestError::Shape(format!("no number \"{name}\"")))
        };
        if number(&value, "ticks_per_quarter")? != TICKS_PER_QUARTER {
            return Err(shape("ticks_per_quarter is not 15360"));
        }
        let project = Id::parse(&word(&value, "project_id")?, Kind::Project)
            .map_err(|error| ManifestError::Shape(format!("project_id: {error}")))?;
        let head = value.get("head").ok_or_else(|| shape("no head"))?;
        let written_by = value
            .get("written_by")
            .ok_or_else(|| shape("no written_by"))?;
        Ok(Self {
            project,
            name: word(&value, "name")?,
            created: word(&value, "created")?,
            written_by: (word(written_by, "dawos")?, word(written_by, "build")?),
            rate: u32::try_from(number(&value, "sample_rate")?)
                .map_err(|_| shape("sample_rate is not a rate"))?,
            revision: u64::try_from(number(head, "revision")?)
                .map_err(|_| shape("head.revision is negative"))?,
            segment: word(head, "segment")?,
            checkpoint: word(head, "checkpoint")?,
        })
    }
}

/// A moment as `2026-12-08T10:00:00Z`: seconds since 1970, in
/// universal time.
#[must_use]
pub fn utc_text(seconds: u64) -> String {
    let days = seconds / 86_400;
    let in_day = seconds % 86_400;
    // Days to year, month and day, with years that begin in March so
    // that the day added in leap years is the last one (the reckoning
    // by eras of 400 years, 146 097 days each).
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60
    )
}

/// Now, as [`utc_text`] writes it.
#[must_use]
pub fn now_text() -> String {
    utc_text(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest {
            project: Id::parse("prj_01932850-0000-7000-8000-000000000001", Kind::Project)
                .expect("an identifier"),
            name: "Brano \"uno\"".to_owned(),
            created: "2026-11-13T10:00:00Z".to_owned(),
            written_by: ("0.1.0".to_owned(), "a1b2c3d4".to_owned()),
            rate: 96_000,
            revision: 1000,
            segment: "journal/000002.dwj".to_owned(),
            checkpoint: "journal/checkpoints/0000001000.cbor".to_owned(),
        }
    }

    #[test]
    fn the_text_is_the_one_of_the_specification_and_reads_back() {
        let text = manifest().to_text();
        assert_eq!(
            text,
            r#"{
  "format": "dawos-project",
  "format_version": {
    "major": 1,
    "minor": 0
  },
  "project_id": "prj_01932850-0000-7000-8000-000000000001",
  "name": "Brano \"uno\"",
  "created": "2026-11-13T10:00:00Z",
  "written_by": {
    "dawos": "0.1.0",
    "build": "a1b2c3d4"
  },
  "sample_rate": 96000,
  "ticks_per_quarter": 15360,
  "head": {
    "revision": 1000,
    "segment": "journal/000002.dwj",
    "checkpoint": "journal/checkpoints/0000001000.cbor"
  },
  "requires": {
    "modules": []
  }
}
"#
        );
        assert_eq!(Manifest::from_text(&text), Ok(manifest()));
    }

    #[test]
    fn a_later_program_may_add_and_a_later_form_is_said() {
        // A member this program does not know, and another order.
        let text = manifest()
            .to_text()
            .replacen("{\n", "{\n  \"colour\": \"red\",\n", 1)
            .replace("\"minor\": 0", "\"minor\": 7");
        assert_eq!(Manifest::from_text(&text), Ok(manifest()));
        let later = manifest().to_text().replace("\"major\": 1", "\"major\": 2");
        assert_eq!(Manifest::from_text(&later), Err(ManifestError::Version(2)));
        // Of a later form nothing else is asked: said even if the rest
        // is not what this program expects.
        assert_eq!(
            Manifest::from_text(r#"{"format": "dawos-project", "format_version": {"major": 3}}"#),
            Err(ManifestError::Version(3))
        );
    }

    #[test]
    fn what_is_not_a_manifest_is_refused_and_said() {
        let good = manifest().to_text();
        for (from, to, what) in [
            ("dawos-project", "other", "format"),
            (
                "\"sample_rate\": 96000",
                "\"sample_rate\": -1",
                "sample_rate",
            ),
            (
                "\"sample_rate\": 96000",
                "\"sample_rate\": \"fast\"",
                "sample_rate",
            ),
            ("15360", "480", "ticks_per_quarter"),
            ("prj_0193", "trk_0193", "project_id"),
            ("\"revision\": 1000", "\"revision\": -5", "revision"),
            ("\"segment\"", "\"segmento\"", "segment"),
            ("\"name\"", "\"nome\"", "name"),
            ("\"build\"", "\"b\"", "build"),
        ] {
            assert!(good.contains(from), "{from}");
            match Manifest::from_text(&good.replacen(from, to, 1)) {
                Err(ManifestError::Shape(said)) => assert!(said.contains(what), "{said}"),
                other => panic!("{from} -> {to}: {other:?}"),
            }
        }
        assert!(matches!(
            Manifest::from_text(""),
            Err(ManifestError::Shape(_))
        ));
        assert!(matches!(
            Manifest::from_text("[]"),
            Err(ManifestError::Shape(_))
        ));
        assert!(Manifest::from_text(&good[..good.len() / 2]).is_err());
    }

    #[test]
    fn a_moment_is_written_as_a_date() {
        for (seconds, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_796_724_127, "2026-12-08T10:02:07Z"),
            (1_709_251_199, "2024-02-29T23:59:59Z"),
            (4_102_444_800, "2100-01-01T00:00:00Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc_text(seconds), text);
        }
        assert_eq!(now_text().len(), 20);
    }
}
