//! Located reading of authored TOML.
//!
//! The parser walks the parsed TOML tree by hand instead of deriving a
//! deserializer. Two properties are worth the extra code: every rejection can
//! name the exact authored key that failed, and unknown keys are refused
//! everywhere by construction — a reader must claim each key it understands,
//! and any key left unclaimed when the table closes is an error.

use crate::error::{DefinitionError, DefinitionErrorKind};
use crate::name::{Name, SlotRef};
use crate::scope::{CapturePattern, ViewPath};
use crate::value_source::ValueSource;
use giwri_domain::{CanonicalJson, LogicalPath, ProjectId, RecordId, RecordKind};

pub(crate) type Result<T> = std::result::Result<T, DefinitionError>;

/// A closed vocabulary authored as a bare string.
pub(crate) trait Keyword: Sized {
    /// The accepted spellings, rendered into the diagnostic.
    const EXPECTED: &'static str;

    fn from_keyword(value: &str) -> Option<Self>;
}

/// One authored value, together with the key path that reached it.
pub(crate) struct ValueReader<'a> {
    location: String,
    value: &'a toml::Value,
}

impl<'a> ValueReader<'a> {
    pub(crate) fn new(location: impl Into<String>, value: &'a toml::Value) -> Self {
        Self {
            location: location.into(),
            value,
        }
    }

    pub(crate) fn location(&self) -> &str {
        &self.location
    }

    pub(crate) const fn value(&self) -> &'a toml::Value {
        self.value
    }

    pub(crate) fn error(&self, kind: DefinitionErrorKind) -> DefinitionError {
        DefinitionError::new(self.location.clone(), kind)
    }

    fn wrong_type(&self, expected: &'static str) -> DefinitionError {
        self.error(DefinitionErrorKind::UnexpectedType {
            expected,
            found: self.value.type_str(),
        })
    }

    pub(crate) fn table(&self) -> Result<TableReader<'a>> {
        let table = self
            .value
            .as_table()
            .ok_or_else(|| self.wrong_type("a table"))?;
        Ok(TableReader::new(self.location.clone(), table))
    }

    /// The table as an opaque preserved value, for the descriptive metadata
    /// domain which this surface deliberately does not constrain.
    pub(crate) fn raw_table(&self) -> Result<toml::Table> {
        self.value
            .as_table()
            .cloned()
            .ok_or_else(|| self.wrong_type("a table"))
    }

    pub(crate) fn string(&self) -> Result<&'a str> {
        self.value
            .as_str()
            .ok_or_else(|| self.wrong_type("a string"))
    }

    pub(crate) fn float(&self) -> Result<f64> {
        self.value
            .as_float()
            .ok_or_else(|| self.wrong_type("a float"))
    }

    pub(crate) fn integer(&self) -> Result<i64> {
        self.value
            .as_integer()
            .ok_or_else(|| self.wrong_type("an integer"))
    }

    /// Convert an authored TOML value to exact semantic JSON, with no
    /// datetime coercion or integer rounding.
    pub(crate) fn canonical_json(&self) -> Result<CanonicalJson> {
        match self.value {
            toml::Value::String(value) => Ok(CanonicalJson::string(value)),
            toml::Value::Integer(value) => CanonicalJson::exact_integer(*value).map_err(|error| {
                self.error(DefinitionErrorKind::InvalidArgumentDefault(
                    error.to_string(),
                ))
            }),
            toml::Value::Float(value) => CanonicalJson::number(*value).map_err(|error| {
                self.error(DefinitionErrorKind::InvalidArgumentDefault(
                    error.to_string(),
                ))
            }),
            toml::Value::Boolean(value) => Ok(CanonicalJson::boolean(*value)),
            toml::Value::Array(_) => Ok(CanonicalJson::array(
                self.array()?
                    .into_iter()
                    .map(|item| item.canonical_json())
                    .collect::<Result<Vec<_>>>()?,
            )),
            toml::Value::Table(_) => Ok(CanonicalJson::object_of_distinct_members(
                self.table()?
                    .entries()
                    .into_iter()
                    .map(|(key, item)| Ok((key.to_owned(), item.canonical_json()?)))
                    .collect::<Result<Vec<_>>>()?,
            )),
            toml::Value::Datetime(_) => {
                Err(self.error(DefinitionErrorKind::InvalidArgumentDefault(
                    "TOML dates and times have no implicit JSON representation".to_owned(),
                )))
            }
        }
    }

    pub(crate) fn array(&self) -> Result<Vec<Self>> {
        let array = self
            .value
            .as_array()
            .ok_or_else(|| self.wrong_type("an array"))?;
        Ok(array
            .iter()
            .enumerate()
            .map(|(index, value)| Self::new(format!("{}[{index}]", self.location), value))
            .collect())
    }

    /// An array that must declare at least one entry.
    pub(crate) fn non_empty_array(&self) -> Result<Vec<Self>> {
        let entries = self.array()?;
        if entries.is_empty() {
            return Err(self.error(DefinitionErrorKind::EmptyList));
        }
        Ok(entries)
    }

    pub(crate) fn name(&self) -> Result<Name> {
        Name::new(self.string()?)
            .map_err(|error| self.error(DefinitionErrorKind::InvalidName(error)))
    }

    pub(crate) fn slot_ref(&self) -> Result<SlotRef> {
        SlotRef::parse(self.string()?)
            .map_err(|error| self.error(DefinitionErrorKind::InvalidSlotReference(error)))
    }

    pub(crate) fn value_source(&self) -> Result<ValueSource> {
        ValueSource::parse(self.string()?)
            .map_err(|error| self.error(DefinitionErrorKind::InvalidValueSource(error)))
    }

    pub(crate) fn view_path(&self) -> Result<ViewPath> {
        ViewPath::new(self.string()?)
            .map_err(|error| self.error(DefinitionErrorKind::InvalidViewPath(error)))
    }

    pub(crate) fn logical_path(&self) -> Result<LogicalPath> {
        LogicalPath::new(self.string()?)
            .map_err(|error| self.error(DefinitionErrorKind::InvalidTrackedPath(error)))
    }

    /// One durable record reference, checked against the family the authored
    /// key names. A binding carries authority, so the family is verified here
    /// rather than trusted downstream.
    pub(crate) fn record_reference(&self, expected: RecordKind) -> Result<RecordId> {
        let id: RecordId = self
            .string()?
            .parse()
            .map_err(|error| self.error(DefinitionErrorKind::MalformedRecordReference(error)))?;
        if id.kind() == expected {
            Ok(id)
        } else {
            Err(self.error(DefinitionErrorKind::UnexpectedRecordKind {
                expected,
                found: id.kind(),
            }))
        }
    }

    /// The project's durable identity, parsed rather than adopted: a value
    /// that is not an identity attributes nothing, so it is a located refusal
    /// rather than a default.
    pub(crate) fn project_identity(&self) -> Result<ProjectId> {
        self.string()?
            .parse()
            .map_err(|error| self.error(DefinitionErrorKind::MalformedProjectIdentity(error)))
    }

    pub(crate) fn capture_pattern(&self) -> Result<CapturePattern> {
        CapturePattern::new(self.string()?)
            .map_err(|error| self.error(DefinitionErrorKind::InvalidCapturePattern(error)))
    }

    pub(crate) fn keyword<K: Keyword>(&self) -> Result<K> {
        let value = self.string()?;
        K::from_keyword(value).ok_or_else(|| {
            self.error(DefinitionErrorKind::UnknownValue {
                value: value.to_owned(),
                expected: K::EXPECTED,
            })
        })
    }
}

/// An authored table whose keys must all be claimed before it closes.
pub(crate) struct TableReader<'a> {
    location: String,
    table: &'a toml::Table,
    claimed: Vec<&'static str>,
}

impl<'a> TableReader<'a> {
    pub(crate) fn new(location: impl Into<String>, table: &'a toml::Table) -> Self {
        Self {
            location: location.into(),
            table,
            claimed: Vec::new(),
        }
    }

    /// Root-level keys are located by their own name; nested keys are located
    /// by the dotted path that reached them.
    fn child_location(&self, key: &str) -> String {
        if self.location.is_empty() {
            return key.to_owned();
        }
        format!("{}.{key}", self.location)
    }

    pub(crate) fn optional(&mut self, key: &'static str) -> Option<ValueReader<'a>> {
        self.claimed.push(key);
        self.table
            .get(key)
            .map(|value| ValueReader::new(self.child_location(key), value))
    }

    pub(crate) fn required(&mut self, key: &'static str) -> Result<ValueReader<'a>> {
        let location = self.child_location(key);
        self.optional(key)
            .ok_or_else(|| DefinitionError::new(location, DefinitionErrorKind::MissingKey))
    }

    /// Reads every key as a caller-interpreted entry, for keyed construct
    /// tables and for free-form maps such as `slots` and `policy`.
    pub(crate) fn entries(&self) -> Vec<(&'a str, ValueReader<'a>)> {
        self.table
            .iter()
            .map(|(key, value)| {
                (
                    key.as_str(),
                    ValueReader::new(self.child_location(key), value),
                )
            })
            .collect()
    }

    /// Rejects any key this reader never claimed.
    pub(crate) fn finish(self) -> Result<()> {
        for key in self.table.keys() {
            if !self.claimed.contains(&key.as_str()) {
                return Err(DefinitionError::new(
                    self.child_location(key),
                    DefinitionErrorKind::UnknownKey(key.clone()),
                ));
            }
        }
        Ok(())
    }
}

/// Parses a whole authored document into a located root table.
pub(crate) fn parse_document(location: &'static str, text: &str) -> Result<toml::Table> {
    text.parse::<toml::Table>().map_err(|error| {
        DefinitionError::new(
            location,
            DefinitionErrorKind::Syntax(error.message().to_owned()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::name::{NameError, SlotRefError};
    use crate::scope::{CapturePatternError, ViewPathError};

    #[derive(Debug, PartialEq)]
    enum Mood {
        Calm,
    }

    impl Keyword for Mood {
        const EXPECTED: &'static str = "\"calm\"";

        fn from_keyword(value: &str) -> Option<Self> {
            match value {
                "calm" => Some(Self::Calm),
                _ => None,
            }
        }
    }

    fn table(text: &str) -> toml::Table {
        parse_document("fixture", text).unwrap()
    }

    #[test]
    fn syntax_errors_are_located_at_the_document() {
        let error = parse_document("giwri.toml", "name = ").err().unwrap();
        assert_eq!(error.location(), "giwri.toml");
        assert!(error.to_string().starts_with("giwri.toml: invalid TOML: "));
    }

    #[test]
    fn duplicate_keyed_tables_are_rejected_by_the_toml_parser() {
        let error = parse_document("doc", "[ritual.summon.build]\n[ritual.summon.build]\n")
            .err()
            .unwrap();
        assert!(error.to_string().contains("duplicate key"));
    }

    #[test]
    fn readers_claim_keys_and_reject_the_rest() {
        let parsed = table("known = \"yes\"\nstray = 2\n");
        let mut reader = TableReader::new("root", &parsed);
        assert_eq!(reader.required("known").unwrap().string().unwrap(), "yes");
        let error = reader.finish().err().unwrap();
        assert_eq!(error.location(), "root.stray");
        assert_eq!(
            error.kind(),
            &DefinitionErrorKind::UnknownKey("stray".to_owned())
        );

        let parsed = table("known = 1\n");
        let mut reader = TableReader::new("root", &parsed);
        assert!(reader.optional("known").is_some());
        assert!(reader.optional("absent").is_none());
        assert!(reader.finish().is_ok());
    }

    #[test]
    fn missing_required_keys_are_located_at_the_key() {
        let parsed = table("other = 1\n");
        let error = TableReader::new("root", &parsed)
            .required("command")
            .err()
            .unwrap();
        assert_eq!(error.location(), "root.command");
        assert_eq!(error.kind(), &DefinitionErrorKind::MissingKey);
    }

    #[test]
    fn entries_expose_every_key_with_its_location() {
        let parsed = table("[alpha]\nx = 1\n[beta]\nx = 2\n");
        let reader = TableReader::new("root", &parsed);
        let entries = reader.entries();
        let located: Vec<_> = entries
            .iter()
            .map(|(key, value)| (*key, value.location().to_owned()))
            .collect();
        assert_eq!(
            located,
            vec![
                ("alpha", "root.alpha".to_owned()),
                ("beta", "root.beta".to_owned()),
            ]
        );
    }

    #[test]
    fn value_readers_report_the_type_they_found() {
        let parsed = table("value = 7\n");
        let mut reader = TableReader::new("root", &parsed);
        let value = reader.required("value").unwrap();

        for (error, expected) in [
            (value.table().err().unwrap(), "a table"),
            (value.string().err().unwrap(), "a string"),
            (value.float().err().unwrap(), "a float"),
            (value.array().err().unwrap(), "an array"),
        ] {
            assert_eq!(
                error.kind(),
                &DefinitionErrorKind::UnexpectedType {
                    expected,
                    found: "integer",
                }
            );
            assert_eq!(error.location(), "root.value");
        }
    }

    #[test]
    fn typed_accessors_read_and_reject_their_domains() {
        let parsed = table(concat!(
            "nested = { inner = 1 }\n",
            "text = \"calm\"\n",
            "number = 2\n",
            "fraction = 0.5\n",
            "list = [\"a\", \"b\"]\n",
            "empty = []\n",
            "reference = \"build.artifacts\"\n",
            "view = \"/dist/\"\n",
            "pattern = \"src/\"\n",
        ));
        let mut reader = TableReader::new("root", &parsed);

        assert!(reader.required("nested").unwrap().table().is_ok());
        assert!((reader.required("fraction").unwrap().float().unwrap() - 0.5).abs() < f64::EPSILON);
        assert_eq!(
            reader
                .required("list")
                .unwrap()
                .non_empty_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            reader.required("text").unwrap().keyword::<Mood>().unwrap(),
            Mood::Calm
        );
        assert_eq!(
            reader
                .required("reference")
                .unwrap()
                .slot_ref()
                .unwrap()
                .to_string(),
            "build.artifacts"
        );
        assert_eq!(
            reader
                .required("view")
                .unwrap()
                .view_path()
                .unwrap()
                .as_node(),
            "/dist"
        );
        assert_eq!(
            reader
                .required("pattern")
                .unwrap()
                .capture_pattern()
                .unwrap()
                .to_string(),
            "src/"
        );
        assert_eq!(
            reader.required("text").unwrap().name().unwrap().as_str(),
            "calm"
        );
    }

    #[test]
    fn typed_accessors_locate_their_domain_rejections() {
        let parsed = table(concat!(
            "text = \"calm\"\n",
            "number = 2\n",
            "empty = []\n",
            "reference = \"build.artifacts\"\n",
            "view = \"/dist/\"\n",
        ));
        let mut reader = TableReader::new("root", &parsed);

        assert_eq!(
            reader
                .required("empty")
                .unwrap()
                .non_empty_array()
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::EmptyList
        );
        assert_eq!(
            reader
                .required("reference")
                .unwrap()
                .name()
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::InvalidName(NameError::DottedSeparator)
        );
        assert_eq!(
            reader
                .required("text")
                .unwrap()
                .slot_ref()
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::InvalidSlotReference(SlotRefError::MissingSeparator)
        );
        assert_eq!(
            reader
                .required("text")
                .unwrap()
                .view_path()
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative)
        );
        assert_eq!(
            reader
                .required("view")
                .unwrap()
                .capture_pattern()
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::InvalidCapturePattern(CapturePatternError::Path(
                giwri_domain::LogicalPathError::Absolute
            ))
        );
        assert_eq!(
            reader
                .required("view")
                .unwrap()
                .keyword::<Mood>()
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnknownValue {
                value: "/dist/".to_owned(),
                expected: "\"calm\"",
            }
        );
        assert_eq!(
            reader
                .required("number")
                .unwrap()
                .array()
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "an array",
                found: "integer",
            }
        );
    }
}
