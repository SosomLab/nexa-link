# Nexa Link

English | [한국어](README.ko.md)

**Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell. No port forwarding or VPN required.**

## Status

**Early design — not usable yet.** There is no release, no installer and no finished command-line interface. The design documents are being written first; features will follow.

## What it does

- Lets you reach your own PC with the remote tools you already use: Remote Desktop (RDP), Screen Sharing, SSH and PowerShell.
- Needs no port forwarding on your router and no VPN.
- After the two PCs find each other (hole punching), they talk to each other directly — traffic does not go through a server.
- Targets Windows, macOS and Linux.

## How it works (concept)

1. An agent runs on **both** PCs — the one you connect from and the one you connect to. The built-in remote tools cannot do hole punching on their own, so the agents do it for them.
2. On your side, you point your usual remote tool at `localhost`; the local agent carries the connection to the other PC.
3. Once hole punching succeeds, the agents exchange data **directly**, PC to PC.
4. The default path policy is **direct-only**: if no direct path can be made, no connection is made. A rate-limited relay fallback is considered only as a future extension.

## Target OS

Windows · macOS · Linux

## Documentation

Developer documents are in Korean: [docs/README.md](docs/README.md) (index) · [docs/STATUS.md](docs/STATUS.md) (current status).

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md) — free for personal and noncommercial use; commercial use needs a separate license. ([Korean](LICENSE.ko.md))
