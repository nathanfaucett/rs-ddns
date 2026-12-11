use std::{
  io,
  net::{Ipv4Addr, Ipv6Addr},
  str::FromStr,
  time::Duration,
};

use reqwest::Client;
use tracing::info;

use crate::{
  core::config::Config,
  service::provider::{self, Addresses},
};

const IPV4_LOOKUP_URL: &str = "https://api4.ipify.org";
const IPV6_LOOKUP_URL: &str = "https://api6.ipify.org";

pub async fn ddns(config: &Config, cli_domains: Option<&[String]>) -> io::Result<()> {
  update(config, cli_domains, None).await.map(|_| ())
}

pub async fn ddns_cached(
  config: &Config,
  cli_domains: Option<&[String]>,
  last_addresses: &mut Option<Addresses>,
) -> io::Result<()> {
  let addresses = update(config, cli_domains, *last_addresses).await?;
  *last_addresses = Some(addresses);
  Ok(())
}

async fn update(
  config: &Config,
  cli_domains: Option<&[String]>,
  last_addresses: Option<Addresses>,
) -> io::Result<Addresses> {
  let domains = selected_domains(config, cli_domains);
  if domains.is_empty() {
    info!("No domains configured");
    return Ok(last_addresses.unwrap_or(Addresses {
      ipv4: None,
      ipv6: None,
    }));
  }

  info!("Checking public IPv4 and IPv6 addresses");
  let client = Client::builder()
    .timeout(Duration::from_secs(30))
    .build()
    .map_err(|error| io::Error::other(format!("Could not create IP lookup client: {error}")))?;
  let (ipv4, ipv6) = tokio::join!(
    public_address::<Ipv4Addr>(&client, IPV4_LOOKUP_URL),
    public_address::<Ipv6Addr>(&client, IPV6_LOOKUP_URL)
  );
  let ipv4 = ipv4.inspect_err(|error| tracing::warn!("{error}")).ok();
  let ipv6 = ipv6.inspect_err(|error| tracing::warn!("{error}")).ok();
  let addresses = Addresses { ipv4, ipv6 };
  if ipv4.is_none() && ipv6.is_none() {
    return Err(io::Error::other("No public IP address found"));
  }
  info!("Public IP address found: IPV4: {ipv4:?} IPV6: {ipv6:?}");

  update_provider(config, &domains, last_addresses, addresses).await?;
  Ok(addresses)
}

async fn update_provider(
  config: &Config,
  domains: &[String],
  last_addresses: Option<Addresses>,
  addresses: Addresses,
) -> io::Result<()> {
  if last_addresses == Some(addresses) {
    info!("Public IP addresses unchanged; skipping DNS provider update");
    return Ok(());
  }
  provider::create(config)?.update(domains, addresses).await
}

async fn public_address<T>(client: &Client, url: &str) -> io::Result<T>
where
  T: FromStr,
  T::Err: std::fmt::Display,
{
  let response = client
    .get(url)
    .send()
    .await
    .and_then(reqwest::Response::error_for_status)
    .map_err(|error| io::Error::other(format!("Public IP lookup at {url} failed: {error}")))?;
  let body = response
    .text()
    .await
    .map_err(|error| io::Error::other(format!("Could not read public IP from {url}: {error}")))?;
  body.trim().parse().map_err(|error| {
    io::Error::new(
      io::ErrorKind::InvalidData,
      format!("Invalid public IP response from {url}: {error}"),
    )
  })
}

fn selected_domains(config: &Config, cli_domains: Option<&[String]>) -> Vec<String> {
  let mut domains = config.domains.clone();
  if let Some(cli_domains) = cli_domains {
    for domain in cli_domains {
      if !domains.contains(domain) {
        domains.push(domain.clone());
      }
    }
  }
  domains
}

#[cfg(test)]
mod tests {
  use std::{io, net::Ipv4Addr};

  use httpmock::prelude::*;
  use reqwest::Client;

  use crate::{
    core::config::{Config, ProviderKind},
    service::provider::Addresses,
  };

  use super::{public_address, selected_domains, update_provider};

  #[test]
  fn selected_domains_merges_without_duplicates() {
    let config = Config {
      domains: vec!["example.com".into(), "www.example.com".into()],
      api_token: "token".into(),
      provider: ProviderKind::Linode,
      log_level: "info".into(),
    };
    let cli = vec!["www.example.com".into(), "api.example.com".into()];

    assert_eq!(
      selected_domains(&config, Some(&cli)),
      vec!["example.com", "www.example.com", "api.example.com"]
    );
  }

  #[tokio::test]
  async fn provider_updates_are_skipped_for_unchanged_addresses() {
    let config = Config {
      domains: vec![],
      api_token: String::new(),
      provider: ProviderKind::Linode,
      log_level: "info".into(),
    };
    let addresses = Addresses {
      ipv4: Some("192.0.2.1".parse().unwrap()),
      ipv6: None,
    };
    let domains = vec!["example.com".into()];

    update_provider(&config, &domains, Some(addresses), addresses)
      .await
      .unwrap();

    let changed = Addresses {
      ipv4: Some("192.0.2.2".parse().unwrap()),
      ..addresses
    };
    let error = update_provider(&config, &domains, Some(addresses), changed)
      .await
      .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
  }

  #[tokio::test]
  async fn public_address_validates_response() {
    let server = MockServer::start_async().await;
    let lookup = server
      .mock_async(|when, then| {
        when.method(GET).path("/ip");
        then.body("192.0.2.1\n");
      })
      .await;

    let address = public_address::<Ipv4Addr>(&Client::new(), &format!("{}/ip", server.base_url()))
      .await
      .unwrap();

    assert_eq!(address, "192.0.2.1".parse::<Ipv4Addr>().unwrap());
    lookup.assert_async().await;
  }
}
