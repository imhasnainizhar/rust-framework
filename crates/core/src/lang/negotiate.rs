//! Choosing one of an application's locales from a request's `Accept-Language` header.

use super::Locale;

/// The most ranges of a header Laravel reads. Browsers send a handful, so a longer header is
/// either a mistake or an attempt to make the comparison slow.
const MAX_RANGES: usize = 32;

/// The locale in `available` that `header`, an `Accept-Language` value such as
/// `es-MX,es;q=0.9,en;q=0.8`, prefers most, spelled as `available` spells it.
///
/// Each of the header's languages, from the highest quality down, matches a locale with the same
/// spelling, ignoring letter case and treating `-` and `_` alike. Failing that, it matches the
/// locale named for its language alone, so `es-MX` matches `es`, and then a locale of the same
/// language, so `pt` matches `pt_BR`. `*` matches the first locale the header doesn't refuse with
/// `q=0`.
///
/// # Panics
///
/// Panics when an entry of `available` isn't a valid locale.
#[track_caller]
pub fn preferred(header: &str, available: &[impl AsRef<str>]) -> Option<Locale> {
    let available: Vec<(String, &str)> = available
        .iter()
        .map(|locale| {
            let locale = locale.as_ref();
            if let Err(error) = locale.parse::<Locale>() {
                panic!("{error}");
            }
            (normalize(locale), locale)
        })
        .collect();

    let mut ranges: Vec<(String, u16)> = header.split(',').take(MAX_RANGES).filter_map(range).collect();
    // A stable sort keeps the header's order among ranges of the same quality...
    ranges.sort_by_key(|(_, quality)| std::cmp::Reverse(*quality));
    let refused: Vec<&str> = ranges
        .iter()
        .filter(|(_, quality)| *quality == 0)
        .map(|(tag, _)| tag.as_str())
        .collect();
    let acceptable = |(normalized, _): &&(String, &str)| !refused.contains(&normalized.as_str());

    let chosen = ranges.iter().filter(|(_, quality)| *quality > 0).find_map(|(tag, _)| {
        if tag == "*" {
            return available.iter().find(acceptable);
        }
        let language = language(tag);
        let candidates = available.iter().filter(acceptable);

        candidates
            .clone()
            .find(|(locale, _)| locale == tag)
            .or_else(|| candidates.clone().find(|(locale, _)| locale == language))
            .or_else(|| {
                candidates
                    .clone()
                    .find(|(locale, _)| self::language(locale) == language)
            })
    })?;

    chosen.1.parse().ok()
}

/// One of the header's ranges, such as `en-US;q=0.8`, as its normalized tag and its quality in
/// thousandths. `None` for a range that isn't a language tag or has an invalid quality.
fn range(range: &str) -> Option<(String, u16)> {
    let mut parts = range.split(';');
    let tag = parts.next()?.trim();
    let valid = tag == "*"
        || !tag.is_empty()
            && tag
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '-');
    if !valid {
        return None;
    }

    let mut quality = 1000;
    for parameter in parts {
        let parameter = parameter.trim();
        if let Some(value) = parameter.strip_prefix("q=").or_else(|| parameter.strip_prefix("Q=")) {
            quality = self::quality(value)?;
        }
    }

    Some((normalize(tag), quality))
}

/// A quality value, `0` to `1` with up to three decimal places, in thousandths.
fn quality(value: &str) -> Option<u16> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if fraction.len() > 3 || !fraction.chars().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let thousandths: u16 = format!("{fraction:0<3}").parse().ok()?;

    match whole {
        "0" => Some(thousandths),
        "1" if thousandths == 0 => Some(1000),
        _ => None,
    }
}

fn normalize(tag: &str) -> String {
    tag.to_ascii_lowercase().replace('_', "-")
}

fn language(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVAILABLE: [&str; 4] = ["en", "es", "pt_BR", "zh-Hant"];

    fn chosen(header: &str) -> Option<String> {
        preferred(header, &AVAILABLE).map(|locale| locale.to_string())
    }

    #[test]
    fn the_highest_quality_language_the_application_translates_wins() {
        assert_eq!(chosen("es-MX,es;q=0.9,en;q=0.8").as_deref(), Some("es"));
        assert_eq!(chosen("en;q=0.5, es").as_deref(), Some("es"));
        assert_eq!(chosen("fr-CA, fr;q=0.9, en;q=0.1").as_deref(), Some("en"));
        assert_eq!(
            chosen("es;q=0.8, en;q=0.8").as_deref(),
            Some("es"),
            "ties keep the header's order"
        );
    }

    #[test]
    fn tags_match_whatever_their_case_and_separator() {
        assert_eq!(chosen("PT-br").as_deref(), Some("pt_BR"));
        assert_eq!(
            chosen("zh-hant-TW").as_deref(),
            Some("zh-Hant"),
            "a language matches its regional locale"
        );
        assert_eq!(
            chosen("pt").as_deref(),
            Some("pt_BR"),
            "a language matches a locale of that language"
        );
    }

    #[test]
    fn a_wildcard_takes_the_first_locale_the_header_doesnt_refuse() {
        assert_eq!(chosen("*").as_deref(), Some("en"));
        assert_eq!(chosen("en;q=0, *;q=0.5").as_deref(), Some("es"));
        assert_eq!(
            chosen("es;q=0, es-MX").as_deref(),
            None,
            "a refused locale isn't matched by its region"
        );
    }

    #[test]
    fn nothing_matches_without_an_acceptable_translated_language() {
        assert_eq!(chosen(""), None);
        assert_eq!(chosen("fr, de;q=0.5"), None);
        assert_eq!(chosen("en;q=0"), None);
        assert_eq!(chosen("../etc, en_US"), None, "tags with other characters are ignored");
    }

    #[test]
    fn ranges_with_invalid_qualities_are_ignored() {
        for header in [
            "es;q=2, en",
            "es;q=1.5, en",
            "es;q=0.1234, en",
            "es;q=abc, en",
            "es;q=, en",
            "es;q=-1, en",
        ] {
            assert_eq!(chosen(header).as_deref(), Some("en"), "{header}");
        }
        assert_eq!(chosen("es;q=1.000, en;q=0.999").as_deref(), Some("es"));
        assert_eq!(chosen("es;Q=0.2;level=1, en;q=0.1").as_deref(), Some("es"));
    }

    #[test]
    fn only_the_first_ranges_of_a_long_header_are_read() {
        let header = format!("{}, es", vec!["fr"; MAX_RANGES].join(", "));

        assert_eq!(chosen(&header), None);
    }

    #[test]
    #[should_panic(expected = "not a valid locale")]
    fn the_available_locales_must_be_valid() {
        let _ = preferred("en", &["en", "../etc"]);
    }
}
