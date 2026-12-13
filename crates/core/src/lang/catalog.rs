//! Reading an application's translation files from its `lang` directory.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::Locale;

/// Every translation line, by locale. A locale's lines hold its sentence keys as written and its
/// group keys as `group.path.to.key`.
#[derive(Debug, Default)]
pub(super) struct Catalog(HashMap<Locale, HashMap<String, String>>);

impl Catalog {
    pub(super) fn line(&self, locale: &Locale, key: &str) -> Option<&str> {
        self.0.get(locale)?.get(key).map(String::as_str)
    }

    /// Reads `lang/{locale}.json` and `lang/{locale}/{group}.json` from `directory`. When there's
    /// no such directory, there are no translations. A sentence key wins over a group key spelled
    /// the same way.
    pub(super) fn load(directory: &Path) -> Result<Self, String> {
        let mut catalog = Self::default();
        if !directory.is_dir() {
            return Ok(catalog);
        }
        let paths = entries(directory).map_err(|error| unreadable(directory, &error))?;

        let (directories, files): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| path.is_dir());
        for directory in directories {
            let locale = locale_of(&directory)?;
            let lines = catalog.0.entry(locale).or_default();
            for file in entries(&directory).map_err(|error| unreadable(&directory, &error))? {
                if let Some(group) = json_stem(&file) {
                    flatten(group, read(&file)?, &file, lines)?;
                }
            }
        }

        for file in files {
            if json_stem(&file).is_none() {
                continue;
            }
            let locale = locale_of(&file)?;
            let lines = catalog.0.entry(locale).or_default();
            for (key, value) in read(&file)? {
                let Value::String(line) = value else {
                    return Err(format!("`{key}` in {} must be a string", file.display()));
                };
                lines.insert(key, line);
            }
        }

        Ok(catalog)
    }
}

/// The paths in `directory`, sorted, without hidden files such as `.gitkeep`.
fn entries(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if !path
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
        {
            paths.push(path);
        }
    }
    paths.sort();

    Ok(paths)
}

fn json_stem(path: &Path) -> Option<&str> {
    (path.is_file() && path.extension().is_some_and(|extension| extension == "json"))
        .then(|| path.file_stem()?.to_str())
        .flatten()
}

fn locale_of(path: &Path) -> Result<Locale, String> {
    let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();

    name.parse()
        .map_err(|error| format!("{} isn't named for a locale: {error}", path.display()))
}

fn read(file: &Path) -> Result<Map<String, Value>, String> {
    let contents = fs::read_to_string(file).map_err(|error| unreadable(file, &error))?;
    match serde_json::from_str(&contents) {
        Ok(Value::Object(lines)) => Ok(lines),
        Ok(_) => Err(format!("{} must hold a JSON object", file.display())),
        Err(error) => Err(format!("{} isn't valid JSON: {error}", file.display())),
    }
}

/// Adds a group file's lines under `prefix`, joining nested keys with dots.
fn flatten(
    prefix: &str,
    lines: Map<String, Value>,
    file: &Path,
    into: &mut HashMap<String, String>,
) -> Result<(), String> {
    for (key, value) in lines {
        let key = format!("{prefix}.{key}");
        match value {
            Value::String(line) => {
                into.entry(key).or_insert(line);
            }
            Value::Object(nested) => flatten(&key, nested, file, into)?,
            _ => return Err(format!("`{key}` in {} must be a string or an object", file.display())),
        }
    }

    Ok(())
}

fn unreadable(path: &Path, error: &io::Error) -> String {
    format!("{} can't be read: {error}", path.display())
}
