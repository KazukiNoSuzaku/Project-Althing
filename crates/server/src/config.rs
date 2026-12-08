use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context, bail};

/// Runtime configuration, read from environment variables (and `.env`).
#[derive(Debug, Clone)]
pub struct Config {
    /// `ALTHING_BIND`, default `127.0.0.1:8080`.
    pub bind_addr: SocketAddr,
    /// `ALTHING_DATA_DIR`, default `data`. Holds the database and uploaded media.
    pub data_dir: PathBuf,
    /// `ALTHING_WEB_DIR`, default `web/dist`. `None` if the directory doesn't exist.
    pub web_dir: Option<PathBuf>,
    /// `ALTHING_READ_POOL_SIZE`, default `8`.
    pub read_pool_size: u32,
    /// `ALTHING_LOG_JSON`, default `false`. JSON logs for production.
    pub log_json: bool,
    /// `ALTHING_SECURE_COOKIES`, default: on unless bound to a loopback
    /// address (plain-HTTP local development).
    pub secure_cookies: bool,
    /// `ALTHING_TRUST_PROXY`, default `false`. Take client addresses (for
    /// rate limits) from `X-Forwarded-For`: only behind a proxy that sets it.
    pub trust_proxy: bool,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let bind_addr: SocketAddr = env_or("ALTHING_BIND", "127.0.0.1:8080")
            .parse()
            .context("ALTHING_BIND must look like 127.0.0.1:8080")?;

        let read_pool_size: u32 = env_or("ALTHING_READ_POOL_SIZE", "8")
            .parse()
            .context("ALTHING_READ_POOL_SIZE must be a positive integer")?;

        let web_dir = PathBuf::from(env_or("ALTHING_WEB_DIR", "web/dist"));

        let secure_cookies = match std::env::var("ALTHING_SECURE_COOKIES") {
            Ok(value) => parse_bool("ALTHING_SECURE_COOKIES", &value)?,
            Err(_) => !bind_addr.ip().is_loopback(),
        };

        Ok(Self {
            bind_addr,
            data_dir: PathBuf::from(env_or("ALTHING_DATA_DIR", "data")),
            web_dir: web_dir.is_dir().then_some(web_dir),
            read_pool_size,
            log_json: parse_bool("ALTHING_LOG_JSON", &env_or("ALTHING_LOG_JSON", "false"))?,
            secure_cookies,
            trust_proxy: parse_bool(
                "ALTHING_TRUST_PROXY",
                &env_or("ALTHING_TRUST_PROXY", "false"),
            )?,
        })
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join("althing.db")
    }

    pub fn media_dir(&self) -> PathBuf {
        self.data_dir.join("media")
    }

    pub fn search_dir(&self) -> PathBuf {
        self.data_dir.join("search")
    }

    pub fn analytics_dir(&self) -> PathBuf {
        self.data_dir.join("analytics")
    }
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_owned())
}

fn parse_bool(key: &str, value: &str) -> anyhow::Result<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => bail!("{key} must be true or false"),
    }
}
