use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Preferencias en disco. Un campo que falte toma su valor por defecto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` = idioma del sistema.
    pub lang: Option<String>,
    pub notify: bool,
    /// No enseñar títulos en los avisos ni en la tarjeta: pueden verse al compartir pantalla.
    pub hide_titles: bool,
    pub quiet: bool,
    /// Horas locales, 0-23.
    pub quiet_from: u8,
    pub quiet_to: u8,
    pub hotkey: bool,
    /// Tarjeta fija en el escritorio.
    pub widget: bool,
    /// Por encima de las demás ventanas.
    pub widget_top: bool,
    /// Esquina superior izquierda, en píxeles físicos. `None` = sitio por defecto.
    pub widget_pos: Option<(i32, i32)>,
    /// Claves de `Item::repo_key`.
    pub muted: BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: None,
            notify: true,
            hide_titles: false,
            quiet: false,
            quiet_from: 20,
            quiet_to: 8,
            hotkey: true,
            widget: true,
            widget_top: false,
            widget_pos: None,
            muted: BTreeSet::new(),
        }
    }
}

impl Settings {
    /// Admite tramos que cruzan la medianoche. Mismo inicio y fin = todo el día.
    pub fn is_quiet(&self, hour: u8) -> bool {
        let (from, to) = (self.quiet_from, self.quiet_to);
        self.quiet
            && match from.cmp(&to) {
                std::cmp::Ordering::Less => (from..to).contains(&hour),
                std::cmp::Ordering::Equal => true,
                std::cmp::Ordering::Greater => hour >= from || hour < to,
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_molestar_cruza_medianoche() {
        let mut s = Settings { quiet: true, ..Default::default() };
        assert_eq!([19, 20, 23, 0, 7, 8].map(|h| s.is_quiet(h)), [false, true, true, true, true, false]);
        (s.quiet_from, s.quiet_to) = (13, 15);
        assert_eq!([12, 13, 14, 15].map(|h| s.is_quiet(h)), [false, true, true, false]);
        s.quiet = false;
        assert!(!s.is_quiet(13));
    }

    #[test]
    fn tolera_campos_ausentes_y_desconocidos() {
        let s: Settings = serde_json::from_str(r#"{"lang":"it","futuro":1}"#).unwrap();
        assert_eq!(s, Settings { lang: Some("it".into()), ..Default::default() });
    }
}
