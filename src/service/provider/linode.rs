use std::{io, time::Duration};

use reqwest::{Client, RequestBuilder, Response};
use serde::{Deserialize, de::DeserializeOwned};

use super::{Addresses, Provider, record_name};

const BASE_URL: &str = "https://api.linode.com/v4";
const PAGE_SIZE: u32 = 500;
const TTL: u32 = 300;

pub struct Linode {
  client: Client,
  api_token: String,
  base_url: String,
}

impl Linode {
  pub fn new(api_token: String) -> io::Result<Self> {
    let client = Client::builder()
      .timeout(Duration::from_secs(30))
      .build()
      .map_err(|error| io::Error::other(format!("Could not build Linode HTTP client: {error}")))?;

    Ok(Self {
      client,
      api_token,
      base_url: BASE_URL.to_owned(),
    })
  }

  #[cfg(test)]
  pub fn with_base_url(api_token: String, base_url: String) -> io::Result<Self> {
    let mut linode = Self::new(api_token)?;
    linode.base_url = base_url.trim_end_matches('/').to_owned();
    Ok(linode)
  }

  async fn send(&self, request: RequestBuilder) -> io::Result<Response> {
    let response = request
      .bearer_auth(&self.api_token)
      .send()
      .await
      .map_err(|error| io::Error::other(format!("Linode request failed: {error}")))?;

    response
      .error_for_status()
      .map_err(|error| io::Error::other(format!("Linode API request failed: {error}")))
  }

  async fn list<T: DeserializeOwned>(&self, path: &str) -> io::Result<Vec<T>> {
    let mut items = Vec::new();
    let mut page = 1;

    loop {
      let response: Page<T> = self
        .send(
          self
            .client
            .get(format!("{}{path}", self.base_url))
            .query(&[("page", page), ("page_size", PAGE_SIZE)]),
        )
        .await?
        .json()
        .await
        .map_err(|error| {
          io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid Linode JSON response for {path}: {error}"),
          )
        })?;
      items.extend(response.data);

      if response.page >= response.pages {
        break;
      }
      page = response.page + 1;
    }

    Ok(items)
  }

  async fn upsert(
    &self,
    domain_id: u64,
    domain: &str,
    relative_name: &str,
    record_type: &str,
    target: &str,
    record: Option<&Record>,
  ) -> io::Result<()> {
    if let Some(record) = record {
      if record.target == target {
        tracing::info!("{domain} {record_type} record unchanged: {target}");
        return Ok(());
      }

      self
        .send(
          self
            .client
            .put(format!(
              "{}/domains/{domain_id}/records/{}",
              self.base_url, record.id
            ))
            .json(&serde_json::json!({ "target": target, "ttl_sec": TTL })),
        )
        .await?;
      tracing::info!("{domain} {record_type} record updated: {target}");
    } else {
      self
        .send(
          self
            .client
            .post(format!("{}/domains/{domain_id}/records", self.base_url))
            .json(&serde_json::json!({
              "name": relative_name,
              "type": record_type,
              "target": target,
              "ttl_sec": TTL,
            })),
        )
        .await?;
      tracing::info!("{domain} {record_type} record created: {target}");
    }

    Ok(())
  }
}

#[async_trait::async_trait]
impl Provider for Linode {
  async fn update(&self, domains: &[String], addresses: Addresses) -> io::Result<()> {
    let zones = self.list::<Domain>("/domains").await?;

    for domain in domains {
      let (zone, relative_name) = zones
        .iter()
        .filter_map(|zone| {
          record_name(domain, &zone.domain).map(|relative_name| (zone, relative_name))
        })
        .max_by_key(|(zone, _)| zone.domain.len())
        .ok_or_else(|| {
          io::Error::new(
            io::ErrorKind::NotFound,
            format!("No Linode zone found for {domain}"),
          )
        })?;
      let records = self
        .list::<Record>(&format!("/domains/{}/records", zone.id))
        .await?;

      for (record_type, target) in [
        addresses.ipv4.map(|address| ("A", address.to_string())),
        addresses.ipv6.map(|address| ("AAAA", address.to_string())),
      ]
      .into_iter()
      .flatten()
      {
        let mut matching_records = records
          .iter()
          .filter(|record| record.name == relative_name && record.record_type == record_type);
        let record = matching_records.next();
        if matching_records.next().is_some() {
          return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Multiple Linode {record_type} records found for {domain}"),
          ));
        }

        self
          .upsert(
            zone.id,
            domain,
            &relative_name,
            record_type,
            &target,
            record,
          )
          .await?;
      }
    }

    Ok(())
  }
}

#[derive(Deserialize)]
struct Page<T> {
  data: Vec<T>,
  page: u32,
  pages: u32,
}

#[derive(Deserialize)]
struct Domain {
  id: u64,
  domain: String,
}

#[derive(Deserialize)]
struct Record {
  id: u64,
  name: String,
  target: String,
  #[serde(rename = "type")]
  record_type: String,
}

#[cfg(test)]
mod tests {
  use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
  };

  use super::*;

  #[test]
  fn deserializes_required_linode_fields() {
    let domains: Page<Domain> = serde_json::from_str(
      r#"{"data":[{"id":42,"domain":"example.com","status":"active"}],"page":1,"pages":2,"results":20}"#,
    )
    .unwrap();
    assert_eq!(domains.data[0].id, 42);
    assert_eq!(domains.data[0].domain, "example.com");
    assert_eq!(domains.pages, 2);

    let records: Page<Record> = serde_json::from_str(
      r#"{"data":[{"id":7,"name":"api.auth","target":"192.0.2.1","type":"A","ttl_sec":300}],"page":1,"pages":1}"#,
    )
    .unwrap();
    assert_eq!(records.data[0].record_type, "A");
    assert_eq!(records.data[0].name, "api.auth");
  }

  #[tokio::test]
  async fn updates_existing_record_with_ttl_300() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
      let (stream, _) = listener.accept().unwrap();
      let mut reader = BufReader::new(stream);
      let mut request_line = String::new();
      reader.read_line(&mut request_line).unwrap();

      let mut headers = String::new();
      let mut content_length = 0;
      loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" {
          break;
        }
        let lowercase = line.to_ascii_lowercase();
        if lowercase.starts_with("content-length:") {
          content_length = lowercase.split_once(':').unwrap().1.trim().parse().unwrap();
        }
        headers.push_str(&lowercase);
      }

      let mut body = vec![0; content_length];
      reader.read_exact(&mut body).unwrap();
      let mut stream = reader.into_inner();
      stream
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .unwrap();
      (request_line, headers, body)
    });

    let linode = Linode::with_base_url("secret".to_owned(), format!("http://{address}")).unwrap();
    let record = Record {
      id: 7,
      name: "api.auth".to_owned(),
      target: "192.0.2.1".to_owned(),
      record_type: "A".to_owned(),
    };
    linode
      .upsert(
        42,
        "api.auth.example.com",
        "api.auth",
        "A",
        "192.0.2.2",
        Some(&record),
      )
      .await
      .unwrap();

    let (request_line, headers, body) = server.join().unwrap();
    assert_eq!(request_line, "PUT /domains/42/records/7 HTTP/1.1\r\n");
    assert!(headers.contains("authorization: bearer secret\r\n"));
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
      body,
      serde_json::json!({ "target": "192.0.2.2", "ttl_sec": 300 })
    );
  }
}
