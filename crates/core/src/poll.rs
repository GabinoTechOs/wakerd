use crate::http::HttpError;

/// Cadencia de sondeo con retroceso exponencial ante fallos.
#[derive(Debug, Clone)]
pub struct Cadence {
    base: u64,
    failures: u32,
}

const MAX: u64 = 15 * 60;

impl Cadence {
    pub fn new(base_secs: u64) -> Self {
        Self { base: base_secs.max(60), failures: 0 }
    }

    pub fn ok(&mut self) -> u64 {
        self.failures = 0;
        self.base
    }

    /// Segundos de espera, o `None` si reintentar no sirve (token rechazado).
    pub fn failed(&mut self, e: &HttpError) -> Option<u64> {
        if matches!(e, HttpError::Unauthorized) {
            return None;
        }
        self.failures = (self.failures + 1).min(8);
        let backoff = (self.base << (self.failures - 1)).min(MAX);
        Some(match e {
            HttpError::RateLimited { retry_after: Some(s) } => backoff.max((*s).min(3600)),
            HttpError::RateLimited { retry_after: None } => MAX,
            _ => backoff,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retrocede_y_se_recupera() {
        let mut c = Cadence::new(5);
        let net = HttpError::Network("x".into());
        assert_eq!(c.ok(), 60, "nunca por debajo de 60 s");
        assert_eq!((c.failed(&net), c.failed(&net), c.failed(&net)), (Some(60), Some(120), Some(240)));
        for _ in 0..50 {
            c.failed(&net);
        }
        assert_eq!(c.failed(&net), Some(MAX));
        assert_eq!(c.ok(), 60);
        assert_eq!(c.failed(&HttpError::RateLimited { retry_after: Some(500) }), Some(500));
        assert_eq!(c.failed(&HttpError::Unauthorized), None);
    }
}
