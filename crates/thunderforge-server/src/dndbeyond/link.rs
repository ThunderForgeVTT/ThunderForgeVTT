//! D&D Beyond links (spec 118 FR-010, FR-011, FR-100): what a person pastes,
//! and the one address the server will fetch from it.
//!
//! Parsing is strict on purpose. Anything this accepts becomes a request from
//! the server, so a link that is not plainly a D&D Beyond character or sheet
//! is refused before anything is queued or fetched.

use url::Url;

/// The only host a sheet is fetched from.
pub const HOST: &str = "www.dndbeyond.com";

/// The longest character id accepted: D&D Beyond's are nine digits today.
const MAX_ID_DIGITS: usize = 12;

/// The longest username accepted.
pub const MAX_USERNAME: usize = 64;

/// What a pasted link names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// `https://www.dndbeyond.com/characters/<id>[/slug]`: the importing
    /// person's own username makes the sheet address (FR-011).
    Character { id: i64 },
    /// `https://www.dndbeyond.com/sheet-pdfs/<username>_<id>.pdf`, as it is.
    Sheet { username: String, id: i64 },
}

impl Link {
    pub fn id(&self) -> i64 {
        match self {
            Link::Character { id } | Link::Sheet { id, .. } => *id,
        }
    }
}

/// Why a link was refused, in words a person reads.
pub const BAD_LINK: &str = "That is not a D&D Beyond character link. Paste a link like https://www.dndbeyond.com/characters/12345678, or a sheet link like https://www.dndbeyond.com/sheet-pdfs/yourname_12345678.pdf.";

/// Whether a D&D Beyond username is plausible (FR-003).
pub fn valid_username(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_USERNAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn parse_id(digits: &str) -> Option<i64> {
    if digits.is_empty()
        || digits.len() > MAX_ID_DIGITS
        || !digits.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    digits.parse::<i64>().ok().filter(|id| *id > 0)
}

/// `/sheet-pdfs/<username>_<id>.pdf` split into its parts, if it is exactly that.
fn parse_sheet_path(path: &str) -> Option<(String, i64)> {
    let file = path.strip_prefix("/sheet-pdfs/")?;
    let stem = file.strip_suffix(".pdf")?;
    let (username, digits) = stem.rsplit_once('_')?;
    if !valid_username(username) || username.contains("..") {
        return None;
    }
    Some((username.to_string(), parse_id(digits)?))
}

/// Whether a path is a sheet's, exactly.
pub fn is_sheet_path(path: &str) -> bool {
    parse_sheet_path(path).is_some()
}

/// Read a pasted link. A missing scheme is taken as `https`; `http` and the
/// bare domain are read as D&D Beyond itself redirects them, to
/// `https://www.dndbeyond.com`.
pub fn parse_link(text: &str) -> Result<Link, &'static str> {
    let text = text.trim();
    if text.is_empty() || text.len() > 300 {
        return Err(BAD_LINK);
    }
    let with_scheme = if text.contains("://") {
        text.to_string()
    } else {
        format!("https://{text}")
    };
    let url = Url::parse(&with_scheme).map_err(|_| BAD_LINK)?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(BAD_LINK);
    }
    match url.host_str() {
        Some("www.dndbeyond.com" | "dndbeyond.com") => {}
        _ => return Err(BAD_LINK),
    }
    let path = url.path();
    if let Some(rest) = path.strip_prefix("/characters/") {
        // The id, then at most one slug segment, then nothing.
        let mut parts = rest.split('/');
        let id = parts.next().and_then(parse_id).ok_or(BAD_LINK)?;
        let slug = parts.next().unwrap_or("");
        let rest_empty = parts.all(str::is_empty);
        let slug_ok = slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !rest_empty || !slug_ok {
            return Err(BAD_LINK);
        }
        return Ok(Link::Character { id });
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(BAD_LINK);
    }
    let (username, id) = parse_sheet_path(path).ok_or(BAD_LINK)?;
    Ok(Link::Sheet { username, id })
}

/// The link an actor keeps (FR-100).
pub fn canonical_link(id: i64) -> String {
    format!("https://{HOST}/characters/{id}")
}

/// The sheet's path on [`HOST`] (FR-011).
pub fn sheet_path(username: &str, id: i64) -> Result<String, &'static str> {
    if !valid_username(username) || id <= 0 {
        return Err(BAD_LINK);
    }
    Ok(format!("/sheet-pdfs/{username}_{id}.pdf"))
}

#[cfg(test)]
#[path = "link_tests.rs"]
mod tests;
