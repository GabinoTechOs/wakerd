use thiserror::Error;
use url::Url;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HostError {
    #[error("la URL no es válida")]
    Invalid,
    #[error("solo se admite HTTPS")]
    NotHttps,
    #[error("la URL no puede llevar usuario, contraseña, parámetros ni fragmento")]
    Extra,
}

/// Instancia de una forja. Garantiza HTTPS y sin credenciales en la URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host(Url);

impl Host {
    /// Acepta `gitlab.empresa.com`, `https://git.empresa.com/gitlab`, etc.
    pub fn parse(input: &str) -> Result<Self, HostError> {
        let input = input.trim();
        let full = if input.contains("://") { input.to_owned() } else { format!("https://{input}") };
        let mut url = Url::parse(&full).map_err(|_| HostError::Invalid)?;
        if url.scheme() != "https" {
            return Err(HostError::NotHttps);
        }
        if url.host_str().is_none() {
            return Err(HostError::Invalid);
        }
        if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
            return Err(HostError::Extra);
        }
        // Con barra final, `join` conserva el prefijo de las instancias en subruta.
        if !url.path().ends_with('/') {
            let p = format!("{}/", url.path());
            url.set_path(&p);
        }
        Ok(Self(url))
    }

    pub fn endpoint(&self, path: &str) -> String {
        format!("{}{}", self.0, path.trim_start_matches('/'))
    }

    /// Identificador para el Administrador de credenciales.
    pub fn id(&self) -> String {
        self.0.as_str().trim_start_matches("https://").trim_end_matches('/').to_owned()
    }

    /// Un enlace recibido de la API solo se abre si apunta a este mismo origen.
    pub fn owns(&self, link: &str) -> bool {
        Url::parse(link).is_ok_and(|u| {
            u.origin() == self.0.origin()
                && u.username().is_empty()
                && u.password().is_none()
                && u.path().starts_with(self.0.path())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_y_rechaza() {
        assert_eq!(Host::parse("gitlab.com").unwrap().endpoint("api/graphql"), "https://gitlab.com/api/graphql");
        assert_eq!(Host::parse("https://gitlab.com/").unwrap().endpoint("api/graphql"), "https://gitlab.com/api/graphql");
        assert_eq!(Host::parse("https://gitlab.com").unwrap().endpoint("/api/v4/projects"), "https://gitlab.com/api/v4/projects");
        assert_eq!(Host::parse("https://x.es/git").unwrap().endpoint("/api"), "https://x.es/git/api");
        assert_eq!(
            Host::parse("https://git.empresa.com/gitlab/").unwrap().endpoint("api/graphql"),
            "https://git.empresa.com/gitlab/api/graphql"
        );
        assert_eq!(Host::parse("https://git.empresa.com/gitlab").unwrap().id(), "git.empresa.com/gitlab");
        assert_eq!(Host::parse("http://x.es"), Err(HostError::NotHttps));
        assert_eq!(Host::parse("https://a:b@x.es"), Err(HostError::Extra));
        assert_eq!(Host::parse("file:///c:/x"), Err(HostError::NotHttps));
    }

    #[test]
    fn solo_abre_enlaces_propios() {
        let h = Host::parse("x.es/git").unwrap();
        assert!(h.owns("https://x.es/git/a/b/-/merge_requests/1"));
        let gl = Host::parse("gitlab.com").unwrap();
        assert!(gl.owns("https://gitlab.com/gitlab-org/gitlab/-/merge_requests/287407"));
        assert!(!gl.owns("https://gitlab.com.evil.example/gitlab-org/gitlab/-/merge_requests/1"));
        for malo in ["https://x.es.evil.com/git/", "http://x.es/git/a", "https://x.es/otro", "https://x.es@evil.com/git/", "file:///x", "https://x.es:8443/git/a"] {
            assert!(!h.owns(malo), "{malo}");
        }
    }
}
