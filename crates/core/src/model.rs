use serde::{Deserialize, Serialize};

/// Estado agregado del CI del último commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ci {
    /// Sin CI, o el token no tiene permiso para verlo.
    Unknown,
    Pending,
    Passed,
    Failed,
}

/// Por qué un elemento requiere tu atención, de más a menos urgente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reason {
    ReviewRequested,
    ChangesRequested,
    CiFailed,
    ReadyToMerge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Clave estable: la URL web, que incluye host, repo y número.
    pub key: String,
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    pub reason: Reason,
    pub ci: Ci,
    /// ISO 8601 en UTC, tal como lo da el servidor.
    pub updated_at: String,
}

impl Item {
    /// Repositorio con su host: `https://github.com/a/b`.
    pub fn repo_key(&self) -> &str {
        ["/-/merge_requests/", "/pull/"]
            .iter()
            .find_map(|sep| self.key.split_once(sep))
            .map_or(self.key.as_str(), |(repo, _)| repo)
    }

    /// Orden para traerse la rama, desde el clon local. Solo lleva el número:
    /// nada que haya escrito un tercero acaba en tu terminal.
    pub fn checkout(&self) -> String {
        if self.key.starts_with("https://github.com/") {
            format!("gh pr checkout {}", self.number)
        } else {
            format!("glab mr checkout {}", self.number)
        }
    }
}

/// Segundos Unix de una fecha `2026-12-28T12:00:00Z`.
fn unix(iso: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| iso.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Días desde 1970 en el calendario gregoriano (algoritmo de H. Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

/// Antigüedad compacta, igual en todos los idiomas: `5 min`, `3 h`, `2 d`.
pub fn age(iso: &str, now: u64) -> Option<String> {
    let s = i64::try_from(now).ok()?.saturating_sub(unix(iso)?).max(0);
    Some(match s {
        0..=3599 => format!("{} min", (s / 60).max(1)),
        3600..=86_399 => format!("{} h", s / 3600),
        _ => format!("{} d", s / 86_400),
    })
}

/// Elimina caracteres de control y de dirección bidi: el título de un PR lo
/// escribe un tercero y podría falsear lo que se ve en la bandeja.
pub fn sanitize(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .take(max_chars)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antiguedad() {
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        let now = 1_709_208_000;
        assert_eq!(age("2024-02-29T11:59:50Z", now).as_deref(), Some("1 min"));
        assert_eq!(age("2024-02-29T09:00:00Z", now).as_deref(), Some("3 h"));
        assert_eq!(age("2024-02-27T11:00:00Z", now).as_deref(), Some("2 d"));
        assert_eq!(age("basura ñ", now), None);
    }

    #[test]
    fn repo_y_checkout() {
        let mut i = Item {
            key: "https://github.com/a/b/pull/7".into(), repo: "a/b".into(), number: 7, title: String::new(),
            author: String::new(), reason: Reason::ReadyToMerge, ci: Ci::Unknown, updated_at: String::new(),
        };
        assert_eq!((i.repo_key(), i.checkout().as_str()), ("https://github.com/a/b", "gh pr checkout 7"));
        i.key = "https://x.es/git/a/pull/c/-/merge_requests/7".into();
        assert_eq!((i.repo_key(), i.checkout().as_str()), ("https://x.es/git/a/pull/c", "glab mr checkout 7"));
    }

    #[test]
    fn sanitize_quita_bidi_y_control() {
        assert_eq!(sanitize("fix\u{202e}gpj.exe\n\0", 80), "fixgpj.exe");
        assert_eq!(sanitize("añádelo", 3), "añá");
    }
}
