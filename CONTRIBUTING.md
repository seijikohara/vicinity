# Contribute to Vicinity

The document is for Rust developers who want to change Vicinity.

- **Language:** Vicinity is a native macOS app, written in Rust.
- **User interface:** [GPUI](https://gpui.rs) draws the window on the GPU. [GPUI Kit](https://crates.io/crates/gpui-kit) provides GPUI and the components of the window.
- **Speed test:** The app runs the command `networkQuality` of macOS.
- **Data:** The app keeps the records of the devices in a JSON file, and the settings in the user defaults of macOS.

## Build from source

You need [rustup](https://rustup.rs) and the Xcode Command Line Tools. `rust-toolchain.toml` selects the Rust version.

| Task | Command |
| --- | --- |
| Run the app | `cargo run --release` |
| Build `target/bundle/Vicinity.app` | `script/bundle` |
| Run the tests | `cargo test --workspace` |
| Run the linter | `cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| Format the code | `cargo fmt --all` |
| Render the images of the documentation | `cargo run -p vicinity --example screenshots -- docs/images` |

- **Approval:** A build on your own Mac needs no approval.
- **Missing tools:** If the build fails with `xcrun: error: invalid active developer path`, run `xcode-select --install`.
- **Permission for the local network:** Programs from Terminal reach the local network without a permission. To test the permission, build the app bundle, and open the bundle in the Finder.

[Development](docs/development.md) describes the checks with a real network, the images, and the table of the manufacturers.

## Source code

The workspace has three crates:

| Crate | Content | Rule |
| --- | --- | --- |
| `crates/vicinity_core` | The analysis, and the messages of the network protocols | No `unsafe` code, no use of the network, and no dependency on macOS or GPUI |
| `crates/vicinity_macos` | All calls to macOS, and all access to the network | All `unsafe` code of the workspace, and no dependency on GPUI |
| `crates/vicinity` | The app: window, pages, settings, and the records of the devices | Access to the network only through `engine.rs` |

The app repeats the measurements of the connection every second:

```mermaid
flowchart TD
    monitor["monitor.rs measures the router, the name servers, the provider, and the Internet"]
    statistics["statistics.rs calculates the median, the jitter, and the loss"]
    diagnosis["diagnosis.rs converts the measurements to findings"]
    engine["engine.rs passes the snapshot to the app"]
    page["The page Diagnosis shows the route, the chart, and the findings"]
    monitor --> statistics --> diagnosis --> engine --> page
    page -. "after one second" .-> monitor
```

A scan runs only after a request of the user, or automatically if the user turned on the setting:

```mermaid
flowchart TD
    check["devices.rs compares the current network with the network of the list"]
    same{"Is the network the same?"}
    stop["The app sends nothing, and shows the current network"]
    scan["scan.rs asks the devices and reads the address table of macOS"]
    classification["classification.rs estimates the kind of each device"]
    inventory["inventory.rs merges the result with the known devices"]
    storage["storage.rs writes the records"]
    check --> same
    same -- No --> stop
    same -- Yes --> scan --> classification --> inventory --> storage
```

### Files

| Path | Content |
| --- | --- |
| `crates/vicinity_core/src/diagnosis.rs` | Converts the measurements to findings. The file contains the limits and the texts. |
| `crates/vicinity_core/src/statistics.rs` | Calculates the median, the jitter, and the loss |
| `crates/vicinity_core/src/speed.rs` | Reads and explains the result of a speed test |
| `crates/vicinity_core/src/route.rs` | Finds the first device of the provider |
| `crates/vicinity_core/src/classification.rs` | Estimates the kind of a device, and lists the reasons |
| `crates/vicinity_core/src/inventory.rs` | Merges a scan with the known devices, and finds new and absent devices |
| `crates/vicinity_core/src/interfaces.rs` | Calculates the speed of each network interface, and explains its problems |
| `crates/vicinity_core/src/conflict.rs` | Finds two devices with the same address |
| `crates/vicinity_core/src/channel_analysis.rs` | Calculates the use of the Wi-Fi channels, and recommends one channel |
| `crates/vicinity_core/src/channel.rs` | Lists the channels and the rules of the countries |
| `crates/vicinity_core/src/ports.rs` | Lists the ports with their usual services, and reads the ports of the user |
| `crates/vicinity_core/src/port_pace.rs` | Limits the number of connections of a port check |
| `crates/vicinity_core/src/identification.rs` | Recognizes the product behind an open port |
| `crates/vicinity_core/src/text.rs` | Shortens the texts of other devices, and removes hidden characters |
| `crates/vicinity_core/src/protocol` | Reads and writes DNS, HTTP, ICMP, mDNS, NetBIOS, SSDP, wake, and WS-Discovery messages |
| `crates/vicinity_macos/src/monitor.rs` | Runs the measurements of the connection |
| `crates/vicinity_macos/src/speed.rs` | Runs the speed test of macOS, and ends the test on demand |
| `crates/vicinity_macos/src/scan.rs` | Runs a scan of the local network |
| `crates/vicinity_macos/src/scan/ws_discovery.rs` | Finds Windows computers, printers, and scanners during a scan |
| `crates/vicinity_macos/src/ports.rs` | Checks the ports of one device |
| `crates/vicinity_macos/src/identify.rs` | Asks the open ports of one device for their services |
| `crates/vicinity_macos/src/wifi.rs` | Reads the Wi-Fi connection and the networks nearby |
| `crates/vicinity_macos/src/interfaces.rs` | Reads the network interfaces with their addresses and counters |
| `crates/vicinity/src/engine.rs` | Separates the app from the network, so that the tests can replace the network |
| `crates/vicinity/src/model` | Holds the state of the pages, and writes the records |
| `crates/vicinity/src/actions.rs` | Lists the commands, the keys, and the menus |
| `crates/vicinity/src/theme.rs` | Defines the text sizes, and the colors for the states of a connection |
| `crates/vicinity/src/ui` | Draws the window |
| `crates/vicinity/src/ui/elements.rs` | Combines components of GPUI Kit for several pages, and contains the small elements without a component |
| `crates/vicinity/src/ui/table.rs` | Contains the shared parts of the two lists, which use the data table of GPUI Kit |
| `crates/vicinity/src/ui/repeats.rs` | Keeps the text of the fields while a key repeats |
| `script/bundle` | Creates and signs the app bundle |
| `script/third-party-licenses` | Collects the licenses of the dependencies for the app bundle |
| `script/vendor-table` | Builds the table of the manufacturers from the registries of the IEEE |
| `.github/workflows/ci.yml` | Checks each pull request and each commit on `develop` |
| `.github/workflows/build.yml` | Tests a commit, and builds the app bundle for `nightly.yml` and `release.yml` |
| `.github/workflows/nightly.yml` | Replaces the nightly build |
| `.github/workflows/release.yml` | Publishes a release |

### Rules for a change

#### Network and privacy

- **No network in the core:** `vicinity_core` receives measurements and bytes as values, so the tests of the crate need no network.
- **No contact with other devices in a test:** The tests send messages only to the test Mac. Mark a test that needs a real network with `#[ignore]`.
- **IPv4 addresses in a scan:** Never contact an IPv4 address outside the selected range.
- **IPv6 addresses in a scan:** Contact only two groups: devices that answered a request to all devices, and devices without an IPv4 address in the address table of macOS.
- **Number of messages in a scan:** Keep the limits for the number of messages.
- **No data in a port check:** **Check ports** sends no data. Only **Identify services** sends requests, and only after a click.
- **Harmless requests only:** Never send another request than `GET /`, a password, or a text to a printing port (9100 to 9107).
- **The current network only:** The measurements can be paused while the network changes. Compare the network again directly before an operation sends messages.
- **No address in the report:** The user can publish the copied report. `diagnose_without_addresses` in `diagnosis.rs` creates the texts of the report.
- **No destination without documentation:** If the app contacts another server, add the server to the README and to the [user guide](docs/guide.md#what-vicinity-sends).
- **Invented names in tests and images:** Never add real addresses, network names, or device names to the repository.

#### Code and texts

- **A next step in each finding and error:** Describe the cause in plain words, and tell the user what to do.
- **The same Bonjour services in two places:** `NSBonjourServices` in `resources/Info.plist` lists the services of `COMMON_SERVICES` in `mdns.rs`. Change both lists.
- **An autorelease pool for each call to a framework:** The thread of the monitor never ends, so macOS does not free the objects of the calls. Use `autoreleasepool`.
- **A reason for each `unsafe` block:** Describe in a `SAFETY` comment why the call is correct.

## Components and dependencies

- **Components:** Build the window with the components of [GPUI Kit](https://gpui-kit.com). Create an own element only if GPUI Kit has no component with the function, and describe the reason in a comment.
- **Versions:** Keep each crate at its latest version. The command `cargo update --dry-run --verbose` lists the crates with a newer version.
- **Older versions:** If another crate needs an older version, write the reason above the entry in `Cargo.toml`.
- **Unused crates:** Remove each crate and each feature that the code does not use.

## Sign the app with your own certificate

By default, `script/bundle` creates an ad hoc signature, so macOS cannot recognize two builds as the same app.
Each build can need the permissions again.

A certificate from your own keychain gives your builds the same identity on your own Mac:

1. Open **Keychain Access**, and select **Keychain Access** > **Certificate Assistant** > **Create a Certificate**.
2. Enter a name, such as `Vicinity Development`.
3. Select the identity type **Self Signed Root**.
4. Select the certificate type **Code Signing**.
5. Run the script with the name of the certificate:

   ```sh
   CODESIGN_IDENTITY="Vicinity Development" script/bundle
   ```

> [!CAUTION]
> Never add a certificate or its private key to the repository.

## Branches

| Branch | Content | Effect of each new commit |
| --- | --- | --- |
| `develop` | The latest state. `develop` is the default branch. | A workflow replaces the prerelease `nightly`. |
| `main` | The released state | A workflow publishes a release with a new tag. |

To submit a change:

1. Create a branch from `develop`.
2. Write the commit messages in the format of [Conventional Commits](https://www.conventionalcommits.org).
3. Open a pull request to `develop`.
4. After the check succeeds, merge the pull request with **Squash and merge** or **Rebase and merge**.

## Publish a release

1. Open a pull request from `develop` to `main`:

   ```sh
   gh pr create --base main --head develop --title "Release" --body ""
   ```

2. After the check succeeds, merge the pull request with **Create a merge commit**.

The release workflow then tests the commit, builds the app, and creates the tag and the release.

- **Format of the tag:** `vYYYY.MM.DD-N`, for example `v2026.12.28-1`
- **Date:** The date in Japan at the start of the workflow
- **Number:** `N` counts the releases of the date and starts at 1.

| Situation | Action |
| --- | --- |
| You want to build the same commit again. | Run `gh workflow run release.yml --ref main`. The release gets the next number. |
| You want to update the cask before the daily update of the [Homebrew tap](https://github.com/seijikohara/homebrew-tap). | Run `gh workflow run update.yml --repo seijikohara/homebrew-tap`. |
| The release workflow fails. | Correct the cause, and run the workflow again. A failed workflow publishes no release. |
| The nightly workflow fails. | Correct the cause, and run the workflow again. The previous nightly build stays available. |

## Protected branches and tags

[Rulesets](https://github.com/seijikohara/vicinity/rules) protect the branches and the release tags.
The rules apply to everyone, including administrators.

| Ruleset | Target | Rules |
| --- | --- | --- |
| `develop` | `develop` | No deletion and no force push. A change needs a pull request, a successful check, and a linear history. |
| `main` | `main` | No deletion and no force push. A change needs a pull request, a successful check, and a merge commit. |
| `release tags` | `v*` | Nobody can move or delete a tag. |

The tag `nightly` has no protection, because each nightly build moves the tag.

## Write the documents

The [document standard](https://github.com/seijikohara/homebrew-tap/blob/main/docs/document-standard.md) applies to all apps of the Homebrew tap.
The most important rules:

- **Sentences:** Write one fact in each sentence, in the active voice, with at most 25 words.
- **Nouns:** Repeat the noun instead of a demonstrative such as `this` or `those`.
- **Facts:** State measured values and conditions. Do not state an opinion or a guess.
- **Form:** Prefer a list or a table to a long explanation.
- **README:** Describe what the app does for its user. Technical elements belong in `CONTRIBUTING.md`.
