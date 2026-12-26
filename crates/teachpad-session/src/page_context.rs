//! Per-turn snapshots sent by a packed website. These stay out of chat frames.

use serde::{Deserialize, Deserializer, de};

const ID_LIMIT: usize = 120;
const PAGE_LIMIT: u32 = 100_000;
const TITLE_LIMIT: usize = 160;
const SYSTEM_LIMIT: usize = 2_000;
const USER_LIMIT: usize = 4_000;

/// The page the student was viewing when they sent one message or regeneration.
///
/// Decode the website's JSON to enforce bounds before accepting author guidance.
/// Text limits use UTF-16 units, matching JavaScript string lengths.
///
/// ```
/// use teachpad_session::PageContext;
/// let page: PageContext = serde_json::from_str(r#"{
///   "id":"unit-1","number":1,"title":"Introduction","system":"Offer hints.","user":""
/// }"#)?;
/// assert_eq!(page.id(), "unit-1");
/// # Ok::<(), serde_json::Error>(())
/// ```
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageContext {
    #[serde(deserialize_with = "page_id")]
    #[cfg_attr(
        test,
        schemars(length(max = "ID_LIMIT"), regex(pattern = "^[A-Za-z0-9._-]+$"))
    )]
    id: String,
    #[serde(deserialize_with = "page_number")]
    #[cfg_attr(test, schemars(range(min = 1, max = "PAGE_LIMIT")))]
    number: u32,
    #[serde(deserialize_with = "title")]
    #[cfg_attr(test, schemars(length(max = "TITLE_LIMIT"), regex(pattern = r"\S")))]
    title: String,
    #[serde(deserialize_with = "bounded::<_, SYSTEM_LIMIT>")]
    #[cfg_attr(test, schemars(length(max = "SYSTEM_LIMIT")))]
    system: String,
    #[serde(deserialize_with = "bounded::<_, USER_LIMIT>")]
    #[cfg_attr(test, schemars(length(max = "USER_LIMIT")))]
    user: String,
}

impl PageContext {
    /// Stable identifier within the lesson.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// One-based position in the lesson.
    #[must_use]
    pub fn number(&self) -> u32 {
        self.number
    }

    /// The title shown for this page.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Author's teaching advice, subordinate to the host's instructions.
    #[must_use]
    pub fn system(&self) -> &str {
        &self.system
    }

    /// Author's framing for this request, separate from the student's own words.
    #[must_use]
    pub fn user(&self) -> &str {
        &self.user
    }
}

fn bounded<'de, D: Deserializer<'de>, const LIMIT: usize>(input: D) -> Result<String, D::Error> {
    let text = String::deserialize(input)?;
    if text.encode_utf16().count() > LIMIT {
        return Err(de::Error::custom(format!(
            "page text exceeds {LIMIT} characters"
        )));
    }
    Ok(text)
}

fn page_id<'de, D: Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let id = bounded::<_, ID_LIMIT>(input)?;
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(de::Error::custom("invalid lesson page id"));
    }
    Ok(id)
}

fn page_number<'de, D: Deserializer<'de>>(input: D) -> Result<u32, D::Error> {
    let number = u32::deserialize(input)?;
    if !(1..=PAGE_LIMIT).contains(&number) {
        return Err(de::Error::custom("lesson page number outside 1..=100000"));
    }
    Ok(number)
}

fn title<'de, D: Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let text = bounded::<_, TITLE_LIMIT>(input)?;
    if text.trim().is_empty() {
        return Err(de::Error::custom("lesson page title is empty"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::PageContext;
    use serde_json::{from_value, json};

    #[test]
    fn bounds_apply_to_every_author_field() {
        let valid = json!({
            "id": "A.1_b-".repeat(20), "number": 100_000, "title": "é".repeat(160),
            "system":"a".repeat(2000),"user":"a".repeat(4000)
        });
        assert!(from_value::<PageContext>(valid.clone()).is_ok());
        for (field, bad) in [
            ("id", json!("")),
            ("id", json!("a/b")),
            ("id", json!("é")),
            ("id", json!("a".repeat(121))),
            ("number", json!(0)),
            ("number", json!(1.5)),
            ("number", json!(100_001)),
            ("title", json!("  ")),
            ("title", json!("a".repeat(161))),
            ("system", json!("a".repeat(2001))),
            ("user", json!("a".repeat(4001))),
            ("unexpected", json!(true)),
        ] {
            let mut invalid = valid.clone();
            invalid[field] = bad;
            assert!(from_value::<PageContext>(invalid).is_err(), "{field}");
        }
    }
}
