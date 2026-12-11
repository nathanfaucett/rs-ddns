use config::ConfigError;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
  Cloudflare,
  #[default]
  Linode,
}

#[derive(Debug, Deserialize)]
pub struct Config {
  pub domains: Vec<String>,
  pub api_token: String,
  #[serde(default)]
  pub provider: ProviderKind,
  pub log_level: String,
}

#[derive(Deserialize)]
struct SourceConfig {
  domains: Vec<String>,
  api_token: Option<String>,
  linode_api_key: Option<String>,
  #[serde(default)]
  provider: ProviderKind,
  log_level: String,
}

impl Config {
  pub fn new(config_path: &str) -> Result<Self, ConfigError> {
    let source = config::Config::builder()
      .set_default("log_level", "debug")?
      .add_source(config::File::with_name(config_path))
      .add_source(config::Environment::with_prefix("LINODE_DDNS"))
      .add_source(config::Environment::with_prefix("DDNS"))
      .build()?;
    Self::from_source(source)
  }

  fn from_source(source: config::Config) -> Result<Self, ConfigError> {
    let SourceConfig {
      domains,
      api_token,
      linode_api_key,
      provider,
      log_level,
    } = source.try_deserialize()?;
    let api_token = api_token.or(linode_api_key).ok_or_else(|| {
      ConfigError::Message("missing field `api_token` or `linode_api_key`".into())
    })?;
    Ok(Self {
      domains,
      api_token,
      provider,
      log_level,
    })
  }
}

#[cfg(test)]
mod tests {
  use config::FileFormat;

  use super::{Config, ProviderKind};

  fn source(json: &str) -> config::Config {
    config::Config::builder()
      .add_source(config::File::from_str(json, FileFormat::Json))
      .build()
      .unwrap()
  }

  #[test]
  fn cloudflare_config_uses_generic_token() {
    let config = Config::from_source(source(
      r#"{
        "domains": ["example.com"],
        "provider": "cloudflare",
        "api_token": "token",
        "log_level": "info"
      }"#,
    ))
    .unwrap();

    assert_eq!(config.provider, ProviderKind::Cloudflare);
    assert_eq!(config.api_token, "token");
  }

  #[test]
  fn legacy_linode_config_remains_valid() {
    let config = Config::from_source(source(
      r#"{
        "domains": [],
        "linode_api_key": "token",
        "log_level": "info"
      }"#,
    ))
    .unwrap();

    assert_eq!(config.provider, ProviderKind::Linode);
    assert_eq!(config.api_token, "token");
  }

  #[test]
  fn generic_token_overrides_legacy_token() {
    let source = config::Config::builder()
      .add_source(config::File::from_str(
        r#"{
          "domains": [],
          "linode_api_key": "legacy",
          "log_level": "info"
        }"#,
        FileFormat::Json,
      ))
      .set_override("api_token", "new")
      .unwrap()
      .build()
      .unwrap();

    let config = Config::from_source(source).unwrap();

    assert_eq!(config.api_token, "new");
  }
}
