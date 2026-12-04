use crate::paths;
use crate::theme::schema::{self, ColorScheme, ThemeState, field_names};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const THEME_TABLES_SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS theme_state (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS theme_presets (
        name  TEXT PRIMARY KEY,
        patch TEXT NOT NULL
    );
";

pub fn colors_dir() -> io::Result<PathBuf> {
    paths::data_path("colors")
}

pub fn load_colors(scheme_name: &str, colors_dir: &Path) -> crate::Result<ColorScheme> {
    let path = colors_dir.join(format!("{scheme_name}.json"));
    if !path.is_file() {
        let available = crate::theme::json_file_stems_by_filename(colors_dir)?;
        let available = if available.is_empty() {
            "(none)".to_owned()
        } else {
            available.join(", ")
        };

        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "Color scheme '{scheme_name}' not found at {}. Available: {available}",
                path.display()
            ),
        )
        .into());
    }

    let text = fs::read_to_string(&path)?;
    serde_json::from_str(&text).map_err(|error| {
        crate::invalid_data(format!(
            "Invalid color scheme in {}: {error}",
            path.display()
        ))
        .into()
    })
}

pub fn load_state() -> crate::Result<ThemeState> {
    load_state_from_db_path(&paths::db_path()?)
}

/// Upserts only the given keys so concurrent writers commute on disjoint keys.
pub fn save_state_keys(pairs: &[(&str, &Value)]) -> crate::Result<()> {
    let db_path = paths::db_path()?;
    save_state_keys_to_db_path(pairs, &db_path)
}

pub fn preset_names() -> crate::Result<Vec<String>> {
    let connection = open_state_db(&paths::db_path()?)?;
    let mut statement = connection.prepare("SELECT name FROM theme_presets ORDER BY name")?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(names)
}

pub fn load_preset(name: &str) -> crate::Result<Option<Value>> {
    let connection = open_state_db(&paths::db_path()?)?;
    let patch = connection
        .query_row(
            "SELECT patch FROM theme_presets WHERE name = ?",
            [name],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    patch
        .map(|text| {
            serde_json::from_str(&text).map_err(|error| {
                crate::invalid_data(format!("preset '{name}': invalid JSON: {error}")).into()
            })
        })
        .transpose()
}

pub fn save_preset(name: &str, patch: &Value) -> crate::Result<()> {
    let connection = open_state_db(&paths::db_path()?)?;
    connection.execute(
        "INSERT INTO theme_presets (name, patch) VALUES (?, ?) \
         ON CONFLICT(name) DO UPDATE SET patch = excluded.patch",
        params![name, serde_json::to_string(patch)?],
    )?;
    Ok(())
}

/// Returns whether a preset by that name existed.
pub fn delete_preset(name: &str) -> crate::Result<bool> {
    let connection = open_state_db(&paths::db_path()?)?;
    Ok(connection.execute("DELETE FROM theme_presets WHERE name = ?", [name])? > 0)
}

fn load_state_from_db_path(db_path: &Path) -> crate::Result<ThemeState> {
    let mut connection = open_state_db(db_path)?;
    let label = format!("theme_state table in {}", db_path.display());
    let mut map = Map::new();
    {
        let mut statement =
            connection.prepare("SELECT key, value FROM theme_state ORDER BY key")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;

        for row in rows {
            let (key, raw_value) = row?;
            let value = serde_json::from_str(&raw_value).map_err(|error| {
                crate::invalid_data(format!("{label}: invalid JSON for key '{key}': {error}"))
            })?;
            map.insert(key, value);
        }
    }

    if map.is_empty() {
        let state = ThemeState::default_state()?;
        save_state_to_connection(&state, &mut connection)?;
        return Ok(state);
    }

    let backfilled = backfill_missing_theme_state_keys(&mut map)?;
    let state = schema::validate_state_map(map, &label, false)?;
    if !backfilled.is_empty() {
        save_state_to_connection(&state, &mut connection)?;
    }

    Ok(state)
}

fn open_state_db(db_path: &Path) -> crate::Result<Connection> {
    let connection = crate::db::open_state_db_at(db_path)?;
    connection.execute_batch(THEME_TABLES_SCHEMA)?;
    Ok(connection)
}

fn save_state_to_connection(state: &ThemeState, connection: &mut Connection) -> crate::Result<()> {
    let transaction = connection.transaction()?;
    transaction.execute("DELETE FROM theme_state", [])?;

    let mut insert = transaction.prepare("INSERT INTO theme_state (key, value) VALUES (?, ?)")?;
    for (key, value) in state.to_ordered_json_map() {
        insert.execute(params![key, serde_json::to_string(&value)?])?;
    }

    drop(insert);
    transaction.commit()?;
    Ok(())
}

fn save_state_keys_to_db_path(pairs: &[(&str, &Value)], db_path: &Path) -> crate::Result<()> {
    let mut connection = open_state_db(db_path)?;
    let transaction = connection.transaction()?;

    let mut upsert = transaction.prepare(
        "INSERT INTO theme_state (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )?;
    for (key, value) in pairs {
        upsert.execute(params![key, serde_json::to_string(value)?])?;
    }

    drop(upsert);
    transaction.commit()?;
    Ok(())
}

fn backfill_missing_theme_state_keys(object: &mut Map<String, Value>) -> crate::Result<Vec<String>> {
    let missing = field_names()
        .filter(|name| !object.contains_key(*name))
        .collect::<Vec<_>>();

    if missing.is_empty() {
        return Ok(Vec::new());
    }

    let mut defaults = ThemeState::default_state()?.to_ordered_json_map();
    if missing.contains(&"dark_hint")
        && let Some(Value::String(scheme_name)) = object.get("color_scheme")
        && let Ok(dir) = colors_dir()
        && let Ok(colors) = load_colors(scheme_name, &dir)
    {
        defaults.insert("dark_hint".to_owned(), Value::Bool(colors.is_dark()));
    }

    for key in &missing {
        let value = defaults
            .remove(*key)
            .expect("default theme state should include every known field");
        object.insert((*key).to_owned(), value);
    }

    Ok(missing.into_iter().map(str::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ScopedEnvVar, TempDir, env_lock, repo_root, scoped_data_dir};

    fn seed_state() -> ThemeState {
        ThemeState::load_seed(
            &repo_root().join("styling"),
            &repo_root().join("wallpapers"),
        )
        .expect("committed state seed loads")
    }

    fn write_state_rows_to_db(db_path: &Path, rows: &Map<String, Value>) -> crate::Result<()> {
        let mut connection = open_state_db(db_path)?;
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM theme_state", [])?;

        let mut insert =
            transaction.prepare("INSERT INTO theme_state (key, value) VALUES (?, ?)")?;
        for (key, value) in rows {
            insert.execute(params![key, serde_json::to_string(value)?])?;
        }

        drop(insert);
        transaction.commit()?;
        Ok(())
    }

    fn state_db_keys(db_path: &Path) -> crate::Result<Vec<String>> {
        let connection = open_state_db(db_path)?;
        let mut statement = connection.prepare("SELECT key FROM theme_state ORDER BY key")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;

        let mut keys = Vec::new();
        for row in rows {
            keys.push(row?);
        }

        Ok(keys)
    }

    #[test]
    fn empty_theme_state_db_initializes_defaults() -> crate::Result<()> {
        let _lock = env_lock();
        let _styling = scoped_data_dir();
        let dir = TempDir::new("state-defaults")?;
        let db_path = dir.path().join("state.db");

        let state = load_state_from_db_path(&db_path)?;
        assert_eq!(state, ThemeState::default_state()?);
        Ok(())
    }

    #[test]
    fn state_round_trip_preserves_unknown_fields() -> crate::Result<()> {
        let _lock = env_lock();
        let _styling = scoped_data_dir();
        let mut rows = seed_state().to_ordered_json_map();
        rows.insert(
            "future_key".to_owned(),
            Value::String("still here".to_owned()),
        );
        rows.insert(
            "future_nested".to_owned(),
            serde_json::json!({ "alpha": 1, "beta": true }),
        );

        let dir = TempDir::new("state-saved")?;
        let db_path = dir.path().join("state.db");
        write_state_rows_to_db(&db_path, &rows)?;

        let state = load_state_from_db_path(&db_path)?;
        let mut connection = open_state_db(&db_path)?;
        save_state_to_connection(&state, &mut connection)?;
        let reloaded = load_state_from_db_path(&db_path)?.to_ordered_json_map();

        assert_eq!(
            reloaded.get("future_key"),
            Some(&Value::String("still here".to_owned()))
        );
        assert_eq!(
            reloaded.get("future_nested"),
            Some(&serde_json::json!({ "alpha": 1, "beta": true }))
        );
        Ok(())
    }

    #[test]
    fn partial_theme_state_db_backfills_missing_keys_and_persists_upgrade() -> crate::Result<()> {
        let _lock = env_lock();
        let _styling = scoped_data_dir();
        let dir = TempDir::new("state-partial-db")?;
        let db_path = dir.path().join("state.db");

        let mut partial = seed_state().to_ordered_json_map();
        partial.remove("quickshell_font_size_offset");
        partial.remove("gtk_font_size_offset");
        partial.remove("qt_font_size_offset");
        partial.insert(
            "future_key".to_owned(),
            Value::String("still here".to_owned()),
        );
        write_state_rows_to_db(&db_path, &partial)?;

        let state = load_state_from_db_path(&db_path)?;
        let seed = seed_state();
        assert_eq!(
            state.quickshell_font_size_offset,
            seed.quickshell_font_size_offset
        );
        assert_eq!(state.gtk_font_size_offset, seed.gtk_font_size_offset);
        assert_eq!(state.qt_font_size_offset, seed.qt_font_size_offset);
        assert_eq!(
            state.extra.get("future_key"),
            Some(&Value::String("still here".to_owned()))
        );

        let keys = state_db_keys(&db_path)?;
        for key in [
            "quickshell_font_size_offset",
            "gtk_font_size_offset",
            "qt_font_size_offset",
        ] {
            assert!(keys.contains(&key.to_owned()));
        }
        Ok(())
    }

    #[test]
    fn save_state_keys_upserts_only_the_given_keys() -> crate::Result<()> {
        let dir = TempDir::new("state-key-upsert")?;
        let db_path = dir.path().join("state.db");

        let mut rows = seed_state().to_ordered_json_map();
        rows.remove("font_size");
        let seeded_scheme = rows["color_scheme"].to_string();
        write_state_rows_to_db(&db_path, &rows)?;

        let mono_font = Value::String("CommitMono".to_owned());
        let font_size = Value::from(13);
        save_state_keys_to_db_path(
            &[("mono_font", &mono_font), ("font_size", &font_size)],
            &db_path,
        )?;

        let connection = open_state_db(&db_path)?;
        let stored = |key: &str| {
            connection.query_row(
                "SELECT value FROM theme_state WHERE key = ?",
                params![key],
                |row| row.get::<_, String>(0),
            )
        };
        assert_eq!(stored("mono_font")?, "\"CommitMono\"");
        assert_eq!(stored("font_size")?, "13");
        // Untouched keys keep their previous values.
        assert_eq!(stored("color_scheme")?, seeded_scheme);
        Ok(())
    }

    #[test]
    fn validate_theme_state_enforces_field_minimum_bounds() -> crate::Result<()> {
        let mut rows = seed_state().to_ordered_json_map();
        rows.insert("font_size".to_owned(), Value::from(0));
        assert!(schema::validate_state_map(rows, "test state", false).is_err());

        let mut negative_offset = seed_state().to_ordered_json_map();
        negative_offset.insert("quickshell_font_size_offset".to_owned(), Value::from(-2));
        schema::validate_state_map(negative_offset, "test state", false)?;
        Ok(())
    }

    #[test]
    fn presets_round_trip_through_the_database() -> crate::Result<()> {
        let _lock = env_lock();
        let data_home = TempDir::new("presets-db")?;
        let _data_home = ScopedEnvVar::set("XDG_DATA_HOME", data_home.path());
        let patch = serde_json::json!({ "color_scheme": "gruvbox-dark" });

        save_preset("gruvbox", &patch)?;
        assert_eq!(preset_names()?, vec!["gruvbox".to_owned()]);
        assert_eq!(load_preset("gruvbox")?, Some(patch));

        assert!(delete_preset("gruvbox")?);
        assert!(!delete_preset("gruvbox")?);
        assert_eq!(load_preset("gruvbox")?, None);
        assert!(preset_names()?.is_empty());
        Ok(())
    }
}
