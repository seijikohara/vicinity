# Development

The document is for Rust developers and adds details to [Contribute to Vicinity](../CONTRIBUTING.md).
The contributing guide describes the crates, the rules, and the releases.

## Run the checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

- **Messages:** The tests send messages only to the test Mac. Servers on the loopback interface replace the other devices.
- **Invented network:** The tests and the images of the app use the network in `crates/vicinity/examples/screenshots/demo`. The invented network reads no data of the Mac and contacts no other device.

## Render the images

The example `screenshots` draws the images without a visible window:

| Goal | Command |
| --- | --- |
| Draw the images of the documentation | `cargo run -p vicinity --example screenshots -- docs/images` |
| Draw all states of the pages into another folder | `cargo run -p vicinity --example screenshots -- target/screenshots --all` |
| Draw only the images whose names contain a word | Add the word after the folder, such as `wifi`. |

## Check a real network

> [!WARNING]
> The commands contact real devices. Run the commands only in a network that you own.

| Command | Contacts |
| --- | --- |
| `cargo test -p vicinity_macos -- --ignored` | The router and `1.1.1.1` |
| `cargo run -p vicinity_macos --example diagnose -- --echo-only` | The router, the DNS servers, `1.1.1.1`, and `8.8.8.8` |
| `cargo run -p vicinity_macos --example diagnose` | The same devices, the IPv6 addresses of the same servers, and `captive.apple.com` |

- **Output:** The output of `diagnose` contains no names and no addresses.
- **Permission:** Programs from Terminal reach the local network without a permission. To check the behavior without the permission, start the app from the Finder.
- **Stealth mode:** If the stealth mode of the firewall is on, the Mac does not answer its own echo requests. The tests consider the stealth mode.

## Update the table of the manufacturers

`crates/vicinity_core/data/vendors.bin` contains the names of the companies that own the prefixes of hardware addresses.
The names come from the public registries of the IEEE.

1. Download the three registries into an empty folder:

   ```sh
   folder="$(mktemp -d)"
   curl --fail --output "$folder/oui.csv" https://standards-oui.ieee.org/oui/oui.csv
   curl --fail --output "$folder/mam.csv" https://standards-oui.ieee.org/oui28/mam.csv
   curl --fail --output "$folder/oui36.csv" https://standards-oui.ieee.org/oui36/oui36.csv
   ```

2. Build the table:

   ```sh
   script/vendor-table "$folder"
   ```

3. Run the tests of `vicinity_core`.
4. Commit the table.

- **Server of the IEEE:** The server rejects requests that pretend to come from a web browser.
- **Removed text:** The script removes the addresses of the companies and the legal forms such as "Inc.".
- **Private owners:** The script omits private owners.
- **Layout:** The comment at the start of the script describes the layout of the table.

## Change Info.plist

The app needs the following keys in `resources/Info.plist`:

| Key | Reason |
| --- | --- |
| `NSLocalNetworkUsageDescription` | macOS shows the text when macOS asks for the access to the local network. |
| `NSBonjourServices` | The key lists the Bonjour services that a scan asks for. The list equals `COMMON_SERVICES` in `crates/vicinity_core/src/protocol/mdns.rs`. |
| `NSLocationWhenInUseUsageDescription` | macOS shows the text when macOS asks for the location. The names of Wi-Fi networks need the location permission. |
| `NSLocationUsageDescription` | The key contains the same text. Apple documents the key for apps on macOS. |

- **Forbidden key:** Do not add `LSMultipleInstancesProhibited`. The key prevents two users from running the app at the same time.
- **App Transport Security:** The check for a sign-in page sends an unencrypted request to `captive.apple.com`. `vicinity_macos` sends the request through a socket, so App Transport Security does not apply.

## Collect the licenses of the dependencies

`script/third-party-licenses` collects the license texts for the app bundle.

- **Package without a license file:** The script adds the MIT license or `script/Apache-2.0.txt`.
- **Package with another license:** The script stops with an error if a package needs another text.
