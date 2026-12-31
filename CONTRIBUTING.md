# Contribute to Vicinity

This document is for Rust developers who want to change Vicinity.

## Build from source

You need [rustup](https://rustup.rs) and the Xcode Command Line Tools.
`rust-toolchain.toml` selects the Rust version.

| Task | Command |
| --- | --- |
| Run the app | `cargo run --release` |
| Build `target/bundle/Vicinity.app` | `script/bundle` |
| Run the tests | `cargo test --workspace` |
| Run the linter | `cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| Format the code | `cargo fmt --all` |
| Render the images of the documentation | `cargo run -p vicinity --example screenshots -- docs/images` |

A build on your own Mac needs no approval.
If the build fails with `xcrun: error: invalid active developer path`, run `xcode-select --install`.

macOS lets programs from Terminal reach the local network without a permission.
To test the permission, build the app bundle and open it in the Finder.

[Development](docs/development.md) describes the checks with a real network, the images, and the table of the manufacturers.

## Source code

| Path | Content |
| --- | --- |
| `crates/vicinity_core` | The analysis and the messages of the network protocols. It contains no `unsafe` code, does not use the network, and does not depend on macOS or GPUI. |
| `crates/vicinity_macos` | All calls to macOS and all access to the network. All `unsafe` code is in this crate. It does not depend on GPUI. |
| `crates/vicinity` | The app: window, pages, settings, and the records of the devices |
| `script/bundle` | Creates and signs the app bundle |
| `script/third-party-licenses` | Collects the licenses of the dependencies for the app bundle |
| `script/vendor-table` | Builds the table of the manufacturers from the registries of the IEEE |
| `.github/workflows/ci.yml` | Checks each pull request and each commit on `develop` |
| `.github/workflows/build.yml` | Tests a commit and builds the app bundle for the next two workflows |
| `.github/workflows/nightly.yml` | Replaces the nightly build |
| `.github/workflows/release.yml` | Publishes a release |

These modules contain the most important decisions:

| Module | Content |
| --- | --- |
| `vicinity_core/src/diagnosis.rs` | Converts the measurements to findings. It contains the limits and the texts. |
| `vicinity_core/src/statistics.rs` | Calculates the median, the jitter, and the loss |
| `vicinity_core/src/speed.rs` | Reads and explains the result of a speed test |
| `vicinity_core/src/route.rs` | Finds the first device of the provider |
| `vicinity_core/src/classification.rs` | Estimates the kind of a device and lists the reasons |
| `vicinity_core/src/inventory.rs` | Merges a scan with the known devices, and finds new and absent devices |
| `vicinity_core/src/conflict.rs` | Finds two devices with the same address |
| `vicinity_core/src/channel_analysis.rs` | Calculates the use of the Wi-Fi channels and recommends one |
| `vicinity_core/src/channel.rs` | Lists the channels and the rules of the countries |
| `vicinity_core/src/protocol` | Reads and writes DNS, HTTP, ICMP, mDNS, NetBIOS, SSDP, and wake messages |
| `vicinity_macos/src/monitor.rs` | Runs the measurements of the connection |
| `vicinity_macos/src/speed.rs` | Runs the speed test of macOS and ends it on demand |
| `vicinity_macos/src/scan.rs` | Runs a scan of the local network |
| `vicinity_macos/src/wifi.rs` | Reads the Wi-Fi connection and the networks nearby |
| `vicinity/src/engine.rs` | Separates the app from the network, so the tests can replace the network |
| `vicinity/src/model` | Holds the state of the pages and writes the records |
| `vicinity/src/ui` | Draws the window |

### Rules for a change

- **No network in the core:** `vicinity_core` receives measurements and bytes as values. Its tests thus need no network.
- **No contact with other devices in a test:** The tests send messages only to the test Mac. Mark a test that needs a real network with `#[ignore]`.
- **A scan stays in the local network:** Never contact an IPv4 address outside the selected range. Over IPv6, contact only devices that answered the request to all devices, and devices without an IPv4 address in the address table of macOS. Keep the limits for the number of messages.
- **The current network only:** The measurements can be paused while the network changes. Compare the network again directly before an operation sends messages.
- **No address in the report:** The user can publish the copied report. `diagnose_without_addresses` in `diagnosis.rs` creates its texts.
- **No new destination without documentation:** If the app contacts a new server, add it to the README and to the [user guide](docs/guide.md#what-vicinity-sends).
- **A next step in each finding and error:** Describe the cause in plain words, and tell the user what to do.
- **The same Bonjour services in two places:** `NSBonjourServices` in `resources/Info.plist` lists the services of `COMMON_SERVICES` in `mdns.rs`. Change both.
- **Invented names in tests and images:** Never add real addresses, network names, or device names to the repository.
- **An autorelease pool for each call to a framework:** The thread of the monitor never ends, so macOS does not free the objects of its calls. Use `autoreleasepool`.
- **A reason for each `unsafe` block:** Describe in a `SAFETY` comment why the call is correct.

## Sign the app with your own certificate

By default, `script/bundle` creates an ad hoc signature.
macOS cannot recognize two builds with an ad hoc signature as the same app, so each build can need the permissions again.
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
