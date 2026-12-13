//! Choosing one of a translation's plural forms for a count, as Laravel's `MessageSelector` does.

use super::Locale;

/// The form of `line` for `count`: the first form whose condition, such as `{0}` or `[2,*]`,
/// matches the count, or else the form the locale's plural rules pick.
pub(super) fn choose<'a>(line: &'a str, count: i64, locale: &Locale) -> &'a str {
    let forms: Vec<&str> = line.split('|').collect();
    if let Some(form) = forms.iter().find_map(|form| matching(form, count)) {
        return form.trim();
    }

    let forms: Vec<&str> = forms
        .into_iter()
        .map(|form| condition(form).map_or(form, |(_, rest)| rest))
        .collect();
    forms.get(index(locale, count)).unwrap_or(&forms[0]).trim()
}

/// The form after `form`'s condition, when the condition matches `count`.
fn matching(form: &str, count: i64) -> Option<&str> {
    let (condition, rest) = condition(form)?;
    let number = |bound: &str| bound.trim().parse::<i64>().ok();
    let matches = match condition.split_once(',') {
        Some((from, to)) if to.trim() == "*" => number(from).is_some_and(|from| count >= from),
        Some((from, to)) if from.trim() == "*" => number(to).is_some_and(|to| count <= to),
        Some((from, to)) => number(from)
            .zip(number(to))
            .is_some_and(|(from, to)| (from..=to).contains(&count)),
        None => number(condition) == Some(count),
    };

    matches.then_some(rest)
}

/// Splits a leading `{...}` or `[...]` condition from the rest of `form`.
fn condition(form: &str) -> Option<(&str, &str)> {
    let rest = form.strip_prefix(['{', '['])?;
    let end = rest.find(['{', '[', '}', ']'])?;

    matches!(rest.as_bytes()[end], b'}' | b']').then(|| (&rest[..end], &rest[end + 1..]))
}

/// The plural form a language uses for `n`, from the rules Laravel's translator uses.
fn index(locale: &Locale, n: i64) -> usize {
    let language = locale.language().to_ascii_lowercase();
    let brazilian = locale.as_str().eq_ignore_ascii_case("pt_BR") || locale.as_str().eq_ignore_ascii_case("pt-BR");
    let language = if brazilian { "xbr" } else { language.as_str() };

    match language {
        "az" | "bo" | "dz" | "id" | "ja" | "jv" | "ka" | "km" | "kn" | "ko" | "ms" | "th" | "tr" | "vi" | "zh" => 0,
        "af" | "bn" | "bg" | "ca" | "da" | "de" | "el" | "en" | "eo" | "es" | "et" | "eu" | "fa" | "fi" | "fo"
        | "fur" | "fy" | "gl" | "gu" | "ha" | "he" | "hu" | "is" | "it" | "ku" | "lb" | "ml" | "mn" | "mr" | "nah"
        | "nb" | "ne" | "nl" | "nn" | "no" | "oc" | "om" | "or" | "pa" | "pap" | "ps" | "pt" | "so" | "sq" | "sv"
        | "sw" | "ta" | "te" | "tk" | "ur" | "zu" => usize::from(n != 1),
        "am" | "bh" | "fil" | "fr" | "gun" | "hi" | "hy" | "ln" | "mg" | "nso" | "xbr" | "ti" | "wa" => {
            usize::from(n != 0 && n != 1)
        }
        "be" | "bs" | "hr" | "ru" | "sh" | "sr" | "uk" => {
            if n % 10 == 1 && n % 100 != 11 {
                0
            } else if (2..=4).contains(&(n % 10)) && !(10..20).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "cs" | "sk" => match n {
            1 => 0,
            2..=4 => 1,
            _ => 2,
        },
        "ga" => match n {
            1 => 0,
            2 => 1,
            _ => 2,
        },
        "lt" => {
            if n % 10 == 1 && n % 100 != 11 {
                0
            } else if n % 10 >= 2 && !(10..20).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "sl" => match n % 100 {
            1 => 0,
            2 => 1,
            3 | 4 => 2,
            _ => 3,
        },
        "mk" => usize::from(n % 10 != 1),
        "mt" => {
            if n == 1 {
                0
            } else if n == 0 || (2..=10).contains(&(n % 100)) {
                1
            } else if (11..=19).contains(&(n % 100)) {
                2
            } else {
                3
            }
        }
        "lv" => {
            if n == 0 {
                0
            } else if n % 10 == 1 && n % 100 != 11 {
                1
            } else {
                2
            }
        }
        "pl" => {
            if n == 1 {
                0
            } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "cy" => match n {
            1 => 0,
            2 => 1,
            8 | 11 => 2,
            _ => 3,
        },
        "ro" => {
            if n == 1 {
                0
            } else if n == 0 || (1..=19).contains(&(n % 100)) {
                1
            } else {
                2
            }
        }
        "ar" => match n {
            0 => 0,
            1 => 1,
            2 => 2,
            _ if (3..=10).contains(&(n % 100)) => 3,
            _ if (11..=99).contains(&(n % 100)) => 4,
            _ => 5,
        },
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn forms(locale: &'static str, counts: &[i64]) -> Vec<usize> {
        let locale = Locale::from_static(locale);
        counts.iter().map(|&count| index(&locale, count)).collect()
    }

    #[test]
    fn languages_with_more_than_two_forms_follow_their_rules() {
        assert_eq!(forms("pl", &[1, 2, 4, 5, 12, 14, 22, 25]), [0, 1, 1, 2, 2, 2, 1, 2]);
        assert_eq!(forms("cs", &[1, 2, 4, 5]), [0, 1, 1, 2]);
        assert_eq!(forms("ar", &[0, 1, 2, 3, 10, 11, 99, 100]), [0, 1, 2, 3, 3, 4, 4, 5]);
        assert_eq!(forms("sl", &[1, 2, 3, 5, 101]), [0, 1, 2, 3, 0]);
        assert_eq!(forms("cy", &[1, 2, 8, 11, 3]), [0, 1, 2, 2, 3]);
        assert_eq!(forms("lv", &[0, 1, 11, 21, 2]), [0, 1, 2, 1, 2]);
    }

    #[test]
    fn brazilian_portuguese_treats_zero_as_singular_unlike_portuguese() {
        assert_eq!(forms("pt_BR", &[0, 1, 2]), [0, 0, 1]);
        assert_eq!(forms("pt-br", &[0, 1, 2]), [0, 0, 1], "whatever the locale's case");
        assert_eq!(forms("EN", &[1, 10]), [0, 1]);
        assert_eq!(forms("pt", &[0, 1, 2]), [1, 0, 1]);
    }

    #[test]
    fn conditions_without_a_closing_bracket_are_text() {
        let en = Locale::from_static("en");

        assert_eq!(choose("{1 one|many", 1, &en), "{1 one");
        assert_eq!(choose("[a,b] odd|even", 3, &en), "even");
    }
}
