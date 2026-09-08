//! One home for the deserialization rule every string-formed core type obeys.
//!
//! A digest, a record identity, a logical path, an operation message: each is
//! a string on the wire and a validated newtype in memory, and the wire may
//! never hand out a value the type's own constructor would refuse. That rule is
//! stated once here, as a macro, rather than as one hand-written `Deserialize`
//! impl per type that each has to be read to confirm it says the same thing.
//! Serialization is left to each type, because some derive it transparently
//! and some render through `Display`.

/// Implements [`serde::Deserialize`] for a type whose wire form is its string
/// form: the string is read, the type's own validating parse decides whether
/// it is acceptable, and a refusal is the deserialization error.
///
/// `deserialize_from_string!(Name)` parses through [`std::str::FromStr`];
/// `deserialize_from_string!(Name, Name::new)` names a validating constructor
/// that takes the owned `String` instead, for a type with no `FromStr`.
macro_rules! deserialize_from_string {
    ($name:ty) => {
        deserialize_from_string!($name, |value: ::std::string::String| {
            <$name as ::std::str::FromStr>::from_str(&value)
        });
    };
    ($name:ty, $parse:expr) => {
        impl<'de> ::serde::Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> ::std::result::Result<Self, D::Error>
            where
                D: ::serde::Deserializer<'de>,
            {
                let value =
                    <::std::string::String as ::serde::Deserialize>::deserialize(deserializer)?;
                $parse(value).map_err(<D::Error as ::serde::de::Error>::custom)
            }
        }
    };
}
