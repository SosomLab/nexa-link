# Nexa Link relay kit 1.7.0-1

Settings, a service definition and a check script for running your own relay for
[Nexa Link](https://github.com/SosomLab/nexa-link), for people who would rather not use the public relay.

This is not a program. The relay itself is `iroh-relay` **1.7.0**, the server of the
[iroh](https://github.com/n0-computer/iroh) project; you download it from the iroh release `v1.7.0`.
The kit matches that version, which is the iroh version Nexa Link 0.2.x is built with.

## What is in it

- `README.md`: what you need, the install steps, how to point Nexa Link at your relay, and what to keep an eye on (who may use it, what it logs, updates).
- `config.toml.example`: the relay settings, with `relay.example` where your server's name goes. As it comes it leaves the relay open to everyone; the file shows how to limit it to a device list or a token.
- `iroh-relay.service`: a systemd service that runs the relay under its own account.
- `check.sh`: checks a relay from outside (`bash check.sh relay.example` prints `RELAY OK`).
- `LICENSE.md`: these files are under the PolyForm Noncommercial License 1.0.0, like Nexa Link. `iroh-relay` has its own license.

## Install

```sh
tar -xzf nexa-link-relay-kit-1.7.0-1.tar.gz
cd nexa-link-relay-kit-1.7.0-1
less README.md
```

Compare the file's SHA-256 with `SHA256SUMS` first.

## What has been checked

One server runs with these settings and this service definition: its certificate was issued, and two `nexa-link` programs met through it and moved to a direct path (2026-12-27). Not checked: the install steps as written from this archive on a fresh server, certificate renewal, other init systems, other versions of `iroh-relay`, and the token and device-list settings on that server.

## Versions

The kit's version is `<iroh version>-<revision>`. A new revision changes only these files; a new iroh version comes when Nexa Link moves to it. This release is separate from the Nexa Link releases (`v0.2.x`): installing Nexa Link does not need it.
