# Development

This document adds details to [Contribute to Vicinity](../CONTRIBUTING.md), which describes the crates, the rules, and the releases.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

The tests send messages only to this Mac. They replace the other devices with servers on the loopback interface.

The tests and the pictures of the app use an invented network, `crates/vicinity/examples/screenshots/demo`. They do not read this Mac or contact other devices.

## Pictures

The following command draws the pictures of the documentation without a visible window:

```sh
cargo run -p vicinity --example screenshots -- docs/images
```

To draw all states of the pages, select another folder:

```sh
cargo run -p vicinity --example screenshots -- target/screenshots --all
```

A name after the folder limits the pictures, such as `wifi`.

## Checks with a real network

The following commands contact real devices. Run them only in a network that you own.

| Command | Contacts |
| --- | --- |
| `cargo test -p vicinity_macos -- --ignored` | The router and 1.1.1.1 |
| `cargo run -p vicinity_macos --example diagnose -- --echo-only` | The router, the DNS servers, 1.1.1.1, and 8.8.8.8 |
| `cargo run -p vicinity_macos --example diagnose` | The same devices, the IPv6 addresses of the same servers, and captive.apple.com |

The output contains no names and no addresses.

macOS lets programs from Terminal reach the local network without a permission. To check the behavior without the permission, start the app from the Finder.

If the stealth mode of the firewall is on, this Mac does not answer its own echo requests. The tests consider this case.

## Table of vendors

`crates/vicinity_core/data/vendors.bin` contains the names of the companies that own the prefixes of hardware addresses. The names come from the public registries of the IEEE. To update the table:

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

3. Run the tests of `vicinity_core`, and commit the table.

The IEEE server rejects requests that pretend to come from a web browser.

The script removes the addresses of the companies and the legal forms such as "Inc.", and omits private owners. The comment at the start of the script describes the layout of the table.

## Info.plist

The app needs the following keys:

| Key | Reason |
| --- | --- |
| `NSLocalNetworkUsageDescription` | macOS shows the text when it asks for the access to the local network. |
| `NSBonjourServices` | The Bonjour services that a scan asks for. The list equals `COMMON_SERVICES` in `crates/vicinity_core/src/protocol/mdns.rs`. |
| `NSLocationWhenInUseUsageDescription` | macOS shows the text when it asks for the location, which the names of Wi-Fi networks require. |
| `NSLocationUsageDescription` | The same text. Apple documents this key for apps on macOS. |

The key `LSMultipleInstancesProhibited` must stay absent, because it prevents two users from running the app at the same time.

The check for a login page sends an unencrypted request to captive.apple.com. `vicinity_macos` sends it through a socket, so App Transport Security does not apply.

## Licenses of the dependencies

`script/third-party-licenses` collects the license texts for the app bundle. Some packages contain no license file. The script then adds the MIT license or `script/Apache-2.0.txt`. It stops with an error if a package needs another text.
