use crate::{host::Host, http::HttpError, model::Item};

#[derive(Debug, Default)]
pub struct Snapshot {
    pub items: Vec<Item>,
    /// `false` si hay más páginas o errores parciales. En ese caso no se da por
    /// resuelto lo que falte.
    pub complete: bool,
    pub warnings: Vec<String>,
}

pub trait Forge: Send {
    fn host(&self) -> &Host;
    fn fetch(&self) -> Result<Snapshot, HttpError>;
}

/// Separa `data` y `errors` de una respuesta GraphQL.
/// `ignore` descarta errores de campos opcionales por su nombre en la ruta.
pub(crate) fn graphql(body: &str, ignore: &str) -> Result<(serde_json::Value, Vec<String>), HttpError> {
    let mut v: serde_json::Value = serde_json::from_str(body).map_err(|e| HttpError::Body(e.to_string()))?;
    let errors: Vec<String> = v["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| ignore.is_empty() || !e["path"].as_array().is_some_and(|p| p.iter().any(|x| x == ignore)))
        .map(|e| {
            // Sin el campo rechazado no hay forma de saber qué permiso falta.
            let field: Vec<&str> = e["path"].as_array().into_iter().flatten().filter_map(|p| p.as_str()).collect();
            let field = if field.is_empty() { String::new() } else { format!(" ({})", field.join(".")) };
            crate::model::sanitize(&format!("{}{field}", e["message"].as_str().unwrap_or("error sin mensaje")), 200)
        })
        .collect();
    let data = v["data"].take();
    if data.is_null() {
        return Err(HttpError::Body(errors.first().cloned().unwrap_or_else(|| "respuesta sin datos".into())));
    }
    Ok((data, errors))
}
