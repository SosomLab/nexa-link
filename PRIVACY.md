# Privacy notice

Nexa Link connects two of your own devices directly. There is no Nexa Link account, no Nexa Link server that your sessions pass through, and the program collects nothing for its developer: no analytics, no usage reports, no crash reports, no update checks. One thing reaches a server run by the developer, and only if you switch it on: the public relay (`net.public_relay`, off by default), which is described below.

This notice lists everything the program sends over the network, to whom, and how to send less. It describes the program as it is built from this repository. ([Korean](PRIVACY.ko.md))

## What stays on your device

- **Your device identity** (a private key) is created on the device and never leaves it. Only the public half, the device ID, is shown to others.
- **Your allow list, settings and audit log** are files in the settings folder on your device. Nothing uploads them.
- **Names you give devices** (`nexa-link alias`) are kept in `aliases.conf` in the same folder: the name and the device's ID. A name is never sent to another device or to a relay; commands turn it into the device ID before anything else happens.
- **Your links** (`nexa-link link`) are kept in `links.conf` in the same folder: the other device's ID, the service, the local port, and any address you gave for that device.
- **The audit log is off by default.** If you turn it on (`audit.file`), it records connection attempts with the time, the other device's ID, the service and the byte count. It does not record what was sent in a session, and it does not record IP addresses.

## What is sent, and to whom

| Who receives it | What they receive | When |
| --- | --- | --- |
| The developer (SosomLab), or any analytics, telemetry or update service | Nothing, except what the public relay below receives if you switch it on | Never, with that one exception |
| Public relay, discovery or DNS services you did not configure or switch on | Nothing | Never |
| The public relay run by SosomLab (`https://nlink.sosomlab.com`) | The same as a relay you configured (next rows): your device ID, your public IP address, when you connect, the ID of the device you are looking for, and the size and timing of the packets used to find it. The server's system log keeps the IP address and port and the first characters of the device ID of devices that connect; how long it is kept has not been set yet. Your relay token (`net.relay_token`) is **not** sent to it. | Only if you switch it on (`net.public_relay=on`) and have not set a relay of your own. It is off by default. |
| The DNS server your device already uses | The host name of your relay | Only if you set a relay by name or switch on the public relay |
| A relay you configured (`net.relay`) | Your device ID, your public IP address, when you connect, the ID of the device you are looking for, and the size and timing of the packets used to find it. When a device asks yours to dial back (`path.dial_back_secs`), your device also joins the relay under a one-off device ID made for that connection; the request and that ID pass through the relay end-to-end encrypted, so the relay is not told whose ID it is, but it can guess: the new ID comes from your IP address moments later and looks for the same device. Your relay token (`net.relay_token`), over HTTPS only, to every relay you configured. | Only if you set a relay. None is set by default. |
| A relay you configured | Your session data: **nothing**, with one narrow exception. Sessions travel directly between the two devices and are end-to-end encrypted. The exception: when you forward UDP with the default `udp.direct_guard=selected`, up to one send queue of UDP datagrams (`udp.send_buffer_bytes`, 64 KiB by default) may leave through the relay at the moment a direct path dies. They stay end-to-end encrypted, so the relay cannot read them. Set `udp.direct_guard=strict` to rule this out. | Only at that moment, and only when forwarding UDP |
| A device you allowed | The session you opened to it (remote desktop, SSH and so on), and whether the service you asked for is running | While connected |
| Any device that knows your device ID and can reach you, **even one you have not allowed** | That a device with this ID is online, and the network addresses of your device (private, VPN and public addresses with the port in use, and any address you listed in `net.external_addr`). The addresses are sent so that the two devices can find a direct path, and the networking library sends them before the program can refuse the connection. | When that device connects |
| Any device you have not allowed | A 4-byte refusal. It is the same for an unknown device and for a service you did not allow, so it does not reveal which services exist. | When it asks for a service |
| Someone watching the network path | The ID of the device being connected to, the protocol name `nexa-link/1`, and the IP addresses and ports of both ends. Not the content. | While connecting |
| Other devices on your local network | Nothing. Local ports opened by the program listen on this computer only (127.0.0.1). | Never |

## How to send less

- **Do not set a relay and leave the public relay off** (the default) and give the other device your address yourself. Then nothing is sent to any server.
- **Run your own relay** if you need one, and protect it with a token, so that only your devices can use it. A relay in `net.relay` takes the place of the public one.
- **Leave `net.public_relay` off** (the default) unless you want SosomLab's relay to introduce your devices. Both devices must have it on to meet through it.
- **Bind to one address** (`net.bind`) so that only that address is offered to other devices, instead of every address your computer has.
- **Turn on `acl.silent_deny`** so that devices you have not allowed get no answer at all.
- **Keep your device ID to yourself.** A device needs your ID before it can attempt a connection.
- **Remove links you no longer use** (`nexa-link unlink`). A link keeps trying to reach its device until you remove it, also after a restart, so a relay keeps seeing those attempts (their time and the ID you look for), and the link's local port stays open to programs on this computer.

## Known limits

- A device that knows your device ID and can reach your computer learns your network addresses even if it is not on your allow list. This comes from how the networking library finds a direct path and cannot be turned off in this version. Binding to one address reduces what is sent.
- Someone watching the network can see which device ID is being connected to. The session content stays encrypted.
- The relay you choose sees which device IDs look for each other and from which IP addresses. Choose a relay you trust, or run your own. This holds for SosomLab's public relay too, if you switch it on.

## Other programs involved

Nexa Link carries the traffic of the remote access program you use with it (Remote Desktop, Screen Sharing, SSH, PowerShell). What those programs send to each other, and their own privacy terms, are outside this notice.

## Questions and changes

Questions and reports go to the issue tracker of this repository. For a security problem, please do not post details publicly; say only that you have a security report and ask for a private channel.

When the program starts sending something new, this notice is updated in the same change.
