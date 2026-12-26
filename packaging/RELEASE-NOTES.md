Peer-to-peer tunnel for RDP, Screen Sharing, SSH, and PowerShell. No port forwarding or VPN required.

This is an early preview. The packages are **not code-signed yet**, so the OS will warn when you open them. Check the download against `SHA256SUMS` first.

## Which file

| Your PC | Install (runs as a system service) | Portable (no install, no administrator) |
| --- | --- | --- |
| Windows x64 | `nexa-link-<version>-windows-x64.zip` | `nexa-link-<version>-windows-x64-portable.zip` |
| macOS, Apple Silicon | `nexa-link-<version>-macos-arm64.pkg` | `nexa-link-<version>-macos-arm64-portable.tar.gz` |
| macOS, Intel | (not yet) | `nexa-link-<version>-macos-x64-portable.tar.gz` |
| Linux x86_64 (Debian, Ubuntu) | `nexa-link_<version>_amd64.deb` | `nexa-link-<version>-linux-x64-portable.tar.gz` |

Use the portable bundle on a PC that is not yours (or just to try it): unpack it and run `nexa-link` from that folder. Its settings and device identity stay in the `nexa-link-data` folder beside the program.

## Install

- **Windows**: unpack the zip, right-click `install.cmd` and choose *Run as administrator*. To remove it, run `uninstall.cmd` the same way.
- **macOS**: `sudo installer -pkg nexa-link-<version>-macos-arm64.pkg -target /` (double-clicking an unsigned package is refused by Gatekeeper). To remove it: `sudo /opt/nexa-link/uninstall.sh`.
- **Linux**: `sudo apt install ./nexa-link_<version>_amd64.deb`. To remove it: `sudo apt remove nexa-link` (`sudo dpkg --purge nexa-link` also deletes the device identity and allow list).
- **Portable, macOS**: a downloaded file is quarantined. After unpacking, run `xattr -d com.apple.quarantine nexa-link` once in that folder.

## First connection

On the PC you want to reach:

```
nexa-link id
nexa-link allow <id of the other PC> rdp
nexa-link expose
```

On the PC you connect from:

```
nexa-link id
nexa-link connect <id of the first PC> rdp
```

Then open your remote desktop program on the address `connect` prints (for example `mstsc /v:127.0.0.1:13389`). See the [README](https://github.com/SosomLab/nexa-link#readme) for SSH, Screen Sharing, relays (`--relay`), and settings.

Two PCs behind different routers need a relay to find each other: give both sides the same `--relay https://<your relay>`. Session data still goes directly between the two PCs, never through the relay.

## Not in this release

Code signing and notarization, a window program (it exists in the source tree but is not packaged yet), a real Windows service (a boot task is used), rpm packages, and Windows on ARM.

License: PolyForm Noncommercial 1.0.0 (free for personal and noncommercial use).
