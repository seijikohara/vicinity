<div align="center">

<img src="docs/images/icon.png" alt="Icon of Vicinity" width="112">

# Vicinity

**Vicinity finds out where your connection fails and which devices are on your network**

[![CI](https://github.com/seijikohara/vicinity/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/seijikohara/vicinity/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/seijikohara/vicinity?label=release)](https://github.com/seijikohara/vicinity/releases/latest)
[![License](https://img.shields.io/github/license/seijikohara/vicinity)](LICENSE)

[Install](#install) | [First steps](#first-steps) | [Limits](#limits) | [User guide](docs/guide.md) | [Contribute](CONTRIBUTING.md)

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/diagnosis-problem-dark.png">
  <img src="docs/images/diagnosis-problem-light.png" alt="The page Diagnosis with the title “Data gets lost between your router and the provider”. The page shows the way from the Mac to the Internet with a problem at the provider, a chart of the response times, and a finding with three steps.">
</picture>

Vicinity is a network and Wi-Fi scanner for Macs with Apple silicon.

- **Diagnosis:** Vicinity measures each part of your connection: signal, access point, router, name lookup, provider, and Internet. The page names the part with the problem.
- **Next steps:** Each finding explains the problem in plain words, shows the measured values, and lists what you can do.
- **Speed:** A test measures the download speed, the upload speed, and the delay under load. The test runs only when you start it.
- **Devices:** A scan finds the devices on your network with their names, manufacturers, models, and services. Vicinity estimates the kind of each device and shows the reasons.
- **Windows computers and printers:** A scan asks Windows computers, printers, and scanners for their names. Printers and scanners also tell their manufacturers and models.
- **Ports:** A check of one device finds its open ports. Select 100 common ports, the ports 1 to 1,023, all 65,535 ports, or your own ports.
- **Services:** After a click, Vicinity asks the open ports of a device for their services. The list shows the products, versions, titles of web pages, and certificates.
- **Unknown devices:** Vicinity remembers your devices and marks each device that appears for the first time. You can add names and notes.
- **Wi-Fi channels:** A chart shows the networks nearby with the width of their channels. Vicinity recommends a channel and gives the reason.
- **Interfaces:** A page shows each network interface of your Mac with its addresses, router, name servers, link speed, transferred data, and errors.
- **Local records:** Vicinity contains no account and no telemetry. Your devices and measurements stay on your Mac, and [Privacy](#privacy) lists every connection.

## Install

| Requirement | Value |
| --- | --- |
| Mac | Apple silicon. Vicinity does not support an Intel processor. |
| macOS | 14 or later. Development and tests use macOS 26, and earlier versions are untested. |

### Install with Homebrew

1. Run the command:

   ```sh
   brew install --cask seijikohara/tap/vicinity
   ```

2. [Approve the app](#approve-the-app).
3. [Allow the local network](#allow-the-local-network).

| Task | Command |
| --- | --- |
| Update the app | `brew upgrade --cask vicinity` |
| Remove the app | `brew uninstall --cask vicinity` |
| Remove the app, your settings, and the records of your devices | `brew uninstall --zap --cask vicinity` |
| Install the nightly build | `brew install --cask seijikohara/tap/vicinity@nightly` |
| Update the nightly build | `brew upgrade --cask vicinity@nightly` |

- **Release:** The cask contains a new release within one day.
- **Nightly build:** The build contains the latest commit of the `develop` branch. `brew upgrade` skips the build unless you name the cask, because the build has no version.
- **One cask:** You can install only one of the two casks at the same time.

### Install without Homebrew

1. Download a build:

   | Build | Content | Download |
   | --- | --- | --- |
   | Release | The latest release, from the `main` branch | [`Vicinity-arm64.zip`](https://github.com/seijikohara/vicinity/releases/latest/download/Vicinity-arm64.zip) |
   | Nightly | The latest commit of the `develop` branch | [`Vicinity-nightly-arm64.zip`](https://github.com/seijikohara/vicinity/releases/download/nightly/Vicinity-nightly-arm64.zip) |

2. Open the archive.
3. Move **Vicinity** to the **Applications** folder.
4. [Approve the app](#approve-the-app).
5. [Allow the local network](#allow-the-local-network).

> [!NOTE]
> Vicinity does not update itself. To update the app, repeat the steps.

### Approve the app

macOS blocks the first start of Vicinity, because Apple has not notarized the app.

- **Reason:** The notarization needs a paid Apple Developer account, which the project does not have.
- **Repetition:** macOS asks again after each update, because macOS cannot recognize two builds as the same app.

> [!IMPORTANT]
> Approve the app only if you trust the repository.

1. Open **Vicinity**. macOS shows a warning.
2. In the warning, select **Done**, not **Move to Trash**.
3. Open **System Settings** > **Privacy & Security**.
4. Under **Security**, select **Open Anyway** next to the message about Vicinity. The button disappears about one hour after step 1.
5. Enter your login password.

Apple describes the steps in [Safely open apps on your Mac](https://support.apple.com/en-us/102445).

### Allow the local network

macOS 15 and later protect the devices on your network, so Vicinity needs one permission:

1. Open **Vicinity**. macOS asks for the permission when Vicinity starts to measure the connection.
2. Select **Allow**.

| Permission | Effect without the permission |
| --- | --- |
| Local network | Vicinity cannot measure your router and cannot find devices. The page **Wi-Fi** and the measurements of the Internet still work. |
| Location (optional) | Vicinity cannot show the names of Wi-Fi networks, because macOS shows the names only to apps that can use your location. Vicinity asks for the permission only after you select **Allow…** on the page **Wi-Fi**. |

The user guide explains how to [change the permissions](docs/guide.md#change-the-permissions).

### Verify the download

GitHub signs a record of the origin of each build.
Before you open the archive, run the command to make sure that the repository produced your download:

```sh
gh attestation verify Vicinity-arm64.zip --repo seijikohara/vicinity
```

- **Nightly build:** Use the name of the nightly archive, `Vicinity-nightly-arm64.zip`.
- **Error:** If the command reports an error, delete the archive, and download the archive again.

## First steps

The measurements start when you open the app.

| Goal | Action |
| --- | --- |
| Find the cause of a slow connection | Press <kbd>⌘1</kbd>, and read the first finding. |
| See the values of one part | Click the part, such as **Router**. |
| Measure the speed of your connection | Press <kbd>⌘1</kbd>, and click **Measure the speed** below the findings. |
| Send the results to your provider | Click **Copy report**, and paste the text into a message. |
| Find the devices on your network | Press <kbd>⌘2</kbd>, and click **Scan**. |
| Name a device | Click the device, and change the name in the details. |
| See which services a device offers | Click the device, and click **Check ports**. For the products and the versions, click **Identify services**. |
| Find a less busy Wi-Fi channel | Press <kbd>⌘3</kbd>, and read the advice below the chart. |
| See the addresses and the traffic of your Mac | Press <kbd>⌘4</kbd>, and read the interface with the label **Main connection**. |
| Find a command | Press <kbd>⌘K</kbd>. |

> [!IMPORTANT]
> Scan only a network that you own or administer.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/devices-dark.png">
  <img src="docs/images/devices-light.png" alt="The page Devices with 16 devices. Two devices have the label “New”, and one of them has the state “No answer”. The details show a speaker with its addresses, model, and services.">
</picture>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/interfaces-dark.png">
  <img src="docs/images/interfaces-light.png" alt="The page Interfaces with four interfaces in use. The interface Wi-Fi (en0) has the label “Main connection” and shows its addresses, router, name servers, link speed, and transferred data.">
</picture>

The [user guide](docs/guide.md) explains all pages, the settings, and all keyboard shortcuts.

## Privacy

Vicinity sends no measurements, no names, and no records to anyone. The app contacts only the destinations in the table:

| Destination | Time | Content |
| --- | --- | --- |
| Your router | Every second | An echo request (ping) |
| `1.1.1.1`, `8.8.8.8`, and their IPv6 addresses | Every second | An echo request. You can change the list of the servers in the settings. |
| The name servers of your Mac | Every 2 seconds | A question for the address of `apple.com` |
| `captive.apple.com` | Every 30 seconds, or every 5 seconds without a connection | An unencrypted request for a web page, which finds sign-in pages |
| Servers of Apple for speed tests | Only after you click **Measure the speed** | As much data as your connection permits for up to 30 seconds |
| The devices on your network | Only during a scan | Short messages to at most 1,022 addresses and to all devices of your own network, also over IPv6. Requests for the descriptions of the devices |
| One device that you select | Only after you click **Check ports** | An echo request, and connections without data to the ports that you select |
| The open ports of the device | Only after you click **Identify services** | A request for the start page to each port whose service does not speak first, except for printing ports. A second connection if a port requires encryption, or if a port that is known for encryption has none |
| The device | Only after you click **Wake** | A wake message |

- **Stop the regular requests:** Click **Pause**, or close the window.
- **Stop the requests to `captive.apple.com`:** Turn off **Look for a sign-in page** in the settings.
- **Details:** The user guide lists the [content of each request](docs/guide.md#what-vicinity-sends), also with a VPN.
- **Records:** Vicinity stores the records of your devices in `~/Library/Application Support/Vicinity/devices.json`.

## Limits

### Devices

- **Size of a scan:** One scan covers at most a /22 network, which has 1,022 addresses. In a larger network, select one part after the other.
- **Missing devices:** A scan can miss a device that sleeps or that ignores all requests.
- **Devices without an IPv4 address:** Most of the devices appear only if they answer a request to all devices or are in the address table of macOS. The reason is that a network has too many IPv6 addresses to ask each one.
- **Devices that left:** macOS keeps the address of a device for up to 20 minutes. Until then, the list shows the device with the state **No answer**, like a device that sleeps or ignores requests.
- **Estimated values:** The kind of a device is an estimate from its model, names, services, announced types, and manufacturer.
- **Private addresses:** A private hardware address (MAC) does not reveal the manufacturer. A device can change the address and then appears as a new device.
- **Ports of a device with a firewall:** A device can ignore connections. Vicinity shows only the ports that accept a connection, and does not check UDP ports.
- **Company networks:** Some companies forbid scans. Ask the administrator before you scan the network of a company.

### Wi-Fi

- **Names of Wi-Fi networks:** Without the location permission, macOS hides the names and the BSSIDs. Vicinity then uses the region in System Settings as the country.
- **Other Wi-Fi devices:** Vicinity shows access points, but not the devices that use other Wi-Fi networks.
- **Channel rules:** The list of the permitted channels omits each channel with an uncertain rule. The list can therefore omit a channel that your country permits.
- **Router:** Vicinity does not change your router. Change the channel in the settings of the router.

### Interfaces

- **Transferred data:** macOS starts the counters again when your Mac or the interface starts again. Vicinity does not store the values.
- **Current speed:** The speed is the average between two readings, which are about 2 seconds apart.
- **Link speed:** The value comes from macOS. An interface without a value from macOS, such as a VPN, shows no link speed.

### Speed and scope

- **Servers of the speed test:** The test uses only servers of Apple, because Vicinity runs the test of macOS.
- **Languages:** The app is available only in English.
- **Not included:** Vicinity does not capture packets or search for vulnerabilities.

## Prior art

| Project | Idea |
| --- | --- |
| [iNet Network Scanner](https://inetapp.de/en/inetx.html) | A list of the devices with their services, and a way to open or wake them |
| [Fing](https://www.fing.com) | Devices that the app recognizes, and a mark for new devices |
| [WiFi Explorer](https://www.intuitibits.com/products/wifiexplorer/) | A chart of the Wi-Fi channels with the signal and the width of each network |

Vicinity is an independent project and contains no code from the listed products.

## License

- **Vicinity:** [MIT license](LICENSE)
- **Dependencies:** The app contains the licenses in `Contents/Resources/ThirdPartyLicenses.txt`.
- **Names of the manufacturers:** The names come from the public registries of the [IEEE Registration Authority](https://standards.ieee.org/products-programs/regauth/). The app contains a shortened copy, so Vicinity does not contact the IEEE.
