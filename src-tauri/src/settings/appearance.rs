//! How Relay looks. Stored in `settings`; the zoom is applied by Rust to the window's webview
//! (at startup too, so there is no flash), the rest by the WebView.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::AppError;

const KEY: &str = "ui.appearance";
pub const ZOOM_STEPS: [u16; 6] = [80, 90, 100, 110, 125, 150];
pub const MIN_CODE_FONT: u8 = 11;
pub const MAX_CODE_FONT: u8 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    /// Follow the operating system's "reduce motion" setting.
    #[default]
    System,
    /// Turn animations and transitions off.
    Reduce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    /// Interface zoom in percent, one of `ZOOM_STEPS`.
    pub zoom_percent: u16,
    /// Font size of the editor, diffs and terminals, in CSS pixels.
    pub code_font_size: u8,
    pub motion: Motion,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            zoom_percent: 100,
            code_font_size: 13,
            motion: Motion::System,
        }
    }
}

impl Appearance {
    pub fn zoom_factor(&self) -> f64 {
        f64::from(self.zoom_percent) / 100.0
    }

    fn validated(self) -> Result<Self, AppError> {
        if !ZOOM_STEPS.contains(&self.zoom_percent) {
            return Err(AppError::InvalidInput(format!(
                "Zoom must be one of {ZOOM_STEPS:?} percent."
            )));
        }
        if !(MIN_CODE_FONT..=MAX_CODE_FONT).contains(&self.code_font_size) {
            return Err(AppError::InvalidInput(format!(
                "Code font size must be between {MIN_CODE_FONT} and {MAX_CODE_FONT}."
            )));
        }
        Ok(self)
    }
}

/// The stored appearance; anything unreadable or out of range falls back to the default.
pub fn load(conn: &Connection) -> Result<Appearance, AppError> {
    let a: Appearance = super::load_json(conn, KEY)?;
    Ok(a.validated().unwrap_or_default())
}

pub fn save(conn: &Connection, appearance: Appearance) -> Result<Appearance, AppError> {
    let a = appearance.validated()?;
    super::save_json(conn, KEY, &a)?;
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_out_of_range() {
        let conn = crate::db::open_in_memory().unwrap();
        assert_eq!(load(&conn).unwrap(), Appearance::default());
        let a = Appearance {
            zoom_percent: 125,
            code_font_size: 15,
            motion: Motion::Reduce,
        };
        assert_eq!(save(&conn, a).unwrap(), a);
        assert_eq!(load(&conn).unwrap(), a);
        assert!((a.zoom_factor() - 1.25).abs() < f64::EPSILON);
        for bad in [
            Appearance {
                zoom_percent: 105,
                ..a
            },
            Appearance {
                code_font_size: 40,
                ..a
            },
            Appearance {
                code_font_size: 3,
                ..a
            },
        ] {
            assert!(save(&conn, bad).is_err(), "{bad:?}");
        }
        assert_eq!(load(&conn).unwrap(), a, "a refused save changes nothing");
    }

    #[test]
    fn unreadable_or_partial_values_fall_back() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('ui.appearance', '{\"zoomPercent\":110}')",
            [],
        )
        .unwrap();
        assert_eq!(load(&conn).unwrap().zoom_percent, 110);
        assert_eq!(load(&conn).unwrap().code_font_size, 13);
        conn.execute(
            "UPDATE settings SET value = '{\"zoomPercent\":999}' WHERE key = 'ui.appearance'",
            [],
        )
        .unwrap();
        assert_eq!(load(&conn).unwrap(), Appearance::default());
    }
}
