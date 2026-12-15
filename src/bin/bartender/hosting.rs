use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use anyhow::Context;
use axum::http::{header, HeaderMap, StatusCode};
use reqwest::Url;

pub struct Hosting {
    pub address: SocketAddr,
    pub public_origin: Option<RequestOrigin>,
    pub manage_ollama: bool,
}

impl Hosting {
    pub fn from_env() -> anyhow::Result<Self> {
        let public_origin = std::env::var("BARTENDER_PUBLIC_ORIGIN")
            .ok()
            .or_else(|| {
                std::env::var("RAILWAY_PUBLIC_DOMAIN")
                    .ok()
                    .filter(|name| !name.is_empty())
                    .map(|name| format!("https://{name}"))
            })
            .map(|origin| RequestOrigin::parse(&origin))
            .transpose()?;
        let port = std::env::var("BARTENDER_PORT")
            .or_else(|_| std::env::var("PORT"))
            .unwrap_or_else(|_| "8787".into())
            .parse()
            .context("Invalid Bartender port")?;
        let ip = match std::env::var("BARTENDER_BIND") {
            Ok(ip) => ip
                .parse::<IpAddr>()
                .context("BARTENDER_BIND must be an IP address")?,
            Err(_) if public_origin.is_some() => Ipv4Addr::UNSPECIFIED.into(),
            Err(_) => Ipv4Addr::LOCALHOST.into(),
        };
        Ok(Self {
            address: SocketAddr::new(ip, port),
            public_origin,
            manage_ollama: std::env::var("BARTENDER_MANAGE_OLLAMA").as_deref() == Ok("1"),
        })
    }
}

#[derive(Clone)]
pub struct RequestOrigin {
    url: String,
    authority: String,
}

impl RequestOrigin {
    pub fn parse(origin: &str) -> anyhow::Result<Self> {
        let url = Url::parse(origin).context("Invalid Bartender public origin")?;
        let loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        anyhow::ensure!(
            (url.scheme() == "https" || (loopback && url.scheme() == "http"))
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none(),
            "Set BARTENDER_PUBLIC_ORIGIN to an HTTPS origin such as https://demo.example.com"
        );
        let origin = url.origin().ascii_serialization();
        let authority = origin
            .split_once("://")
            .expect("parsed HTTP origin has a scheme")
            .1
            .to_owned();
        Ok(Self {
            url: origin,
            authority,
        })
    }

    pub fn allows(&self, headers: &HeaderMap, write: bool) -> Result<(), StatusCode> {
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok());
        let origin = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok());
        if host != Some(self.authority.as_str()) || (write && origin != Some(self.url.as_str())) {
            return Err(StatusCode::FORBIDDEN);
        }
        Ok(())
    }
}

pub fn start_ollama() -> anyhow::Result<tokio::process::Child> {
    tokio::process::Command::new("ollama")
        .arg("serve")
        .env("OLLAMA_HOST", "127.0.0.1:11434")
        .env("OLLAMA_NO_CLOUD", "1")
        .kill_on_drop(true)
        .spawn()
        .context("Could not start the bundled Ollama runner")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_origin_checks_the_browser_origin_and_host() {
        let origin = RequestOrigin::parse("https://bartender.example/").unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "bartender.example".parse().unwrap());
        assert!(origin.allows(&headers, false).is_ok());
        assert_eq!(origin.allows(&headers, true), Err(StatusCode::FORBIDDEN));
        headers.insert(header::ORIGIN, "https://bartender.example".parse().unwrap());
        assert!(origin.allows(&headers, true).is_ok());
        headers.insert(header::ORIGIN, "https://other.example".parse().unwrap());
        assert_eq!(origin.allows(&headers, true), Err(StatusCode::FORBIDDEN));
        headers.insert(header::HOST, "other.example".parse().unwrap());
        headers.insert("x-forwarded-host", "bartender.example".parse().unwrap());
        assert_eq!(origin.allows(&headers, false), Err(StatusCode::FORBIDDEN));
        assert!(RequestOrigin::parse("http://127.0.0.1:8787").is_ok());
        assert!(RequestOrigin::parse("http://bartender.example").is_err());
        assert!(RequestOrigin::parse("https://bartender.example/api").is_err());
    }
}
