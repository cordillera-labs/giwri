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

use std::cmp::Ordering;
use std::fmt;
use std::fmt::Write as _;

/// Largest integer magnitude IEEE-754 double precision addresses without
/// ambiguity: 2^53 − 1, the ECMAScript safe-integer bound RFC 8785
/// Appendix B note (1) recommends staying within.
const SAFE_INTEGER_MAGNITUDE: i64 = 9_007_199_254_740_991;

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
        }
    }
}

impl std::error::Error for CanonicalJsonError {}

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
    #[must_use]
    pub fn object_of_distinct_members(members: Vec<(String, Self)>) -> Self {
        Self(Value::Object(sort_members(members)))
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
mod tests {
    use super::*;

    fn member(name: &str, value: CanonicalJson) -> (String, CanonicalJson) {
        (name.to_owned(), value)
    }

    fn encoded(value: &CanonicalJson) -> String {
        String::from_utf8(value.to_canonical_bytes()).unwrap()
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
