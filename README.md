# ddns

[![license](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue")](LICENSE-MIT)
[![API](https://docs.rs/ddns/badge.svg)](https://docs.rs/ddns)
[![Crate](https://img.shields.io/crates/v/ddns.svg)](https://crates.io/crates/ddns)

Dynamic DNS client for Cloudflare and Linode. It detects public IPv4 and IPv6 addresses over HTTPS and creates or updates matching A and AAAA records. It supports apex and multi-level subdomain records.

## Configure

Copy `config.example.json` to `config.json`.

### Cloudflare

```json
{
  "provider": "cloudflare",
  "domains": ["home.example.com"],
  "api_token": "YOUR_TOKEN",
  "log_level": "info"
}
```

Use an API token with **Zone:Read** and **DNS:Edit** for the required zones. New records use a 60-second TTL and are DNS-only. Updates preserve the record's `proxied` setting and other metadata.

### Linode

```json
{
  "provider": "linode",
  "domains": ["home.example.com"],
  "api_token": "YOUR_TOKEN",
  "log_level": "info"
}
```

Use a token with domain read/write access. Records use a 300-second TTL.

Existing Linode configuration files remain valid: `provider` defaults to `linode`, and `linode_api_key` is accepted as an alias for `api_token`.

Environment variables use the `DDNS_` prefix. For example:

```bash
export DDNS_PROVIDER=cloudflare
export DDNS_API_TOKEN=YOUR_TOKEN
export DDNS_LOG_LEVEL=info
```

The legacy `LINODE_DDNS_` prefix is also supported.

## Run

Update once:

```bash
ddns --config config.json run
```

Update every hour:

```bash
ddns --config config.json watch --interval-in-seconds 3600
```

Watch mode stores the last successfully updated addresses in memory. It skips Cloudflare and Linode API calls while the public addresses remain unchanged. Public IP lookup still runs each interval. The cache resets after a restart and is not updated after a failed provider update.

Add domains from the CLI:

```bash
ddns --config config.json run --domains home.example.com api.example.com
```

If a domain has multiple records of the same type, the update fails instead of changing an arbitrary record.

## Docker

For non-native ARM builds, install QEMU/binfmt once. This command needs a privileged container:

```bash
docker run --privileged --rm tonistiigi/binfmt --install arm64,arm
```

Build x86_64, aarch64, and armv7 images locally:

```bash
./scripts/docker-bake.sh
```

This creates these local tags without pushing them:

- `aicacia/ddns:{CARGO_VERSION}-x86_64`
- `aicacia/ddns:{CARGO_VERSION}-aarch64`
- `aicacia/ddns:{CARGO_VERSION}-armv7`

Run the x86_64 image:

```bash
docker run --rm -v ${PWD}/config.json:/app/config.json:ro \
  aicacia/ddns:{CARGO_VERSION}-x86_64
```

After `docker login`, build all architectures and push one multi-architecture image index with both release tags:

```bash
./scripts/docker-bake.sh release
```

This publishes only `aicacia/ddns:{CARGO_VERSION}` and `aicacia/ddns:latest`. It does not publish the architecture-specific tags. Docker selects the correct architecture when users run either release tag.

The script reads the package `version` from the tracked `Cargo.toml`. Update that value and refresh `Cargo.lock` in a release commit. The script passes the version to every image tag; no separate Docker version needs editing.

## Develop

Requires Rust 1.88 or newer.

```bash
cargo test --all-features
cargo clippy --all-targets --all-features -- -D warnings
```
