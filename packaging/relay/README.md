# Running your own relay

Nexa Link devices that cannot see each other's address meet through a **relay** (a rendezvous server):
it introduces the two devices by their IDs and passes the few packets needed to punch a hole through
the NATs. After that the devices talk directly. Session data does not go through the relay
(the path policy is direct-only); see `PRIVACY.md` for the one UDP exception and what a relay can see.

The relay is not part of Nexa Link. It is `iroh-relay`, the server of the [iroh](https://github.com/n0-computer/iroh)
project, version **1.7.0** to match the iroh version Nexa Link is built with. This folder holds the
settings and the service definition to run it for Nexa Link on a Linux server with systemd.

What has been checked: one server set up exactly this way (certificate issued, two `nexa-link`
programs met through it and moved to a direct path, 2026-12-27). Not checked: certificate renewal,
other init systems, other versions of `iroh-relay`, the shared-token setting on that server.

## What you need

- A Linux server (x86-64) with a public IPv4 address. It is small: a few MB of memory when idle,
  about 160 KB per connected device.
- A DNS name pointing straight at it (an A record). A proxy in front that terminates TLS or carries
  only HTTP will not work: the certificate is requested over TLS on port 443, and address discovery
  uses UDP.
- Open to the internet: **TCP 443** (the relay itself and the certificate request) and **UDP 7842**
  (address discovery; without it a device takes about 3 seconds longer to become reachable).
  TCP 80 is optional.

## Install

1. Download `iroh-relay-v1.7.0-x86_64-unknown-linux-musl.tar.gz` from the iroh release `v1.7.0`
   and compare its SHA-256 with the one the release page shows.
2. Put the program in place and make the account:

   ```sh
   sudo install -d /opt/iroh-relay /etc/iroh-relay
   sudo install -m 0755 iroh-relay /opt/iroh-relay/iroh-relay
   sudo useradd --system --no-create-home --shell /usr/sbin/nologin iroh-relay
   ```

3. Copy `config.toml.example` to `/etc/iroh-relay/config.toml`, replace `relay.example` and the
   contact address, and decide who may use the relay (the `access` lines):

   ```sh
   sudo install -m 0640 -o root -g iroh-relay config.toml.example /etc/iroh-relay/config.toml
   sudoedit /etc/iroh-relay/config.toml
   ```

4. Register and start the service:

   ```sh
   sudo install -m 0644 iroh-relay.service /etc/systemd/system/iroh-relay.service
   sudo systemctl daemon-reload
   sudo systemctl enable --now iroh-relay
   ```

5. Open the two ports in the server's firewall and, on a cloud server, in the provider's network rules.
6. Check from another machine: `bash check.sh relay.example` prints `RELAY OK`. The first start needs
   a few seconds to get its certificate.

On a server with SELinux in enforcing mode, a program under `/opt` started by systemd ran without
extra rules on the server that was checked; if yours refuses, look at `journalctl -u iroh-relay` and the audit log.

## Use it from Nexa Link

On both devices, either on the command line or in `settings.conf`:

```sh
nexa-link expose --relay https://relay.example
nexa-link connect <peer-id> rdp --relay https://relay.example
```

```
net.relay=https://relay.example
net.relay_token=<token>        # only if the relay asks for one (access.shared_token)
```

`nexa-link doctor` says whether the relay and its address discovery answer. A line `relay ready` from
`expose` means it has its seat on the relay; `path direct` means the two devices now talk directly.

## Keeping it

- **Who may use it.** An open relay can be used by anyone who knows its name, for any iroh program,
  not only Nexa Link. Session data does not pass through it, so the cost is connections and memory,
  but you may still prefer a token or an allow list (see the settings file). Address discovery on
  UDP 7842 answers everyone regardless.
- **What it logs.** The service log (`journalctl -u iroh-relay`) holds the IP addresses and the first
  characters of the IDs of the devices that connect. Decide how long you keep it.
- **Stopping.** The service stops the server with SIGINT so that it cleans up.
- **Updates.** Keep `iroh-relay` at the iroh version of the Nexa Link release you use (1.7.0 now).
  Replace the program file and restart the service; devices reconnect by themselves.
