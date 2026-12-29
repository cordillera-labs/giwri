use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use giwri_domain::CanonicalJson;
use giwri_grammar::CacheName;
use std::fmt;

/// The optional `WakingResult` member stating [`UnpublishedCache`]s.
const MEMBER: &str = "unpublished_caches";

/// Why an attempt's writes to a cache became no generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnpublishedReason {
    /// It ran against an empty private directory, which is never published.
    Fallback,
    /// It did not end normally, so its writes were thrown away.
    Discarded,
    /// Its writes could not be made a generation.
    Miss,
}

impl UnpublishedReason {
    /// The stable keyword this is recorded as.
    const fn keyword(self) -> &'static str {
        match self {
            Self::Fallback => "fallback",
            Self::Discarded => "discarded",
            Self::Miss => "miss",
        }
    }

    fn of_keyword(keyword: &str) -> Option<Self> {
        [Self::Fallback, Self::Discarded, Self::Miss]
            .into_iter()
            .find(|reason| reason.keyword() == keyword)
    }
}

impl fmt::Display for UnpublishedReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Fallback => "ran empty and unpublished",
            Self::Discarded => "discarded",
            Self::Miss => "not published",
        })
    }
}

/// One cache an attempt bound and did not publish.
///
/// It says how the attempt ran, not what the cache holds: contents and
/// generations stay outside history, and nothing is decided from this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnpublishedCache {
    cache: CacheName,
    reason: UnpublishedReason,
    detail: String,
}

impl UnpublishedCache {
    #[must_use]
    pub const fn new(cache: CacheName, reason: UnpublishedReason, detail: String) -> Self {
        Self {
            cache,
            reason,
            detail,
        }
    }

    /// The member stating `caches`, or none when there are none, so an attempt
    /// without one keeps the body it has always had.
    pub(super) fn member_of(caches: &[Self]) -> Option<(String, CanonicalJson)> {
        (!caches.is_empty()).then(|| {
            member(
                MEMBER,
                CanonicalJson::array(caches.iter().map(|unpublished| {
                    CanonicalJson::object_of_distinct_members(vec![
                        member("cache", CanonicalJson::string(unpublished.cache.as_str())),
                        member("detail", CanonicalJson::string(&unpublished.detail)),
                        member(
                            "reason",
                            CanonicalJson::string(unpublished.reason.keyword()),
                        ),
                    ])
                })),
            )
        })
    }

    /// The caches one recorded body states, the inverse of
    /// [`Self::member_of`].
    pub(super) fn decode_member(reader: &BodyReader<'_>) -> Result<Vec<Self>, RecordDecodeError> {
        if reader.optional_member(MEMBER).is_none() {
            return Ok(Vec::new());
        }
        reader
            .array(MEMBER)?
            .iter()
            .map(|stated| {
                BodyReader::item(MEMBER, stated, |unpublished| {
                    Ok(Self {
                        cache: unpublished.named("cache", |name| CacheName::new(name).ok())?,
                        reason: unpublished.named("reason", UnpublishedReason::of_keyword)?,
                        detail: unpublished.text("detail")?.to_owned(),
                    })
                })
            })
            .collect()
    }
}

impl fmt::Display for UnpublishedCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "cache '{}': {}: {}",
            self.cache, self.reason, self.detail
        )
    }
}
