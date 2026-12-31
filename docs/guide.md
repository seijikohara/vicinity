# Use Vicinity

This guide is for people who installed Vicinity.
For the installation, read the [README](../README.md#install).

- [Find the cause of a bad connection](#find-the-cause-of-a-bad-connection)
- [Find the devices on your network](#find-the-devices-on-your-network)
- [Choose a Wi-Fi channel](#choose-a-wi-fi-channel)
- [Change the settings](#change-the-settings)
- [Change the permissions](#change-the-permissions)
- [What Vicinity sends](#what-vicinity-sends)
- [What Vicinity stores](#what-vicinity-stores)
- [Solve a problem](#solve-a-problem)
- [Keyboard shortcuts](#keyboard-shortcuts)

The window has three pages: **Diagnosis**, **Devices**, and **Wi-Fi**.
The bottom of the sidebar shows your network, the address of your Mac, and the state of a VPN.

Vicinity measures the connection only while its window is open.
If you close the window, the app quits.

## Find the cause of a bad connection

The page **Diagnosis** measures your connection every second.
The first results need a few seconds.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/diagnosis-problem-dark.png">
  <img src="images/diagnosis-problem-light.png" alt="The page Diagnosis with a problem at the provider">
</picture>

### Read the route

The route shows each part between your Mac and the Internet:

| Part | Measurement |
| --- | --- |
| **Signal** | The strength of the Wi-Fi signal. Absent with a cable. |
| **Access point** | The speed that your Mac uses to send to the access point. Absent with a cable. |
| **Router** | The time until your router answers |
| **Name lookup** | The time until a name server (DNS) finds the address of a website |
| **Provider** | The time until the first device of your Internet provider answers |
| **Internet** | The time until a server on the Internet answers |

Each part has a state:

| State | Meaning |
| --- | --- |
| **Good** | The part works well. |
| **Needs attention** | The part works, but it is slow or loses data. |
| **Problem** | The part is the cause of a failure. |
| **Affected** | The part fails because of another part. |
| **No result** | Vicinity has no measurement of the part. |

Gaps in the line between two parts show the share of the lost requests.

Click a part to see a chart of the last 5 minutes.
The shaded area shows the usual range. Red marks show requests without an answer.
Point to the chart to read the time and the value.

### Read the findings

The list **Findings** starts with the most important problem.
Click a finding to see the explanation, the measured values, and the list **What you can do**.

Vicinity uses the measurements of the last minute for the findings.
A finding thus disappears within about one minute after you solve the problem.
The finding about two devices with the same address needs about five minutes.

| Finding | Usual cause | First step |
| --- | --- | --- |
| This Mac is not connected to a network | Wi-Fi is off, or a cable is loose | Turn on Wi-Fi, and choose your network |
| Vicinity has no permission to reach your network | macOS blocks the app | [Change the permission](#change-the-permissions) |
| This network waits for you to sign in | A hotel, café, or airport needs a sign-in | Open a web browser, and sign in |
| The Wi-Fi signal is weak | The distance to the access point | Move closer to the access point |
| Other radio sources disturb your Wi-Fi | Microwave ovens, Bluetooth, or USB 3 devices | Use the 5 GHz or 6 GHz band |
| The access point sends slowly in spite of a good signal | A busy channel or a busy access point | Turn Wi-Fi off and on again |
| Your router does not answer | The router is frozen or disconnected | Restart the router |
| Data gets lost on the way to your router | A busy channel or a defective cable | [Choose another channel](#choose-a-wi-fi-channel), or replace the cable |
| Your router answers slowly | A large upload or download | Pause uploads, downloads, and backups |
| Names of websites are not found | No name server answers | Restart the router |
| A name server does not answer | One of several name servers is off | Remove this server in the network settings |
| Your name servers answer slowly | A slow name server | Add a faster server in the network settings |
| Your Internet provider is not reachable | An outage, or a modem without a connection | Look at the lights of the modem |
| Data gets lost between your router and the provider | The line, the modem, or the provider | Restart the modem |
| The Internet is not reachable behind your provider | An outage at the provider | Wait for a few minutes |
| Data gets lost on the Internet | A busy line, or the provider | Pause large uploads and downloads |
| The Internet answers slowly | A busy line | Pause uploads, downloads, and backups |
| IPv6 does not work | The router or the provider | Restart the router |
| Your VPN interrupts the connection | The VPN | Disconnect the VPN, and connect it again |
| Your VPN slows down the connection | A distant location of the VPN | Choose a closer location |
| A VPN carries your traffic | The VPN is on. This is only a notice. | None |
| Two devices use the same address | A manually entered address | Reconnect, or set the other device to DHCP |

### See each server

The table **Measured servers** lists every server that Vicinity measures:

| Column | Content |
| --- | --- |
| **Time** | The usual time until the answer (median) |
| **Highest** | The longest time |
| **Jitter** | The change between two answers. A high value disturbs calls and games. |
| **Lost** | The share of the requests without an answer |

If a part has several servers, the route shows the best one.
One silent server thus does not cause a false alarm.

### Measure the speed

The section **Speed** measures how much data your connection transfers.
Vicinity never starts the test by itself.

> [!IMPORTANT]
> The test connects to servers of Apple, and it transfers a large amount of data.
> At 100 Mbit/s, it uses up to 375 MB in each direction. A faster connection uses more.
> Do not run the test on a connection with a data limit, such as a personal hotspot.

1. Read the notice in the section **Speed**.
2. Click **Measure the speed**. The test needs up to 30 seconds.
3. Read the result:

| Value | Meaning |
| --- | --- |
| **Download** | The speed from the Internet to your Mac |
| **Upload** | The speed from your Mac to the Internet |
| **Responsiveness** | The number of answers per minute (RPM) while the connection is busy. A low value disturbs calls and games. |
| **Idle latency** | The time until an answer without other traffic |
| **Under load** | The time until an answer while the connection is busy |

The text next to the values explains the result. It also names a part of the connection that limits the speed.

To stop the test, click **Stop**. The test also ends if you close the window or change the network, even while the measurements are paused.

The test makes all answers slower, so the route and the findings can show a problem during the test.
The chart marks the time of the test in gray.
Two minutes after the test, the values describe your usual connection again.

Vicinity uses the command `networkQuality` of macOS for the test.

### Pause, restart, and share the measurements

| Goal | Action |
| --- | --- |
| Pause or resume the measurements | Click **Pause** or **Resume**, or press <kbd>⇧⌘P</kbd> |
| Restart the measurements from the beginning | Press <kbd>⌘R</kbd> |
| Copy the results as text | Click **Copy report**, or press <kbd>⇧⌘C</kbd> |

Vicinity also restarts the measurements after your Mac sleeps or changes the network.
The charts keep the earlier results after a pause, but not after a change of the network.

You can send the report to your provider or publish it.
It contains the measurements, the findings, the result of the speed test, and the version of Vicinity.
It contains neither the name of your Wi-Fi network nor an address.
The report writes **Server 1** instead of the address of a name server.

## Find the devices on your network

Open the page **Devices**, and click **Scan**.
Scan only a network that you own or administer. Some companies forbid scans.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/devices-dark.png">
  <img src="images/devices-light.png" alt="The page Devices with the details of a device">
</picture>

A scan usually covers your entire network.
One scan covers at most 1,022 addresses (a /22 network).
In a larger network, click the range in the toolbar, and select the part to scan.

A network has too many IPv6 addresses to ask each one.
Vicinity thus sends one request to all devices over IPv6, and reads the address table of macOS.
If the table contains a device without an IPv4 address, Vicinity also sends a request to the device.
It combines the IPv4 and IPv6 addresses with the same hardware address (MAC) to one device.
A device without an IPv4 address appears in the list with its IPv6 address.

To stop a scan, press <kbd>⌘.</kbd>.

### Read the list

| Label | Meaning |
| --- | --- |
| **New** | Vicinity found the device for the first time after the first complete scan of this network. |
| **Shared address** | Two devices use the same address. |
| **This Mac** | The device is your Mac. |
| **Here now** | The device answered a scan in the last 15 minutes. |
| **No answer** | A scan asked the device in the last 15 minutes, but got no answer. Only the address table of macOS contains the device. |
| **No answer yet** | Only the address table of macOS contains the device. The running scan still waits for an answer, or no scan asked the device. |
| **Seen … ago** | The latest answer or question is older, or a later scan did not find a device with the state **No answer**. |

The state **No answer** has several possible causes:

- The device left the network or is off. macOS keeps its address for up to 20 minutes.
- The device sleeps. Phones and tablets often sleep while nobody uses them.
- The device ignores the requests, for example because of its firewall.

A canceled scan, or a scan of another part of the network, does not ask each device.
Without a question and an answer, the state and the time of a device do not change.

After the first complete scan of a network, Vicinity treats all its devices as known.
Each later device gets the label **New** until you mark it as known.
If you stop the first scan, the next complete scan counts as the first one.
In a network with several parts, each part has its own first scan.

A device is gone after three complete scans did not find it.
Stopped scans and scans of one part of the network do not count.

| Goal | Action |
| --- | --- |
| Show only new, present, or gone devices | Select **New**, **Here now**, or **Gone** in the toolbar |
| Search for a device | Press <kbd>⌘F</kbd>, and enter a name, kind, manufacturer, or address |
| Sort the list | Select an order next to **Sort by** |
| Mark all new devices as known | Click **Mark all as known** |
| Copy the address of the selected device | Press <kbd>⌘C</kbd> |
| Export the devices of this network | Press <kbd>⇧⌘E</kbd> |

The exported CSV file contains the names, addresses, and notes of your devices.

### See and change the details

Click a device to see its details:

| Section or control | Content |
| --- | --- |
| Name | Enter your own name. Clear the field to restore the detected name. |
| Kind | Select the correct kind if the estimate is wrong. **Automatic** restores the estimate. |
| **Notes** | Your own text |
| **Check ports** | Tries 100 common ports of this device, and lists the open ones. The device must still have the same address. |
| **Wake** | Sends a wake message to a sleeping device |
| **Mark as known** | Removes the label **New** |
| **Forget…** | Deletes the record of the device. A later scan can find it again as a new device. |
| **Addresses** | All IP addresses and the hardware address (MAC) |
| **Device** | Manufacturer, model, host name, and response time |
| **Announced services** | The services that the device offers to the network |
| **How Vicinity knows** | The methods that found the device, and the reasons for its kind |
| **History** | The first and last scan with the device, and its last 20 changes |

For some open ports, Vicinity shows a button:
**Open in Browser**, **Connect with SSH**, **Show Files in Finder**, or **Share Screen**.

Vicinity does not store the model and the services. Scan the network again to see them after a restart.

### Understand private addresses

Phones, tablets, and computers can use a private hardware address.
Such an address does not reveal the manufacturer, and it can change.
Vicinity then shows the device as new.
If the device resembles a known one, the details name that device.

### Wake a device

**Wake** works only if the settings of the device permit it.
Vicinity must know the hardware address, and the device must be on the same network.
The device needs about a minute to start.

## Choose a Wi-Fi channel

The page **Wi-Fi** shows your connection and the access points nearby.
It searches when you open it, and then every 30 seconds while it is visible.
Your connection can be slower during a search.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/wifi-dark.png">
  <img src="images/wifi-light.png" alt="The page Wi-Fi with the channels of the 5 GHz band and the networks nearby">
</picture>

### Read the quality of the signal

| Quality | Signal |
| --- | --- |
| **Excellent** | -55 dBm or stronger |
| **Good** | -56 to -67 dBm |
| **Fair** | -68 to -78 dBm |
| **Poor** | Weaker than -78 dBm |

### Change the channel

1. Select the band of your network: **2.4 GHz**, **5 GHz**, or **6 GHz**.
2. Read the advice below the chart. It names the least busy channel for the width of your network.
3. Open the settings of your router, and select this channel. Vicinity does not change the router.

The chart shows each network as a shape. The width of the shape is the width of its channel, and the height is its signal.
The colors below the chart show the use by other networks: **Free**, **Lightly used**, **Busy**, or **Crowded**.

Radar uses some channels of the 5 GHz band.
An access point must leave such a channel when it detects radar. The advice mentions this case.

### Read the list of the networks

- Click a column to sort by it. Click it again to reverse the order.
- Select a network to emphasize it in the chart.
- **Hidden network** means that the access point does not send its name.
- **Hidden by macOS** means that Vicinity cannot use your location. [Change the permission](#change-the-permissions) to see the names.

A warning appears if your own network has no password or uses WEP or WPA.
Select WPA2 or WPA3 in the settings of your router.

## Change the settings

Press <kbd>⌘,</kbd> to open the settings:

| Setting | Default | Effect |
| --- | --- | --- |
| **Servers on the Internet** | `1.1.1.1`, `8.8.8.8`, `2606:4700:4700::1111`, `2001:4860:4860::8888` | The servers for the measurements of the Internet. Separate them with commas or spaces. Enter at least one IPv4 address. |
| **Look for a sign-in page** | On | Requests a small page from `captive.apple.com` to detect a network that waits for a sign-in |
| **Speed of a scan** | **Normal** | **Gentle** sends at most 50 messages per second instead of 200. Use it if your router stops during a scan. |
| **Scan known networks automatically** | Off | Starts a scan when you open the page **Devices** in a network that you scanned before. It scans once after each start of the app. |
| **Text size** | 16 | Changes the size of the text in the window, from 12 to 22 |
| **Records of devices** | None | **Delete all records…** removes all devices, names, and notes of all networks. You cannot undo it. |

To restore the servers, click **Use the defaults**.

## Change the permissions

| Permission | Purpose | Without the permission |
| --- | --- | --- |
| **Local Network** | Vicinity sends messages to your router and to the devices on your network. | The measurement of the router, the scan, **Check ports**, and **Wake** do not work. The page **Wi-Fi** and the measurements of the Internet work. |
| **Location Services** | macOS shows the names of Wi-Fi networks only to apps that can use your location. | The names and the BSSIDs are absent. The channels, the signals, and the advice work. |

Vicinity does not read your position. It uses the second permission only to get the names of the networks.

To change a permission later:

1. Open **System Settings**, and select **Privacy & Security**.
2. Select **Local Network** or **Location Services**.
3. Turn **Vicinity** on or off.

macOS 14 has no permission for the local network, so Vicinity works there without this step.

After an update, macOS can ignore the permission for the local network, although the switch is on.
The reason is the missing certificate from Apple. Turn the switch off and on again.

## What Vicinity sends

Vicinity has no account, no telemetry, and no search for updates.

### During the measurements

| Destination | Interval | Content |
| --- | --- | --- |
| Your router | 1 second | An echo request (ping) |
| The servers in the setting **Servers on the Internet** | 1 second | An echo request |
| The first device of your provider | 1 second | An echo request to the first IPv4 server that expires at this device |
| The devices between your Mac and the provider | 5 minutes, or 30 seconds until Vicinity finds the provider | Up to 6 echo requests that find the first device of the provider |
| The name servers of your Mac | 2 seconds | A question for the address of `apple.com` |
| `captive.apple.com` | 30 seconds, or 5 seconds without a connection | An unencrypted request (HTTP) for a small page |

If a VPN carries all traffic, Vicinity also sends an echo request to the first server outside the VPN every second.
It compares both ways to find out whether the VPN causes a problem.
The server then sees the address of your own connection.

Vicinity measures the IPv6 servers only if your network offers IPv6.

- **Pause** stops all these requests.
- The setting **Look for a sign-in page** stops only the requests to `captive.apple.com`.

### During a speed test

After you click **Measure the speed**, macOS connects to servers of Apple.
It downloads and uploads as much data as your connection permits for up to 30 seconds.
Apple sees the address of your connection. **Pause** does not stop the test, but **Stop** does.

### During a scan

A scan contacts only the addresses of your own network.
It uses these methods:

| Destination | Content |
| --- | --- |
| Each address in the range that the toolbar shows | An echo request, at most two times |
| All devices on your network | Questions for services with Bonjour and UPnP |
| All devices on your network that use IPv6 | An echo request to the address `ff02::1`, two times |
| Each device that answers over IPv6 | An echo request |
| Each device without an IPv4 address in the address table of macOS | An echo request over IPv6, at most two times |
| Each device in the range that Vicinity found | A question for its NetBIOS name |
| Each device in the range that offers a UPnP description | A request for the description |
| A name server inside your network | Questions for the host names of the devices |

Vicinity does not send the addresses of your devices to a name server outside your network.

### Check ports and wake

**Check ports** opens a connection to 100 common ports of the selected device. It sends no data, and it does not try passwords.
Your router can give the address of a device to another device.
Vicinity thus first compares the hardware address (MAC) in the address table of macOS.
If the table does not contain the device, Vicinity sends one echo request to its address.
It opens no connection if another device answers.

**Wake** sends three messages to all devices on your network. Only the selected device reacts to them.

Before a scan, **Check ports**, or **Wake**, Vicinity makes sure that your Mac is still in the network of the list.
Before a speed test, Vicinity makes sure that your Mac is still in the network of the measurements.

## What Vicinity stores

| Content | Location |
| --- | --- |
| The devices of each network with names, notes, addresses, and history, and the names of these networks | `~/Library/Application Support/Vicinity/devices.json` |
| The settings and the position of the window | `~/Library/Preferences/io.github.seijikohara.vicinity.plist` |

Vicinity does not store the measurements of the connection. They disappear when you quit the app.

The history contains at most 1,000 events for each network.

## Solve a problem

| Problem or message | Solution |
| --- | --- |
| **macOS does not let Vicinity reach the devices on your network** | [Turn on the permission](#change-the-permissions) for the local network. If it is on, turn it off and on again. |
| **This Mac is not connected to a network** | Turn on Wi-Fi, or connect a cable. |
| **The measurements did not start** | Read the reason below the message, and click **Try again**. |
| **The speed test failed** | Read the reason below the message. Make sure that your Mac reaches the Internet, and try again. |
| **The connection of this Mac changed …** below **Speed** | If the measurements are paused, click **Resume**. Then measure the speed again. |
| The part **Provider** has no result | Some providers do not answer such requests. The other parts still work. |
| A scan does not find a device | Wake the device, and scan again. Some devices ignore all requests. A guest network can also hide devices from each other. |
| A device is in the list, but it is off | macOS keeps its address for up to 20 minutes. Scan again to see the state **No answer**. |
| A device has the state **No answer**, but it is on | The device sleeps or ignores the requests. Wake the device, and scan again. |
| A known device appears as new | It uses a new private address. Turn off the private address for your network in the settings of the device. |
| The kind of a device is wrong | Select the correct kind in the details. |
| **The address is not part of your network** | The device belongs to another network. Select a device from the current list. |
| **The connection of this Mac changed** | Vicinity sent nothing, because the list showed another network. Look at the current list, and try again. |
| **Another device uses the address of this device now** | Scan the network again, and select the device in the new list. |
| **The device does not answer** | Make sure that the device is on, and scan the network again. |
| **Vicinity cannot wake …** | Read the reason below the message. Scan the network, and try again. |
| **There are no devices to export** | Scan the network first. |
| **Vicinity cannot write …** | Select another folder for the CSV file. |
| **The change is not saved** | Make sure that your disk has free space and that you can write to `~/Library/Application Support/Vicinity`. |
| **The file with your devices is damaged** | Vicinity starts with an empty list. The message names the copy of the damaged file. |
| **The file with your devices is not readable** | Correct the permissions of `~/Library/Application Support/Vicinity`, and start Vicinity again. Until then, it does not save changes. |
| **This Mac has no Wi-Fi** | The page **Wi-Fi** needs a Wi-Fi interface. The other pages work with a cable. |
| **Wi-Fi is off** | Turn on Wi-Fi in Control Center. |
| **The search for Wi-Fi networks failed** | Wait for a few seconds, and click **Scan**. |
| The names of the Wi-Fi networks are absent | [Turn on the permission](#change-the-permissions) for the location. |
| **… is not an IP address** | Correct the entry in **Servers on the Internet**. Enter addresses, not names. |
| **Enter at least one IPv4 address** | Add an address such as `1.1.1.1`. |
| **macOS reported an error** | Try again. If the message stays, [report it](https://github.com/seijikohara/vicinity/issues) with its text. |

## Keyboard shortcuts

| Action | Shortcut |
| --- | --- |
| Show **Diagnosis**, **Devices**, or **Wi-Fi** | <kbd>⌘1</kbd>, <kbd>⌘2</kbd>, <kbd>⌘3</kbd> |
| Scan or measure again | <kbd>⌘R</kbd> |
| Stop a scan of the devices | <kbd>⌘.</kbd> |
| Search on the pages **Devices** and **Wi-Fi** | <kbd>⌘F</kbd> |
| Find a command | <kbd>⌘K</kbd> |
| Pause or resume the measurements | <kbd>⇧⌘P</kbd> |
| Copy the report | <kbd>⇧⌘C</kbd> |
| Export the devices as CSV | <kbd>⇧⌘E</kbd> |
| Open the settings | <kbd>⌘,</kbd> |
| Show or hide the sidebar | <kbd>⌥⌘S</kbd> |
| Larger text, smaller text, original size | <kbd>⌘+</kbd>, <kbd>⌘−</kbd>, <kbd>⌘0</kbd> |
| Close the window and quit | <kbd>⌘W</kbd> or <kbd>⌘Q</kbd> |
| Minimize the window | <kbd>⌘M</kbd> |
| Hide Vicinity, or hide the other apps | <kbd>⌘H</kbd>, <kbd>⌥⌘H</kbd> |

These shortcuts work in the lists of the devices and the networks:

| Action | Shortcut |
| --- | --- |
| Select the next or the previous row | <kbd>↓</kbd> or <kbd>J</kbd>, <kbd>↑</kbd> or <kbd>K</kbd> |
| Select the first or the last row | <kbd>Home</kbd> or <kbd>⌘↑</kbd>, <kbd>End</kbd> or <kbd>⌘↓</kbd> |
| Copy the IP address of a device, or the BSSID of a network | <kbd>⌘C</kbd> |

To reach a control without the pointer, press <kbd>Tab</kbd>.
To close a dialog, press <kbd>Esc</kbd>.
