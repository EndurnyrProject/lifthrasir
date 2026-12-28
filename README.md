<p align="center">
  <img width="300" height="300" src="https://iili.io/KbXkCeR.md.png">
</p>

[![](https://dcbadge.limes.pink/api/server/https://discord.gg/xGq832HYey)](https://discord.gg/xGq832HYey)

# Lifthrasir

A Ragnarok Online client built with Rust and Bevy. This is a learning project, and I want room to try new ideas while keeping the feel of the original game. A perfect 1:1 remake isn't the goal.

You’ll need Rust and your own legitimate Ragnarok Online GRF files. Game data is proprietary and isn't included here.

For approved assets, see [publishing and verifying signed releases](docs/asset-distribution.md). Local play does not require publishing.

## Getting started

Clone the repo, put your GRF files in `assets/`, configure `assets/loader.toml`, then follow the [development guide](docs/development.md) to convert the data and build a pak. Once that’s done, run:

```bash
cargo run -p lifthrasir --features dev
```

For an overview of the crates and how they fit together, see [Architecture](docs/architecture.md).

## Server compatibility

The client currently works with [Aesir](https://github.com/EndurnyrProject/aesir). The network boundary is protocol-neutral, so other server adapters are possible, but rAthena compatibility isn't a project goal.

### Verify the game server

QUIC always encrypts the connection. For production, configure Aesir with a certificate chain and matching private key (see its README). In `assets/data/config/clientinfo.toml`, keep `server.ip` as the login IP and add one of these sections. All three endpoints (login, character and zone) must present certificates valid for the same `server_name`, even if their IPs differ.

For a certificate trusted by the platform:

```toml
[server.security]
mode = "public_ca"
server_name = "game.example.com"
```

For your own CA, ship its **public certificate only** at `assets/data/config/certs/ca.pem`. The path is relative to `ro://`, so the PEM can also be packaged in the pak. Distribute the configuration and PEM through a trusted channel. Do not include any private key in client assets.

```toml
[server.security]
mode = "private_ca"
server_name = "game.example.com"
ca_certificate = "config/certs/ca.pem"
```

Private mode trusts only the supplied roots. Both modes verify the chain, hostname and validity dates before login or session credentials are sent. There is no insecure retry. Renewing a server certificate under the same CA and name does not require updating the client.

With no security section the client verifies the login IP against platform roots, except debug builds using `127.0.0.1`, which allow Aesir’s bundled development certificate. For local testing with a release build, set `mode = "development"` under `[server.security]`. This disables identity verification for every hop. Never distribute that setting to players.

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for project guidance.

## Thanks

This project borrows code and ideas from:

- [RagnarokRebuildTcp](https://github.com/Doddler/RagnarokRebuildTcp)
- [BrowEdit3](https://github.com/Borf/BrowEdit3)
- [GRFEditor](https://github.com/Tokeiburu/GRFEditor)
- [Korangar](https://github.com/vE5li/korangar)

## Legal notice

This project is not affiliated with, endorsed by, or connected to Gravity Co., Ltd. or any official Ragnarok Online server. Users must provide their own legitimate game data files and comply with all applicable terms of service.
