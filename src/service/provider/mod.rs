mod cloudflare;
mod linode;

use std::{
  io,
  net::{Ipv4Addr, Ipv6Addr},
};

use async_trait::async_trait;

use crate::core::config::{Config, ProviderKind};
use cloudflare::Cloudflare;
use linode::Linode;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Addresses {
  pub ipv4: Option<Ipv4Addr>,
  pub ipv6: Option<Ipv6Addr>,
}

#[async_trait]
pub trait Provider: Send + Sync {
  async fn update(&self, domains: &[String], addresses: Addresses) -> io::Result<()>;
}

pub(crate) fn create(config: &Config) -> io::Result<Box<dyn Provider>> {
  if config.api_token.trim().is_empty() {
    return Err(io::Error::new(
      io::ErrorKind::InvalidInput,
      "api_token must not be empty",
    ));
  }

  Ok(match config.provider {
    ProviderKind::Cloudflare => Box::new(Cloudflare::new(config.api_token.clone())?),
    ProviderKind::Linode => Box::new(Linode::new(config.api_token.clone())?),
  })
}

pub(crate) fn record_name(domain: &str, zone: &str) -> Option<String> {
  let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
  let zone = zone.trim().trim_end_matches('.').to_ascii_lowercase();
  if domain.is_empty() || zone.is_empty() {
    return None;
  }
  if domain == zone {
    return Some(String::new());
  }

  let zone_start = domain.len().checked_sub(zone.len())?;
  let separator = zone_start.checked_sub(1)?;
  if domain.as_bytes().get(separator) != Some(&b'.') || domain[zone_start..] != zone {
    return None;
  }
  Some(domain[..separator].to_owned())
}

#[cfg(test)]
mod tests {
  use super::record_name;

  #[test]
  fn record_name_matches_zone_boundaries() {
    assert_eq!(record_name("example.com", "example.com"), Some("".into()));
    assert_eq!(
      record_name("api.auth.example.com", "example.com"),
      Some("api.auth".into())
    );
    assert_eq!(
      record_name("API.EXAMPLE.COM.", "example.com."),
      Some("api".into())
    );
    assert_eq!(record_name("notexample.com", "example.com"), None);
    assert_eq!(record_name("example.com", "com"), Some("example".into()));
  }
}
