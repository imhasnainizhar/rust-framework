//! Choosing one of an application's locales from a request's `Accept-Language` header.

use super::Locale;

/// The most ranges of a header Laravel reads. Browsers send a handful, so a longer header is
/// either a mistake or an attempt to make the comparison slow.
const MAX_RANGES: usize = 32;

/// The locale in `available` that `header`, an `Accept-Language` value such as
/// `es-MX,es;q=0.9,en;q=0.8`, prefers most, spelled as `available` spells it.
///
/// Tags compare ignoring letter case and treating `-` and `_` alike. Each of the header's
/// languages, from the highest quality down, matches the locale with its spelling, or else a
/// more specific locale, such as `pt_BR` for `pt`. Failing both, it drops its last subtag and
/// tries again, so `zh-Hant-TW` tries `zh-Hant` before `zh`, and `es-MX` matches `es`. `*`
/// matches the first locale the header doesn't refuse. `q=0` refuses a language and its more
/// specific tags, so `es;q=0` refuses `es_MX` too.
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
        .filter(|(tag, quality)| *quality == 0 && tag != "*")
        .map(|(tag, _)| tag.as_str())
        .collect();
    let candidates: Vec<&(String, &str)> = available
        .iter()
        .filter(|(locale, _)| !refused.iter().any(|refused| covers(refused, locale)))
        .collect();

    let chosen = ranges.iter().filter(|(_, quality)| *quality > 0).find_map(|(tag, _)| {
        if tag == "*" {
            return candidates.first().copied();
        }

        prefixes(tag).find_map(|prefix| {
            candidates
                .iter()
                .find(|(locale, _)| *locale == prefix)
                .or_else(|| candidates.iter().find(|(locale, _)| covers(prefix, locale)))
                .copied()
        })
    })?;

    chosen.1.parse().ok()
}

/// Whether `range` matches `tag`: `tag` is `range` or a more specific tag, as `es` matches `es-mx`.
fn covers(range: &str, tag: &str) -> bool {
    tag.strip_prefix(range)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}

/// `tag`, then `tag` without each of its last subtags in turn, so `zh-hant-tw`, `zh-hant`, `zh`.
fn prefixes(tag: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(tag), |tag| tag.rsplit_once('-').map(|(prefix, _)| prefix))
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
    fn a_tag_drops_its_last_subtags_one_at_a_time() {
        let scripts = |header| preferred(header, &["zh-Hans", "zh-Hant", "zh"]).map(|locale| locale.to_string());

        assert_eq!(
            scripts("zh-Hant-TW").as_deref(),
            Some("zh-Hant"),
            "a script isn't swapped for another"
        );
        assert_eq!(scripts("zh-Hans-CN").as_deref(), Some("zh-Hans"));
        assert_eq!(scripts("zh-HK").as_deref(), Some("zh"));
        assert_eq!(
            preferred("zh-Hant", &["zh-Hans-CN", "zh-Hant-TW"])
                .map(|locale| locale.to_string())
                .as_deref(),
            Some("zh-Hant-TW"),
            "a more specific locale of the same script wins over another script"
        );
        assert_eq!(
            preferred("es-MX", &["es_ES", "es"])
                .map(|locale| locale.to_string())
                .as_deref(),
            Some("es"),
            "the language itself wins over another region"
        );
    }

    #[test]
    fn refusing_a_language_refuses_its_regions() {
        let regional = |header| preferred(header, &["es_MX", "en"]).map(|locale| locale.to_string());

        assert_eq!(regional("es;q=0, *").as_deref(), Some("en"));
        assert_eq!(
            regional("es-MX;q=0, es").as_deref(),
            None,
            "a refused region isn't matched by its language"
        );
        assert_eq!(
            regional("es-ES;q=0, es").as_deref(),
            Some("es_MX"),
            "refusing one region keeps the others"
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
