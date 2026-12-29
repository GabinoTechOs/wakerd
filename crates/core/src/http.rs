use std::time::Duration;
use thiserror::Error;
use zeroize::Zeroizing;

/// Token en memoria: se borra al soltarlo y no aparece en `Debug`.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(s: String) -> Self {
        Self(Zeroizing::new(s))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[derive(Debug, Clone, Error)]
pub enum HttpError {
    #[error("sin conexión o fallo de TLS: {0}")]
    Network(String),
    #[error("token rechazado (401): caducado, revocado o mal copiado")]
    Unauthorized,
    #[error("acceso denegado (403): faltan permisos o la organización lo bloquea")]
    Forbidden,
    #[error("límite de peticiones alcanzado")]
    RateLimited { retry_after: Option<u64> },
    #[error("el servidor redirige; por seguridad no se reenvía el token")]
    Redirect,
    #[error("respuesta inesperada: HTTP {0}")]
    Status(u16),
    #[error("respuesta no válida: {0}")]
    Body(String),
}

#[derive(Debug, Default, Clone)]
pub struct Request<'a> {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// `Some` = POST con JSON.
    pub json: Option<&'a str>,
}

#[derive(Debug, Default, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// Convierte los códigos de error en `HttpError`. 304 cuenta como correcto.
    pub fn check(self) -> Result<Self, HttpError> {
        let retry_after = self.header("retry-after").and_then(|v| v.parse().ok());
        match self.status {
            200..=299 | 304 => Ok(self),
            300..=399 => Err(HttpError::Redirect),
            401 => Err(HttpError::Unauthorized),
            429 => Err(HttpError::RateLimited { retry_after }),
            403 if retry_after.is_some()
                || self.header("x-ratelimit-remaining") == Some("0")
                || self.header("ratelimit-remaining") == Some("0") =>
            {
                Err(HttpError::RateLimited { retry_after })
            }
            403 => Err(HttpError::Forbidden),
            s => Err(HttpError::Status(s)),
        }
    }
}

/// Permite probar los adaptadores sin red.
pub trait Transport: Send + Sync {
    fn send(&self, req: Request<'_>) -> Result<Response, HttpError>;
}

const MAX_BODY: u64 = 4 * 1024 * 1024;

pub struct Client(ureq::Agent);

impl Client {
    pub fn new() -> Self {
        use ureq::tls::{RootCerts, TlsConfig};
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent(concat!("wakerd/", env!("CARGO_PKG_VERSION")))
            // Almacén de certificados del sistema: necesario para CA de empresa.
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
            .build();
        Self(config.into())
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for Client {
    fn send(&self, req: Request<'_>) -> Result<Response, HttpError> {
        let net = |e: ureq::Error| HttpError::Network(e.to_string());
        let mut res = if let Some(json) = req.json {
            let mut b = self.0.post(&req.url).header("content-type", "application/json");
            for (k, v) in &req.headers {
                b = b.header(*k, v);
            }
            b.send(json).map_err(net)?
        } else {
            let mut b = self.0.get(&req.url);
            for (k, v) in &req.headers {
                b = b.header(*k, v);
            }
            b.call().map_err(net)?
        };
        let headers = res
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.as_str().to_owned(), v.to_str().ok()?.to_owned())))
            .collect();
        let status = res.status().as_u16();
        let body = res
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_string()
            .map_err(|e| HttpError::Body(e.to_string()))?;
        Ok(Response { status, headers, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_token_no_se_filtra_en_debug() {
        assert_eq!(format!("{:?}", Secret::new("ghp_x".into())), "Secret(***)");
    }

    #[test]
    fn distingue_permiso_y_limite() {
        let r = |status, h: &[(&str, &str)]| Response {
            status,
            headers: h.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            body: String::new(),
        };
        assert!(matches!(r(403, &[]).check(), Err(HttpError::Forbidden)));
        assert!(matches!(r(403, &[("X-RateLimit-Remaining", "0")]).check(), Err(HttpError::RateLimited { .. })));
        assert!(matches!(r(403, &[("RateLimit-Remaining", "0")]).check(), Err(HttpError::RateLimited { .. })));
        assert!(matches!(r(429, &[("Retry-After", "30")]).check(), Err(HttpError::RateLimited { retry_after: Some(30) })));
        assert!(matches!(r(429, &[("ratelimit-remaining", "0")]).check(), Err(HttpError::RateLimited { .. })));
        assert!(matches!(r(302, &[]).check(), Err(HttpError::Redirect)));
    }

    #[test]
    fn rechaza_http_plano() {
        let r = Client::new().send(Request { url: "http://127.0.0.1:9/".into(), ..Default::default() });
        assert!(matches!(r, Err(HttpError::Network(_))));
    }
}
