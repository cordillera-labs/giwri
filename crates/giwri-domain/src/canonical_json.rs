//! RFC 8785 canonical JSON (JCS): the byte encoding every canonical semantic
//! value is digested through.
//!
//! The freeze contract requires that structured canonical values encode with
//! JCS *before* digesting, and that conformance is pinned by published test
//! vectors rather than by whichever serializer the first implementation
//! happened to reach for. The encoder is therefore written here, in the
//! repository, so the bytes that carry identity are auditable line by line,
//! and the tests pin the vectors published in RFC 8785 §3.2.2, §3.2.3, §3.2.4,
//! and Appendix B.
//!
//! [`CanonicalJson`] is deliberately opaque. Every way to build one either
//! cannot produce a non-canonical value or refuses with a typed error, so
//! [`CanonicalJson::to_canonical_bytes`] is total: a value that exists is
//! already known to be encodable.
//!
//! Three constraints are enforced at construction rather than at encoding:
//!
//! - **Non-finite numbers are refused.** JSON has no NaN or Infinity, and
//!   RFC 8785 §3.2.2.3 requires a compliant implementation to terminate with
//!   an error rather than invent a spelling.
//! - **Integers must be exactly representable.** JCS numbers are IEEE-754
//!   double-precision values, so an `i64` outside ±(2^53 − 1) is refused
//!   instead of silently rounding to a neighbouring double.
//! - **Object member names must be distinct**, as I-JSON requires
//!   (RFC 8785 §3.1).
//!
//! Lone surrogates, which RFC 8785 §3.2.2.2 also requires an implementation to
//! reject, cannot occur: Rust's `String` is well-formed UTF-8 by construction.

use serde::Deserialize as _;
use serde::de::{Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use std::cmp::Ordering;
use std::fmt;
use std::fmt::Write as _;

/// The canonical record layout version, carried inside every record's digested
/// bytes.
///
/// Every record family shares it, so it versions the layout rather than any
/// one family's members, and it belongs beside the encoder that writes those
/// bytes rather than in any one encoder above.
pub const CANONICAL_RECORD_SCHEMA: i32 = 1;

/// Largest integer magnitude IEEE-754 double precision addresses without
/// ambiguity: 2^53 − 1, the ECMAScript safe-integer bound RFC 8785
/// Appendix B note (1) recommends staying within.
const SAFE_INTEGER_MAGNITUDE: i64 = 9_007_199_254_740_991;

/// The same bound as an exactly representable `f64`, for range-checking a
/// parsed number before it is read as an integer.
const SAFE_INTEGER_MAGNITUDE_F64: f64 = 9_007_199_254_740_991.0;

/// The first integer double precision no longer represents exactly: 2^53, one
/// above [`SAFE_INTEGER_MAGNITUDE`].
const EXACT_INTEGER_LIMIT: f64 = 9_007_199_254_740_992.0;

/// Largest decimal exponent ECMAScript renders in positional notation.
const POSITIONAL_EXPONENT_LIMIT: usize = 21;

/// Most zeros ECMAScript writes after the decimal point before switching to
/// exponential notation: `1e-6` is positional, `1e-7` is not.
const LEADING_ZERO_LIMIT: usize = 5;

/// Why a value cannot become a canonical JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum CanonicalJsonError {
    /// JSON has no spelling for NaN or Infinity (RFC 8785 §3.2.2.3).
    NonFiniteNumber(f64),
    /// An integer outside the range IEEE-754 doubles represent exactly.
    InexactInteger(i64),
    /// I-JSON forbids duplicate object member names (RFC 8785 §3.1).
    DuplicateMember(String),
    /// The bytes offered are not one RFC 8259 JSON document.
    Malformed(String),
}

impl fmt::Display for CanonicalJsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteNumber(value) => {
                write!(f, "JSON has no representation for the number {value}")
            }
            Self::InexactInteger(value) => write!(
                f,
                "integer {value} is outside ±{SAFE_INTEGER_MAGNITUDE} and has no exact IEEE-754 double representation"
            ),
            Self::DuplicateMember(name) => {
                write!(f, "object declares the member name '{name}' twice")
            }
            Self::Malformed(detail) => write!(f, "not one JSON document: {detail}"),
        }
    }
}

impl std::error::Error for CanonicalJsonError {}

/// A parse rejection, carrying what the scanner said rather than a category.
fn malformed(error: &serde_json::Error) -> CanonicalJsonError {
    CanonicalJsonError::Malformed(error.to_string())
}

/// One JSON document read into its canonical form.
///
/// The wrapper exists so the value model can be deserialized *without* going
/// through `serde_json::Value`, whose map silently resolves a duplicate member
/// name last-wins. I-JSON forbids that document, and a value GIWRI is about to
/// give an identity to must be refused rather than quietly reinterpreted.
struct Parsed(CanonicalJson);

impl<'de> serde::Deserialize<'de> for Parsed {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(CanonicalVisitor).map(Self)
    }
}

struct CanonicalVisitor;

impl<'de> Visitor<'de> for CanonicalVisitor {
    type Value = CanonicalJson;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value with a canonical form")
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(CanonicalJson::null())
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(CanonicalJson::boolean(value))
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Self::Value, E> {
        CanonicalJson::exact_integer(value).map_err(E::custom)
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Self::Value, E> {
        let narrowed = i64::try_from(value).map_err(|_| {
            E::custom(CanonicalJsonError::Malformed(format!(
                "integer {value} is outside ±{SAFE_INTEGER_MAGNITUDE} and has no exact IEEE-754 \
                 double representation"
            )))
        })?;
        self.visit_i64(narrowed)
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Self::Value, E> {
        CanonicalJson::number(value).map_err(E::custom)
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(CanonicalJson::string(value))
    }

    fn visit_seq<A>(self, mut access: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut items = Vec::new();
        while let Some(Parsed(item)) = access.next_element()? {
            items.push(item);
        }
        Ok(CanonicalJson::array(items))
    }

    fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        // Members are collected as a list precisely so a repeated name survives
        // to be refused, rather than being resolved by whichever entry a map
        // inserted last.
        let mut members = Vec::new();
        while let Some((name, Parsed(value))) = access.next_entry::<String, Parsed>()? {
            members.push((name, value));
        }
        CanonicalJson::object(members).map_err(A::Error::custom)
    }
}

/// The canonical JSON value model: everything RFC 8785 can encode, and
/// nothing it cannot.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<CanonicalJson>),
    /// Members are kept in canonical order from construction onwards.
    Object(Vec<(String, CanonicalJson)>),
}

/// A JSON value that is known to have a canonical RFC 8785 encoding.
#[derive(Debug, Clone, PartialEq)]
pub struct CanonicalJson(Value);

impl CanonicalJson {
    #[must_use]
    pub const fn null() -> Self {
        Self(Value::Null)
    }

    #[must_use]
    pub const fn boolean(value: bool) -> Self {
        Self(Value::Bool(value))
    }

    #[must_use]
    pub fn string(value: impl Into<String>) -> Self {
        Self(Value::String(value.into()))
    }

    /// An integer narrow enough that exact representation needs no check.
    #[must_use]
    pub const fn integer(value: i32) -> Self {
        Self(Value::Number(value as f64))
    }

    /// A wider integer, refused when IEEE-754 double precision would round it.
    ///
    /// # Errors
    ///
    /// Returns [`CanonicalJsonError::InexactInteger`] when `value` lies
    /// outside ±(2^53 − 1).
    pub fn exact_integer(value: i64) -> Result<Self, CanonicalJsonError> {
        if !(-SAFE_INTEGER_MAGNITUDE..=SAFE_INTEGER_MAGNITUDE).contains(&value) {
            return Err(CanonicalJsonError::InexactInteger(value));
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "the range check admits only exactly representable integers"
        )]
        let exact = value as f64;
        Ok(Self(Value::Number(exact)))
    }

    /// An integer clamped into the range JCS represents exactly.
    ///
    /// Total where [`Self::exact_integer`] is fallible, and offered for the one
    /// shape where refusing would be worse than approximating: a measured
    /// quantity — an elapsed interval, a wall-clock reading, an ordinal — that a
    /// record has to state *something* about. The bound is ±(2^53 − 1), a
    /// little under three hundred thousand years in milliseconds, so a clamp is
    /// reached only by a value that was already not a measurement.
    ///
    /// A caller stating a value it must not approximate uses
    /// [`Self::exact_integer`] and handles the refusal.
    #[must_use]
    pub const fn saturating_integer(value: i128) -> Self {
        let bound = SAFE_INTEGER_MAGNITUDE as i128;
        let clamped = if value > bound {
            bound
        } else if value < -bound {
            -bound
        } else {
            value
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "the clamp above admits only exactly representable integers"
        )]
        let exact = clamped as f64;
        Self(Value::Number(exact))
    }

    /// # Errors
    ///
    /// Returns [`CanonicalJsonError::NonFiniteNumber`] for NaN and infinities,
    /// which JSON cannot express.
    pub fn number(value: f64) -> Result<Self, CanonicalJsonError> {
        if value.is_finite() {
            Ok(Self(Value::Number(value)))
        } else {
            Err(CanonicalJsonError::NonFiniteNumber(value))
        }
    }

    #[must_use]
    pub fn array(items: impl IntoIterator<Item = Self>) -> Self {
        Self(Value::Array(items.into_iter().collect()))
    }

    /// An object whose members are sorted into canonical order.
    ///
    /// # Errors
    ///
    /// Returns [`CanonicalJsonError::DuplicateMember`] when two members share
    /// a name, which I-JSON forbids.
    pub fn object(
        members: impl IntoIterator<Item = (String, Self)>,
    ) -> Result<Self, CanonicalJsonError> {
        let sorted = sort_members(members.into_iter().collect());
        for pair in sorted.windows(2) {
            if pair[0].0 == pair[1].0 {
                return Err(CanonicalJsonError::DuplicateMember(pair[0].0.clone()));
            }
        }
        Ok(Self(Value::Object(sorted)))
    }

    /// An object built from members whose names are already known distinct —
    /// literal record keys, or the keys of a map that cannot hold duplicates.
    ///
    /// # Panics
    ///
    /// Panics when two members share a name. The name states the caller's
    /// precondition; a duplicate here is a construction bug, not authored
    /// input (which reaches [`Self::object`], the fallible door). A silent
    /// accept would let a canonical body carry a repeated key that
    /// [`Self::parse`] would reject.
    #[must_use]
    pub fn object_of_distinct_members(members: Vec<(String, Self)>) -> Self {
        let sorted = sort_members(members);
        for pair in sorted.windows(2) {
            assert!(
                pair[0].0 != pair[1].0,
                "object_of_distinct_members was given a duplicate member name '{}'",
                pair[0].0
            );
        }
        Self(Value::Object(sorted))
    }

    /// The canonical form of the one RFC 8259 JSON document `bytes` holds.
    ///
    /// This is the read direction of the same encoder, and it exists because a
    /// producer outside GIWRI — a Summon writing a `collection` slot — offers
    /// ordinary JSON that has to become a canonical value before it can carry
    /// an identity. It is deliberately the *only* such path: a second JSON
    /// scanner elsewhere in the workspace could disagree with this one about
    /// what a document means, and the disagreement would be an identity
    /// disagreement.
    ///
    /// The constraints construction already enforces are enforced here too, on
    /// somebody else's bytes rather than on a caller's values: a duplicate
    /// member name is refused rather than resolved last-wins, and an integer
    /// too large for an IEEE-754 double is refused rather than rounded. Trailing
    /// content after the document is refused, so a concatenation of values —
    /// JSONL among them — is never mistaken for one.
    ///
    /// # Errors
    ///
    /// Returns [`CanonicalJsonError::Malformed`] when the bytes are not one JSON
    /// document *or* are JSON with no canonical form. The two collapse into one
    /// variant deliberately: the scanner is what discovers both, its error
    /// channel carries a message rather than a type, and inventing a
    /// reconstruction of the type from that message would be a second
    /// classifier that could disagree with the first. The refusing rule's own
    /// wording is carried in the detail, so nothing diagnostic is lost.
    pub fn parse(bytes: &[u8]) -> Result<Self, CanonicalJsonError> {
        let mut deserializer = serde_json::Deserializer::from_slice(bytes);
        let parsed = Parsed::deserialize(&mut deserializer).map_err(|error| malformed(&error))?;
        deserializer.end().map_err(|error| malformed(&error))?;
        Ok(parsed.0)
    }

    /// The members of this value when it is an object, in canonical order.
    #[must_use]
    pub fn members(&self) -> Option<&[(String, Self)]> {
        match &self.0 {
            Value::Object(members) => Some(members),
            _ => None,
        }
    }

    /// The string this value is, absent when it is any other kind.
    ///
    /// This and [`Self::integral`] are the read direction of the same encoder,
    /// for the same reason [`Self::parse`] is: a record body read back from
    /// storage is scanned once, here, rather than by a second reader elsewhere
    /// that could disagree about what a member says.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match &self.0 {
            Value::String(value) => Some(value),
            _ => None,
        }
    }

    /// The whole number this value is, absent when it is not a number or the
    /// number it is has a fractional part.
    #[must_use]
    pub fn integral(&self) -> Option<i64> {
        match &self.0 {
            Value::Number(value)
                if value.fract() == 0.0
                    && *value >= -SAFE_INTEGER_MAGNITUDE_F64
                    && *value <= SAFE_INTEGER_MAGNITUDE_F64 =>
            {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "the guard above admits only magnitudes the encoder represents \
                              exactly, so this cast is lossless rather than saturating"
                )]
                Some(*value as i64)
            }
            // A parsed exponent-form number such as 1e20 is a finite f64 with
            // no fractional part but is not an integer this codec represents:
            // answering it would silently substitute a saturated value, so it
            // is reported as not-an-integral instead.
            _ => None,
        }
    }

    /// The boolean this value is, absent when it is any other kind.
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match &self.0 {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The items of this value when it is an array.
    ///
    /// The `collection` slot adapter asks exactly this: RFC 8259 admits six
    /// kinds of document and the slot contract admits one.
    #[must_use]
    pub fn items(&self) -> Option<&[Self]> {
        match &self.0 {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The canonical RFC 8785 byte encoding: UTF-8, no whitespace, members in
    /// UTF-16 code unit order, ECMAScript number and string serialization.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        let mut encoded = String::new();
        self.write(&mut encoded);
        encoded.into_bytes()
    }

    fn write(&self, out: &mut String) {
        match &self.0 {
            Value::Null => out.push_str("null"),
            Value::Bool(true) => out.push_str("true"),
            Value::Bool(false) => out.push_str("false"),
            Value::Number(value) => out.push_str(&serialize_number(*value)),
            Value::String(value) => write_string(value, out),
            Value::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Value::Object(members) => {
                out.push('{');
                for (index, (name, value)) in members.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    write_string(name, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

/// Sorts members by the RFC 8785 §3.2.3 rule: raw, unescaped names compared as
/// arrays of UTF-16 code units.
fn sort_members(mut members: Vec<(String, CanonicalJson)>) -> Vec<(String, CanonicalJson)> {
    members.sort_by(|left, right| compare_utf16_code_units(&left.0, &right.0));
    members
}

/// Compares two strings as arrays of UTF-16 code units treated as unsigned
/// integers.
///
/// This is not Rust's byte-wise `str` ordering: a supplementary character such
/// as U+1F600 is a surrogate pair beginning `0xD83D` and therefore sorts
/// *before* U+FB33, while its code point sorts after.
fn compare_utf16_code_units(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

/// Serializes a string per RFC 8785 §3.2.2.2.
fn write_string(value: &str, out: &mut String) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            control if control < '\u{20}' => {
                write_lowercase_escape(control, out);
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

/// Writes the `\\uhhhh` form RFC 8785 §3.2.2.2 requires for the C0 controls
/// that have no short escape. Writing into a `String` cannot fail.
fn write_lowercase_escape(control: char, out: &mut String) {
    let _ = write!(out, "\\u{:04x}", u32::from(control));
}

/// Serializes a finite number per RFC 8785 §3.2.2.3, which defers to
/// ECMAScript `Number::toString`.
///
/// The shortest round-tripping decimal digits come from Rust's `Display`,
/// which — like the V8 and Ryu references RFC 8785 names — emits the shortest
/// decimal that reads back as the same double. `Display` always writes
/// positional notation, so this function only has to place the decimal point
/// where ECMAScript places it and decide when to switch to exponential form.
fn serialize_number(value: f64) -> String {
    if value == 0.0 {
        // Covers -0.0, which RFC 8785 serializes as 0.
        return "0".to_owned();
    }
    if value < 0.0 {
        return format!("-{}", serialize_number(-value));
    }

    // `positional` is `<integer digits>[.<fraction digits>]`.
    let positional = format!("{value}");
    let mut point = positional.len();
    let mut all_digits = String::with_capacity(positional.len());
    for (index, character) in positional.char_indices() {
        if character == '.' {
            point = index;
        } else {
            all_digits.push(character);
        }
    }

    // ECMAScript describes the value as `digits × 10^(exponent - count)`,
    // where `count` is the significant digit count and `exponent` counts the
    // digits before the decimal point, ignoring insignificant zeros.
    let leading_zeros = all_digits.chars().take_while(|digit| *digit == '0').count();
    let shortest = all_digits[leading_zeros..].trim_end_matches('0');
    let rounded = round_ties_to_even(value, shortest);
    let digits = rounded.as_str();
    let count = digits.len();

    if leading_zeros > point {
        let zeros_after_point = leading_zeros - point;
        if zeros_after_point <= LEADING_ZERO_LIMIT {
            return format!("0.{}{digits}", "0".repeat(zeros_after_point));
        }
        return format!("{}e-{}", with_decimal_point(digits), zeros_after_point + 1);
    }

    let exponent = point - leading_zeros;
    if exponent == 0 {
        return format!("0.{digits}");
    }
    if exponent > POSITIONAL_EXPONENT_LIMIT {
        return format!("{}e+{}", with_decimal_point(digits), exponent - 1);
    }
    if exponent >= count {
        return format!("{digits}{}", "0".repeat(exponent - count));
    }
    format!("{}.{}", &digits[..exponent], &digits[exponent..])
}

/// Enough fractional decimal places to expand any finite double exactly: the
/// smallest subnormal, 5e-324, needs 1074 of them.
const EXACT_FRACTION_DIGITS: usize = 1080;

/// Applies the ECMAScript tie rule the shortest-digits algorithms disagree on.
///
/// When a value sits exactly halfway between two equally short decimal
/// representations, ECMAScript — and therefore RFC 8785 §3.2.2.3, via its
/// "Note 2" enhancement — chooses the one whose final digit is even, while
/// Rust's `Display` rounds the tie away from zero. RFC 8785 Appendix B note
/// (4) pins exactly this case with 1424953923781206.25, which must serialize
/// as `1424953923781206.2` rather than `...3`.
///
/// A tie exists precisely when the value's *exact* decimal expansion is the
/// shortest digits with one further digit, a `5`, appended — so the check
/// compares against that expansion rather than guessing.
///
/// Expanding a double to its last exact digit is expensive, so two cases that
/// provably cannot be ties are settled first: a shortest form already ending
/// in an even digit is what the tie rule would pick anyway, and a double that
/// is exactly an integer below 2^53 *is* its own exact decimal expansion, so
/// its expansion can never be one digit longer than its shortest form. The
/// second case matters because the schema marker every canonical record
/// carries is the odd integer 1.
fn round_ties_to_even(value: f64, shortest: &str) -> String {
    let mut digits: Vec<u8> = shortest.bytes().collect();
    let last = digits.len() - 1;
    if (digits[last] - b'0').is_multiple_of(2) || is_exact_integer(value) {
        return shortest.to_owned();
    }
    digits[last] -= 1;
    let lowered = String::from_utf8_lossy(&digits).into_owned();
    if exact_significant_digits(value) == format!("{lowered}5") {
        return lowered;
    }
    shortest.to_owned()
}

/// Whether a positive double carries no fractional part and is small enough
/// that every integer of its magnitude is represented exactly, which makes its
/// exact decimal expansion its own digits and nothing further.
fn is_exact_integer(value: f64) -> bool {
    value.fract() == 0.0 && value < EXACT_INTEGER_LIMIT
}

/// The significant digits of a positive double's exact decimal expansion,
/// which always terminates.
fn exact_significant_digits(value: f64) -> String {
    let exact = format!("{value:.EXACT_FRACTION_DIGITS$}");
    let mut digits = String::with_capacity(exact.len());
    for character in exact.chars() {
        if character != '.' {
            digits.push(character);
        }
    }
    digits
        .trim_start_matches('0')
        .trim_end_matches('0')
        .to_owned()
}

/// Renders the mantissa of exponential notation: a single digit, or the first
/// digit followed by the rest after a decimal point.
fn with_decimal_point(digits: &str) -> String {
    if digits.len() == 1 {
        return digits.to_owned();
    }
    format!("{}.{}", &digits[..1], &digits[1..])
}

#[cfg(test)]
mod parse_tests {
    use super::*;

    fn canonical(text: &str) -> String {
        String::from_utf8(
            CanonicalJson::parse(text.as_bytes())
                .expect("the document has a canonical form")
                .to_canonical_bytes(),
        )
        .expect("canonical bytes are UTF-8")
    }

    fn rejection(text: &str) -> CanonicalJsonError {
        CanonicalJson::parse(text.as_bytes()).expect_err("the document has no canonical form")
    }

    /// Reading and writing are the same encoder, so a parsed document
    /// re-encodes to canonical bytes and re-parsing those is a fixed point.
    #[test]
    fn every_json_value_kind_reads_into_its_canonical_form() {
        let cases = [
            ("null", "null"),
            ("true", "true"),
            ("false", "false"),
            ("  1 ", "1"),
            ("-0.5", "-0.5"),
            ("1.0", "1"),
            ("\"text\"", "\"text\""),
            ("[]", "[]"),
            ("{}", "{}"),
            ("[1, [2, {\"a\":3}]]", "[1,[2,{\"a\":3}]]"),
            (
                "{\"\\u00e9\":1,\"a\":null,\"B\":[true]}",
                "{\"B\":[true],\"a\":null,\"é\":1}",
            ),
        ];

        for (authored, expected) in cases {
            assert_eq!(canonical(authored), expected, "for {authored}");
            assert_eq!(canonical(expected), expected, "re-reading is a fixed point");
        }
    }

    /// The whole reason this parser exists rather than a stock one: I-JSON
    /// forbids the document, so it is refused rather than resolved last-wins.
    /// The detail of a refusal. Every rejection this parser produces is a
    /// `Malformed`, so the prefix is what proves the variant without an arm
    /// that could never be taken.
    fn refusal(text: &str) -> String {
        rejection(text)
            .to_string()
            .strip_prefix("not one JSON document: ")
            .expect("every parse rejection reports the document as the problem")
            .to_owned()
    }

    /// The bound is the encoder's, so the clamp is too: a caller that must
    /// state a measured quantity approximates here rather than keeping its own
    /// copy of ±(2^53 − 1).
    #[test]
    fn a_saturating_integer_clamps_into_the_range_jcs_represents_exactly() {
        let bound = i128::from(SAFE_INTEGER_MAGNITUDE);
        let cases = [
            (0_i128, "0"),
            (7, "7"),
            (-7, "-7"),
            (bound, "9007199254740991"),
            (-bound, "-9007199254740991"),
            (bound + 1, "9007199254740991"),
            (-bound - 1, "-9007199254740991"),
            (i128::MAX, "9007199254740991"),
            (i128::MIN, "-9007199254740991"),
        ];

        for (value, expected) in cases {
            assert_eq!(
                String::from_utf8(CanonicalJson::saturating_integer(value).to_canonical_bytes())
                    .unwrap(),
                expected,
                "for {value}"
            );
        }

        // Inside the range it agrees exactly with the fallible constructor,
        // which is what makes the clamp an edge case rather than a second
        // number model.
        assert_eq!(
            CanonicalJson::saturating_integer(bound),
            CanonicalJson::exact_integer(SAFE_INTEGER_MAGNITUDE).unwrap()
        );
        assert!(CanonicalJson::exact_integer(SAFE_INTEGER_MAGNITUDE + 1).is_err());
    }

    /// A visitor that accepts every JSON value still has to say what it
    /// expects, because serde reaches for that wording whenever it builds a
    /// message about what it was given instead.
    #[test]
    fn the_visitor_states_what_it_accepts() {
        struct Expectation;

        impl fmt::Display for Expectation {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                Visitor::expecting(&CanonicalVisitor, f)
            }
        }

        assert_eq!(
            Expectation.to_string(),
            "a JSON value with a canonical form"
        );
    }

    #[test]
    fn a_repeated_member_name_is_refused_rather_than_resolved() {
        assert!(
            refusal(r#"{"slot":1,"slot":2}"#)
                .contains("object declares the member name 'slot' twice"),
            "the refusing rule's own wording survives the scanner's error channel"
        );
        assert!(
            refusal(r#"[{"a":1},{"b":2,"b":3}]"#)
                .contains("object declares the member name 'b' twice"),
            "a repeat nested inside an array is still the document's problem"
        );
        assert_eq!(
            canonical(r#"[{"a":1},{"a":2}]"#),
            r#"[{"a":1},{"a":2}]"#,
            "two objects each declaring 'a' once are not a repeat"
        );
    }

    #[test]
    fn an_integer_too_large_for_a_double_is_refused_rather_than_rounded() {
        assert_eq!(canonical("9007199254740991"), "9007199254740991");
        assert_eq!(canonical("-9007199254740991"), "-9007199254740991");

        for beyond in [
            "9007199254740992",
            "-9007199254740992",
            "18446744073709551615",
        ] {
            assert!(
                refusal(beyond).contains("no exact IEEE-754 double representation"),
                "for {beyond}"
            );
        }
    }

    /// Trailing content is what separates one document from a concatenation of
    /// them, which is exactly how JSONL is refused.
    #[test]
    fn only_one_document_is_read_and_trailing_content_is_refused() {
        for concatenated in ["[1]\n[2]\n", "{} {}", "1 2", "[1][2]"] {
            assert!(
                matches!(rejection(concatenated), CanonicalJsonError::Malformed(_)),
                "for {concatenated:?}"
            );
        }
        assert_eq!(
            canonical("[1]\n"),
            "[1]",
            "trailing whitespace is not content"
        );
    }

    #[test]
    fn bytes_that_are_not_json_at_all_are_refused_with_what_the_scanner_said() {
        for text in [
            "",
            "  ",
            "{",
            "[1,]",
            "'single'",
            "NaN",
            "undefined",
            "\u{feff}[]",
        ] {
            assert!(
                !refusal(text).is_empty(),
                "the scanner's own diagnosis is kept for {text:?}"
            );
        }

        // Invalid UTF-8 is not a JSON document either, and is reported rather
        // than lossily converted.
        assert!(
            CanonicalJson::parse(&[b'"', 0xff, b'"'])
                .expect_err("not UTF-8")
                .to_string()
                .starts_with("not one JSON document: ")
        );
    }

    #[test]
    fn a_parsed_value_answers_whether_it_is_an_array_or_an_object() {
        let array = CanonicalJson::parse(b"[1,2]").unwrap();
        assert_eq!(array.items().expect("an array").len(), 2);
        assert_eq!(array.members(), None);

        let object = CanonicalJson::parse(br#"{"b":2,"a":1}"#).unwrap();
        let members = object.members().expect("an object");
        assert_eq!(
            members
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"],
            "members are in canonical order from the moment they are read"
        );
        assert_eq!(object.items(), None);

        let scalar = CanonicalJson::parse(b"7").unwrap();
        assert_eq!(scalar.items(), None);
        assert_eq!(scalar.members(), None);
    }

    #[test]
    fn a_parsed_value_answers_whether_it_is_a_boolean() {
        assert_eq!(CanonicalJson::boolean(true).as_bool(), Some(true));
        assert_eq!(CanonicalJson::boolean(false).as_bool(), Some(false));
        assert_eq!(CanonicalJson::null().as_bool(), None);
        assert_eq!(CanonicalJson::string("true").as_bool(), None);
        assert_eq!(CanonicalJson::integer(1).as_bool(), None);
    }

    #[test]
    fn a_malformed_document_renders_what_was_wrong() {
        assert_eq!(
            CanonicalJsonError::Malformed("expected value".to_owned()).to_string(),
            "not one JSON document: expected value"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, value: CanonicalJson) -> (String, CanonicalJson) {
        (name.to_owned(), value)
    }

    fn encoded(value: &CanonicalJson) -> String {
        String::from_utf8(value.to_canonical_bytes()).unwrap()
    }

    #[test]
    #[should_panic(expected = "duplicate member name 'a'")]
    fn object_of_distinct_members_refuses_a_duplicate_name() {
        // The infallible constructor states distinctness as its precondition;
        // violating it is a construction bug, not a value to encode. Without
        // this the body would carry a repeated key that `parse` rejects.
        let _ = CanonicalJson::object_of_distinct_members(vec![
            member("a", CanonicalJson::integer(1)),
            member("a", CanonicalJson::integer(2)),
        ]);
    }

    #[test]
    fn integral_answers_only_within_the_exact_integer_range() {
        assert_eq!(CanonicalJson::integer(7).integral(), Some(7));
        assert_eq!(CanonicalJson::integer(0).integral(), Some(0));
        assert_eq!(CanonicalJson::integer(-7).integral(), Some(-7));
        assert_eq!(
            CanonicalJson::exact_integer(SAFE_INTEGER_MAGNITUDE)
                .unwrap()
                .integral(),
            Some(SAFE_INTEGER_MAGNITUDE)
        );
        assert_eq!(
            CanonicalJson::exact_integer(-SAFE_INTEGER_MAGNITUDE)
                .unwrap()
                .integral(),
            Some(-SAFE_INTEGER_MAGNITUDE)
        );

        // A parsed exponent-form number sits above the exact-integer range:
        // it is a whole f64, but not an integral this codec represents, so it
        // must not be cast into a saturated i64.
        let huge = CanonicalJson::parse(b"1e20").unwrap();
        assert_eq!(
            huge.integral(),
            None,
            "1e20 must not silently become i64::MAX"
        );
        let tiny = CanonicalJson::parse(b"-1e20").unwrap();
        assert_eq!(
            tiny.integral(),
            None,
            "-1e20 must not silently become i64::MIN"
        );

        // A number with a fractional part is not integral, as before.
        assert_eq!(CanonicalJson::number(1.5).unwrap().integral(), None);
        // A non-number is not integral.
        assert_eq!(CanonicalJson::string("7").integral(), None);
    }

    /// RFC 8785 §3.2.2/§3.2.3/§3.2.4: the specification's own worked example,
    /// its canonical serialization, and the exact UTF-8 bytes it must produce.
    /// This is the primary published conformance vector.
    #[test]
    fn the_rfc_8785_worked_example_produces_the_published_bytes() {
        // The published input string, as the code points its JSON escapes
        // denote: euro sign, dollar, U+000F, newline, `A'B`, quote, two
        // backslashes, quote, slash.
        let sample_string = "\u{20ac}$\u{f}\nA'B\"\\\\\"/";
        #[expect(
            clippy::excessive_precision,
            reason = "the published input literal is deliberately more precise than the double it denotes"
        )]
        let rounded_input = 333_333_333.333_333_29_f64;
        let value = CanonicalJson::object([
            member(
                "numbers",
                CanonicalJson::array([
                    CanonicalJson::number(rounded_input).unwrap(),
                    CanonicalJson::number(1E30).unwrap(),
                    CanonicalJson::number(4.50).unwrap(),
                    CanonicalJson::number(2e-3).unwrap(),
                    CanonicalJson::number(0.000_000_000_000_000_000_000_000_001).unwrap(),
                ]),
            ),
            member("string", CanonicalJson::string(sample_string)),
            member(
                "literals",
                CanonicalJson::array([
                    CanonicalJson::null(),
                    CanonicalJson::boolean(true),
                    CanonicalJson::boolean(false),
                ]),
            ),
        ])
        .unwrap();

        let euro = '\u{20ac}';
        let escaped_shift_in = format!("\\u{:04x}", 0x0f_u32);
        assert_eq!(
            encoded(&value),
            format!(
                concat!(
                    r#"{{"literals":[null,true,false],"#,
                    r#""numbers":[333333333.3333333,1e+30,4.5,0.002,1e-27],"#,
                    r#""string":"{euro}${escaped_shift_in}\nA'B\"\\\\\"/"}}"#
                ),
                euro = euro,
                escaped_shift_in = escaped_shift_in
            )
        );

        // RFC 8785 §3.2.4 publishes the expected bytes in hexadecimal.
        let published_bytes: Vec<u8> = concat!(
            "7b 22 6c 69 74 65 72 61 6c 73 22 3a 5b 6e 75 6c 6c 2c 74 72 ",
            "75 65 2c 66 61 6c 73 65 5d 2c 22 6e 75 6d 62 65 72 73 22 3a ",
            "5b 33 33 33 33 33 33 33 33 33 2e 33 33 33 33 33 33 33 2c 31 ",
            "65 2b 33 30 2c 34 2e 35 2c 30 2e 30 30 32 2c 31 65 2d 32 37 ",
            "5d 2c 22 73 74 72 69 6e 67 22 3a 22 e2 82 ac 24 5c 75 30 30 ",
            "30 66 5c 6e 41 27 42 5c 22 5c 5c 5c 5c 5c 22 2f 22 7d"
        )
        .split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect();
        assert_eq!(value.to_canonical_bytes(), published_bytes);
    }

    /// RFC 8785 §3.2.3 publishes this object precisely to catch
    /// implementations that sort by code point or by UTF-8 bytes: the emoji's
    /// leading surrogate `0xD83D` must sort before U+FB33.
    #[test]
    fn the_rfc_8785_sorting_vector_orders_by_utf16_code_units() {
        let euro = '\u{20ac}';
        let control = '\u{80}';
        let o_diaeresis = '\u{f6}';
        let emoji = '\u{1f600}';
        let dalet = '\u{fb33}';

        let value = CanonicalJson::object([
            member(&euro.to_string(), CanonicalJson::string("Euro Sign")),
            member("\r", CanonicalJson::string("Carriage Return")),
            member(
                &dalet.to_string(),
                CanonicalJson::string("Hebrew Letter Dalet With Dagesh"),
            ),
            member("1", CanonicalJson::string("One")),
            member(
                &emoji.to_string(),
                CanonicalJson::string("Emoji: Grinning Face"),
            ),
            member(&control.to_string(), CanonicalJson::string("Control")),
            member(
                &o_diaeresis.to_string(),
                CanonicalJson::string("Latin Small Letter O With Diaeresis"),
            ),
        ])
        .unwrap();

        assert_eq!(
            encoded(&value),
            format!(
                concat!(
                    r#"{{"\r":"Carriage Return","1":"One","#,
                    r#""{control}":"Control","#,
                    r#""{o_diaeresis}":"Latin Small Letter O With Diaeresis","#,
                    r#""{euro}":"Euro Sign","{emoji}":"Emoji: Grinning Face","#,
                    r#""{dalet}":"Hebrew Letter Dalet With Dagesh"}}"#
                ),
                control = control,
                o_diaeresis = o_diaeresis,
                euro = euro,
                emoji = emoji,
                dalet = dalet
            ),
            "the published expected property order after sorting"
        );

        assert_eq!(
            compare_utf16_code_units(&emoji.to_string(), &dalet.to_string()),
            Ordering::Less,
            "UTF-16 code unit order, not code point order"
        );
        assert!(
            emoji.to_string() > dalet.to_string(),
            "byte-wise string order disagrees, which is why it is not used"
        );
    }

    /// RFC 8785 Appendix B, "ECMAScript-Compatible JSON Number Serialization
    /// Samples", including its NaN and Infinity rows, which a compliant
    /// implementation must refuse rather than serialize.
    #[test]
    fn the_rfc_8785_appendix_b_number_samples_serialize_exactly() {
        let samples = [
            (0x0000_0000_0000_0000_u64, "0"),
            (0x8000_0000_0000_0000, "0"),
            (0x0000_0000_0000_0001, "5e-324"),
            (0x8000_0000_0000_0001, "-5e-324"),
            (0x7fef_ffff_ffff_ffff, "1.7976931348623157e+308"),
            (0xffef_ffff_ffff_ffff, "-1.7976931348623157e+308"),
            (0x4340_0000_0000_0000, "9007199254740992"),
            (0xc340_0000_0000_0000, "-9007199254740992"),
            (0x4430_0000_0000_0000, "295147905179352830000"),
            (0x44b5_2d02_c7e1_4af5, "9.999999999999997e+22"),
            (0x44b5_2d02_c7e1_4af6, "1e+23"),
            (0x44b5_2d02_c7e1_4af7, "1.0000000000000001e+23"),
            (0x444b_1ae4_d6e2_ef4e, "999999999999999700000"),
            (0x444b_1ae4_d6e2_ef4f, "999999999999999900000"),
            (0x444b_1ae4_d6e2_ef50, "1e+21"),
            (0x3eb0_c6f7_a0b5_ed8c, "9.999999999999997e-7"),
            (0x3eb0_c6f7_a0b5_ed8d, "0.000001"),
            (0x41b3_de43_5555_5553, "333333333.3333332"),
            (0x41b3_de43_5555_5554, "333333333.33333325"),
            (0x41b3_de43_5555_5555, "333333333.3333333"),
            (0x41b3_de43_5555_5556, "333333333.3333334"),
            (0x41b3_de43_5555_5557, "333333333.33333343"),
            (0xbecb_f647_612f_3696, "-0.0000033333333333333333"),
            (0x4314_3ff3_c1cb_0959, "1424953923781206.2"),
        ];
        for (bits, expected) in samples {
            let rendered = encoded(&CanonicalJson::number(f64::from_bits(bits)).unwrap());
            assert_eq!((bits, rendered.as_str()), (bits, expected));
        }

        // NaN never compares equal to itself, so these two rows are pinned by
        // their rendering rather than by value equality.
        for (bits, rendered) in [
            (0x7fff_ffff_ffff_ffff_u64, "NonFiniteNumber(NaN)"),
            (0x7ff0_0000_0000_0000, "NonFiniteNumber(inf)"),
        ] {
            let rejected = CanonicalJson::number(f64::from_bits(bits)).unwrap_err();
            assert_eq!(format!("{rejected:?}"), rendered);
        }
    }

    /// The integer fast path of [`round_ties_to_even`] is an optimization, so
    /// it is pinned against the exact decimal expansion it skips: for an
    /// integer double below 2^53 the expansion is the shortest digits
    /// themselves, one digit shorter than any tie, so the general path would
    /// answer `shortest` too.
    #[test]
    fn the_integer_fast_path_answers_what_the_exact_expansion_would() {
        for value in [
            1.0,
            3.0,
            7.0,
            9.0,
            15.0,
            1_000_000_000_000_001.0,
            4_503_599_627_370_497.0,
            9_007_199_254_740_991.0,
        ] {
            let shortest = format!("{value}");
            assert!(is_exact_integer(value), "{value} is an exact integer");
            assert_eq!(
                exact_significant_digits(value),
                shortest,
                "an integer double expands to exactly its own digits"
            );
            assert_eq!(round_ties_to_even(value, &shortest), shortest);
            assert_eq!(serialize_number(-value), format!("-{shortest}"));
        }

        // The gate must not swallow a genuine tie, which always has a
        // fractional part, nor an integer too large to be exact.
        assert!(!is_exact_integer(f64::from_bits(0x4314_3ff3_c1cb_0959)));
        assert!(!is_exact_integer(1e23));
    }

    /// The notation boundaries ECMAScript switches at, plus the integer forms
    /// canonical records actually use.
    #[test]
    fn number_serialization_covers_every_notation_boundary() {
        for (value, expected) in [
            (1.0, "1"),
            (0.5, "0.5"),
            (-0.0, "0"),
            (100.0, "100"),
            (1e20, "100000000000000000000"),
            (1e21, "1e+21"),
            (1.5e21, "1.5e+21"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (1.25e-7, "1.25e-7"),
        ] {
            assert_eq!((value, serialize_number(value).as_str()), (value, expected));
        }

        assert_eq!(encoded(&CanonicalJson::integer(-42)), "-42");
        assert_eq!(
            encoded(&CanonicalJson::exact_integer(SAFE_INTEGER_MAGNITUDE).unwrap()),
            "9007199254740991"
        );
        assert_eq!(
            encoded(&CanonicalJson::exact_integer(-SAFE_INTEGER_MAGNITUDE).unwrap()),
            "-9007199254740991"
        );
    }

    /// RFC 8785 §3.2.2.2: the five short escapes, a lowercase four-hex-digit
    /// escape for every other C0 control, and literal passthrough otherwise.
    #[test]
    fn strings_escape_exactly_the_characters_the_rfc_names() {
        let short_escapes = [
            ('\u{8}', 'b'),
            ('\t', 't'),
            ('\n', 'n'),
            ('\u{c}', 'f'),
            ('\r', 'r'),
        ];
        for (control, letter) in short_escapes {
            assert_eq!(
                encoded(&CanonicalJson::string(control.to_string())),
                format!("\"\\{letter}\"")
            );
        }

        for code in 0..0x20_u32 {
            let control = char::from_u32(code).unwrap();
            if short_escapes.iter().any(|(escaped, _)| *escaped == control) {
                continue;
            }
            assert_eq!(
                encoded(&CanonicalJson::string(control.to_string())),
                format!("\"\\u{code:04x}\""),
                "C0 control {code:#06x}"
            );
        }

        assert_eq!(
            encoded(&CanonicalJson::string("a\"b\\c/d\u{7f}\u{20ac}\u{1f600}")),
            "\"a\\\"b\\\\c/d\u{7f}\u{20ac}\u{1f600}\"",
            "outside the C0 range only quote and backslash are escaped"
        );
    }

    #[test]
    fn construction_refuses_every_value_the_rfc_cannot_encode() {
        assert_eq!(
            CanonicalJson::number(f64::NAN).unwrap_err().to_string(),
            "JSON has no representation for the number NaN"
        );
        assert_eq!(
            CanonicalJson::exact_integer(SAFE_INTEGER_MAGNITUDE + 1).unwrap_err(),
            CanonicalJsonError::InexactInteger(9_007_199_254_740_992)
        );
        assert_eq!(
            CanonicalJson::exact_integer(i64::MIN)
                .unwrap_err()
                .to_string(),
            concat!(
                "integer -9223372036854775808 is outside ±9007199254740991 ",
                "and has no exact IEEE-754 double representation"
            )
        );
        assert_eq!(
            CanonicalJson::object([
                member("a", CanonicalJson::null()),
                member("b", CanonicalJson::null()),
                member("a", CanonicalJson::null()),
            ])
            .unwrap_err()
            .to_string(),
            "object declares the member name 'a' twice"
        );
    }

    #[test]
    fn nested_and_empty_structures_encode_without_whitespace() {
        let value = CanonicalJson::object_of_distinct_members(vec![
            member("empty-object", CanonicalJson::object([]).unwrap()),
            member("empty-array", CanonicalJson::array([])),
            member(
                "nested",
                CanonicalJson::array([CanonicalJson::object_of_distinct_members(vec![
                    member("b", CanonicalJson::integer(2)),
                    member("a", CanonicalJson::integer(1)),
                ])]),
            ),
        ]);
        assert_eq!(
            encoded(&value),
            r#"{"empty-array":[],"empty-object":{},"nested":[{"a":1,"b":2}]}"#
        );

        let cloned = value.clone();
        assert_eq!(cloned, value);
        assert!(format!("{value:?}").contains("nested"));
    }

    #[test]
    fn array_element_order_is_never_changed() {
        let value = CanonicalJson::array([
            CanonicalJson::string("z"),
            CanonicalJson::string("a"),
            CanonicalJson::string("m"),
        ]);
        assert_eq!(encoded(&value), r#"["z","a","m"]"#);
    }
}
