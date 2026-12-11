use std::{io, net::IpAddr};

use cloudflare::framework::{
  Environment,
  auth::Credentials,
  client::{ClientConfig, async_api::Client},
  endpoint::{Method, RequestBody, serialize_query, spec::EndpointSpec},
  response::{ApiFailure, ApiResult, ApiSuccess},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Addresses, Provider, record_name};

const TTL: u32 = 60;

#[derive(Debug, Deserialize)]
#[serde(transparent)]
struct ListResult<T>(Vec<T>);

#[derive(Debug, Deserialize)]
struct ZoneResponse {
  id: String,
  name: String,
}

impl ApiResult for ListResult<ZoneResponse> {}

#[derive(Debug, Deserialize)]
struct DnsRecordResponse {
  id: String,
  content: String,
}

impl ApiResult for ListResult<DnsRecordResponse> {}

#[derive(Debug, Deserialize)]
struct WriteResponse {}

impl ApiResult for WriteResponse {}

struct ListZones {
  params: ListZonesParams,
}

#[derive(Serialize)]
struct ListZonesParams {
  page: u32,
  per_page: u32,
  status: &'static str,
}

impl EndpointSpec for ListZones {
  type JsonResponse = ListResult<ZoneResponse>;
  type ResponseType = ApiSuccess<Self::JsonResponse>;

  fn method(&self) -> Method {
    Method::GET
  }

  fn path(&self) -> String {
    "zones".to_string()
  }

  #[inline]
  fn query(&self) -> Option<String> {
    serialize_query(&self.params)
  }
}

struct ListDnsRecords<'a> {
  zone_identifier: &'a str,
  params: ListDnsRecordsParams<'a>,
}

#[derive(Serialize)]
struct ListDnsRecordsParams<'a> {
  name: &'a str,
  #[serde(rename = "type")]
  record_type: &'a str,
  page: u32,
  per_page: u32,
}

impl EndpointSpec for ListDnsRecords<'_> {
  type JsonResponse = ListResult<DnsRecordResponse>;
  type ResponseType = ApiSuccess<Self::JsonResponse>;

  fn method(&self) -> Method {
    Method::GET
  }

  fn path(&self) -> String {
    format!("zones/{}/dns_records", self.zone_identifier)
  }

  #[inline]
  fn query(&self) -> Option<String> {
    serialize_query(&self.params)
  }
}

struct PatchDnsRecord<'a> {
  zone_identifier: &'a str,
  identifier: &'a str,
  params: PatchDnsRecordParams<'a>,
}

#[derive(Serialize)]
struct PatchDnsRecordParams<'a> {
  content: &'a str,
  ttl: u32,
}

impl EndpointSpec for PatchDnsRecord<'_> {
  type JsonResponse = WriteResponse;
  type ResponseType = ApiSuccess<Self::JsonResponse>;

  fn method(&self) -> Method {
    Method::PATCH
  }

  fn path(&self) -> String {
    format!(
      "zones/{}/dns_records/{}",
      self.zone_identifier, self.identifier
    )
  }

  #[inline]
  fn body(&self) -> Option<RequestBody<'_>> {
    let body =
      serde_json::to_string(&self.params).expect("Cloudflare DNS PATCH parameters must serialize");
    Some(RequestBody::Json(body))
  }
}

struct CreateDnsRecord<'a> {
  zone_identifier: &'a str,
  params: CreateDnsRecordParams<'a>,
}

#[derive(Serialize)]
struct CreateDnsRecordParams<'a> {
  name: &'a str,
  #[serde(rename = "type")]
  record_type: &'a str,
  content: &'a str,
  ttl: u32,
}

impl EndpointSpec for CreateDnsRecord<'_> {
  type JsonResponse = WriteResponse;
  type ResponseType = ApiSuccess<Self::JsonResponse>;

  fn method(&self) -> Method {
    Method::POST
  }

  fn path(&self) -> String {
    format!("zones/{}/dns_records", self.zone_identifier)
  }

  #[inline]
  fn body(&self) -> Option<RequestBody<'_>> {
    let body =
      serde_json::to_string(&self.params).expect("Cloudflare DNS POST parameters must serialize");
    Some(RequestBody::Json(body))
  }
}

pub struct Cloudflare {
  client: Client,
}

impl Cloudflare {
  pub fn new(api_token: String) -> io::Result<Self> {
    Self::with_environment(api_token, Environment::Production)
  }

  fn with_environment(api_token: String, environment: Environment) -> io::Result<Self> {
    let credentials = Credentials::UserAuthToken { token: api_token };
    let client = Client::new(credentials, ClientConfig::default(), environment)
      .map_err(|error| io::Error::other(format!("Could not create Cloudflare client: {error}")))?;
    Ok(Self { client })
  }

  #[cfg(test)]
  fn with_base_url(api_token: String, base_url: String) -> io::Result<Self> {
    Self::with_environment(
      api_token,
      Environment::Custom(format!("{}/", base_url.trim_end_matches('/'))),
    )
  }

  async fn zones(&self) -> io::Result<Vec<ZoneResponse>> {
    let mut zones = Vec::new();
    let mut page = 1;

    loop {
      let response = self
        .client
        .request(&ListZones {
          params: ListZonesParams {
            page,
            per_page: 50,
            status: "active",
          },
        })
        .await
        .map_err(api_error)?;
      let total_pages = total_pages(&response.result_info)?;
      zones.extend(response.result.0);

      if page >= total_pages {
        return Ok(zones);
      }
      page += 1;
    }
  }

  async fn records(
    &self,
    zone_id: &str,
    domain: &str,
    record_type: &str,
  ) -> io::Result<Vec<DnsRecordResponse>> {
    let mut records = Vec::new();
    let mut page = 1;

    loop {
      let response = self
        .client
        .request(&ListDnsRecords {
          zone_identifier: zone_id,
          params: ListDnsRecordsParams {
            name: domain,
            record_type,
            page,
            per_page: 100,
          },
        })
        .await
        .map_err(api_error)?;
      let total_pages = total_pages(&response.result_info)?;
      records.extend(response.result.0);

      if page >= total_pages {
        return Ok(records);
      }
      page += 1;
    }
  }

  async fn upsert(
    &self,
    zone_id: &str,
    domain: &str,
    record_type: &str,
    address: IpAddr,
    record: Option<&DnsRecordResponse>,
  ) -> io::Result<()> {
    let target = address.to_string();

    if let Some(record) = record {
      if record
        .content
        .parse::<IpAddr>()
        .is_ok_and(|content| content == address)
      {
        tracing::info!("{domain} {record_type} record unchanged: {target}");
        return Ok(());
      }

      self
        .client
        .request(&PatchDnsRecord {
          zone_identifier: zone_id,
          identifier: &record.id,
          params: PatchDnsRecordParams {
            content: &target,
            ttl: TTL,
          },
        })
        .await
        .map_err(api_error)?;
      tracing::info!("{domain} {record_type} record updated: {target}");
    } else {
      self
        .client
        .request(&CreateDnsRecord {
          zone_identifier: zone_id,
          params: CreateDnsRecordParams {
            name: domain,
            record_type,
            content: &target,
            ttl: TTL,
          },
        })
        .await
        .map_err(api_error)?;
      tracing::info!("{domain} {record_type} record created: {target}");
    }

    Ok(())
  }
}

#[async_trait::async_trait]
impl Provider for Cloudflare {
  async fn update(&self, domains: &[String], addresses: Addresses) -> io::Result<()> {
    let zones = self.zones().await?;

    for domain in domains {
      let zone = zones
        .iter()
        .filter(|zone| record_name(domain, &zone.name).is_some())
        .max_by_key(|zone| zone.name.len())
        .ok_or_else(|| {
          io::Error::new(
            io::ErrorKind::NotFound,
            format!("No Cloudflare zone found for {domain}"),
          )
        })?;

      for (record_type, address) in [
        addresses.ipv4.map(|address| ("A", IpAddr::V4(address))),
        addresses.ipv6.map(|address| ("AAAA", IpAddr::V6(address))),
      ]
      .into_iter()
      .flatten()
      {
        let records = self.records(&zone.id, domain, record_type).await?;
        let record = match records.as_slice() {
          [] => None,
          [record] => Some(record),
          _ => {
            return Err(io::Error::new(
              io::ErrorKind::InvalidData,
              format!("Multiple Cloudflare {record_type} records found for {domain}"),
            ));
          }
        };
        self
          .upsert(&zone.id, domain, record_type, address, record)
          .await?;
      }
    }

    Ok(())
  }
}

fn total_pages(result_info: &Option<Value>) -> io::Result<u32> {
  result_info
    .as_ref()
    .and_then(|info| info.get("total_pages"))
    .and_then(|value| value.as_u64())
    .and_then(|value| u32::try_from(value).ok())
    .ok_or_else(|| {
      io::Error::new(
        io::ErrorKind::InvalidData,
        "Cloudflare response is missing result_info.total_pages",
      )
    })
}

fn api_error(error: ApiFailure) -> io::Error {
  io::Error::other(format!("Cloudflare API request failed: {error}"))
}

#[cfg(test)]
mod tests {
  use httpmock::prelude::*;
  use serde_json::{Value, json};

  use super::*;

  fn zone() -> Value {
    json!({
      "id": "zone-id",
      "name": "example.com",
      "status": "pending",
      "type": "secondary"
    })
  }

  fn record(content: &str) -> Value {
    json!({"id": "record-id", "content": content})
  }

  #[tokio::test]
  async fn updates_ipv4_and_creates_ipv6_records() {
    let server = MockServer::start_async().await;
    let zones = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones")
          .query_param("page", "1")
          .query_param("per_page", "50")
          .query_param("status", "active")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [zone()],
          "result_info": {"total_pages": 1}
        }));
      })
      .await;
    let list_a = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones/zone-id/dns_records")
          .query_param("name", "api.auth.example.com")
          .query_param("type", "A")
          .query_param("page", "1")
          .query_param("per_page", "100")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [record("192.0.2.1")],
          "result_info": {"total_pages": 1}
        }));
      })
      .await;
    let list_aaaa = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones/zone-id/dns_records")
          .query_param("name", "api.auth.example.com")
          .query_param("type", "AAAA")
          .query_param("page", "1")
          .query_param("per_page", "100")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [],
          "result_info": {"total_pages": 1}
        }));
      })
      .await;
    let update_a = server
      .mock_async(|when, then| {
        when
          .method(PATCH)
          .path("/zones/zone-id/dns_records/record-id")
          .header("authorization", "Bearer token")
          .json_body(json!({"content": "192.0.2.2", "ttl": 60}));
        then.json_body(json!({
          "success": true,
          "result": {"proxied": true, "comments": ["preserved"]}
        }));
      })
      .await;
    let create_aaaa = server
      .mock_async(|when, then| {
        when
          .method(POST)
          .path("/zones/zone-id/dns_records")
          .header("authorization", "Bearer token")
          .json_body(json!({
            "name": "api.auth.example.com",
            "type": "AAAA",
            "content": "2001:db8::2",
            "ttl": 60
          }));
        then.json_body(json!({"success": true, "result": {}}));
      })
      .await;
    let cloudflare = Cloudflare::with_base_url("token".into(), server.base_url()).unwrap();
    let addresses = Addresses {
      ipv4: Some("192.0.2.2".parse().unwrap()),
      ipv6: Some("2001:db8::2".parse().unwrap()),
    };

    cloudflare
      .update(&["api.auth.example.com".into()], addresses)
      .await
      .unwrap();

    zones.assert_async().await;
    list_a.assert_async().await;
    list_aaaa.assert_async().await;
    update_a.assert_async().await;
    create_aaaa.assert_async().await;
  }

  #[tokio::test]
  async fn paginates_zones_and_each_record_type() {
    let server = MockServer::start_async().await;
    let zones_page_1 = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones")
          .query_param("page", "1")
          .query_param("per_page", "50")
          .query_param("status", "active")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [],
          "result_info": {"total_pages": 2}
        }));
      })
      .await;
    let zones_page_2 = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones")
          .query_param("page", "2")
          .query_param("per_page", "50")
          .query_param("status", "active")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [zone()],
          "result_info": {"total_pages": 2}
        }));
      })
      .await;
    let a_page_1 = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones/zone-id/dns_records")
          .query_param("name", "api.example.com")
          .query_param("type", "A")
          .query_param("page", "1")
          .query_param("per_page", "100")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [],
          "result_info": {"total_pages": 2}
        }));
      })
      .await;
    let a_page_2 = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones/zone-id/dns_records")
          .query_param("name", "api.example.com")
          .query_param("type", "A")
          .query_param("page", "2")
          .query_param("per_page", "100")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [record("192.0.2.2")],
          "result_info": {"total_pages": 2}
        }));
      })
      .await;
    let aaaa_page_1 = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones/zone-id/dns_records")
          .query_param("name", "api.example.com")
          .query_param("type", "AAAA")
          .query_param("page", "1")
          .query_param("per_page", "100")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [],
          "result_info": {"total_pages": 2}
        }));
      })
      .await;
    let aaaa_page_2 = server
      .mock_async(|when, then| {
        when
          .method(GET)
          .path("/zones/zone-id/dns_records")
          .query_param("name", "api.example.com")
          .query_param("type", "AAAA")
          .query_param("page", "2")
          .query_param("per_page", "100")
          .header("authorization", "Bearer token");
        then.json_body(json!({
          "success": true,
          "result": [record("2001:db8::2")],
          "result_info": {"total_pages": 2}
        }));
      })
      .await;
    let cloudflare = Cloudflare::with_base_url("token".into(), server.base_url()).unwrap();
    let addresses = Addresses {
      ipv4: Some("192.0.2.2".parse().unwrap()),
      ipv6: Some("2001:db8::2".parse().unwrap()),
    };

    cloudflare
      .update(&["api.example.com".into()], addresses)
      .await
      .unwrap();

    zones_page_1.assert_async().await;
    zones_page_2.assert_async().await;
    a_page_1.assert_async().await;
    a_page_2.assert_async().await;
    aaaa_page_1.assert_async().await;
    aaaa_page_2.assert_async().await;
  }
}
