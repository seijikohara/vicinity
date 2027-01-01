# Use Vicinity

The guide is for people who installed Vicinity. For the installation, read the [README](../README.md#install).

- [Open the pages](#open-the-pages)
- [Find the cause of a bad connection](#find-the-cause-of-a-bad-connection)
- [Find the devices on your network](#find-the-devices-on-your-network)
- [Choose a Wi-Fi channel](#choose-a-wi-fi-channel)
- [See the interfaces of your Mac](#see-the-interfaces-of-your-mac)
- [Change the settings](#change-the-settings)
- [Change the permissions](#change-the-permissions)
- [What Vicinity sends](#what-vicinity-sends)
- [What Vicinity stores](#what-vicinity-stores)
- [Solve a problem](#solve-a-problem)
- [Keyboard shortcuts](#keyboard-shortcuts)

## Open the pages

The sidebar shows four pages:

| Page | Goal | Shortcut |
| --- | --- | --- |
| **Diagnosis** | [Find the cause of a bad connection](#find-the-cause-of-a-bad-connection), and measure the speed | <kbd>⌘1</kbd> |
| **Devices** | [Find the devices on your network](#find-the-devices-on-your-network) | <kbd>⌘2</kbd> |
| **Wi-Fi** | [Choose a Wi-Fi channel](#choose-a-wi-fi-channel) | <kbd>⌘3</kbd> |
| **Interfaces** | [See the interfaces of your Mac](#see-the-interfaces-of-your-mac) | <kbd>⌘4</kbd> |

- **Current network:** The bottom of the sidebar shows your network, the address of your Mac, and the state of a VPN.
- **Open window:** Vicinity measures the connection only while its window is open. If you close the window, the app quits.

## Find the cause of a bad connection

The page **Diagnosis** measures your connection every second. The first results need a few seconds.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/diagnosis-problem-dark.png">
  <img src="images/diagnosis-problem-light.png" alt="The page Diagnosis with a problem at the provider. The provider loses 22% of the requests, and the Internet behind the provider is affected.">
</picture>

### Read the route

The route shows each part between your Mac and the Internet:

| Part | Measurement |
| --- | --- |
| **Signal** | The strength of the Wi-Fi signal. The part is absent with a cable. |
| **Access point** | The speed that your Mac uses to send to the access point. The part is absent with a cable. |
| **Router** | The time until your router answers |
| **Name lookup** | The time until a name server (DNS) finds the address of a website |
| **Provider** | The time until the first device of your Internet provider answers |
| **Internet** | The time until a server on the Internet answers |

Each part has a state:

| State | Meaning |
| --- | --- |
| **Good** | The part works well. |
| **Needs attention** | The part works, but the part is slow or loses data. |
| **Problem** | The part is the cause of a failure. |
| **Affected** | The part loses data because of another part. |
| **No result** | Vicinity has no measurement of the part. |

Gaps in the line between two parts show the share of the lost requests.

To see a chart of the last 5 minutes, click a part:

- **Usual range:** The shaded area shows the usual range.
- **Lost requests:** Red marks show the requests without an answer.
- **Speed test:** A gray area shows the time of a [speed test](#measure-the-speed).
- **Exact value:** Point to the chart to read the time and the value.

### Read the findings

The list **Findings** starts with the most important problem.
Click a finding to see the explanation, the measured values, and the list **What you can do**.

A finding uses only recent measurements, so the finding disappears after you solve the problem:

| Measurement | Period of the results |
| --- | --- |
| Signal and access point | The last 10 seconds |
| Router, provider, and Internet | The last minute |
| Name servers | The last 2 minutes |
| Two devices with the same address | The last 5 minutes |

The table contains the findings that need an action:

| Finding | Common cause | First step |
| --- | --- | --- |
| This Mac is not connected to a network | Wi-Fi is off, or a cable is loose. | Turn on Wi-Fi, and choose your network. |
| Vicinity has no permission to reach your network | macOS blocks the app. | [Change the permission](#change-the-permissions). |
| This network waits for you to sign in | A hotel, café, or airport needs a sign-in. | Open a web browser, and sign in. |
| The Wi-Fi signal is weak | The access point is too far away. | Move closer to the access point. |
| Other radio sources disturb your Wi-Fi | Microwave ovens, Bluetooth devices, or USB 3 devices cause noise. | Use the 5 GHz or 6 GHz band. |
| The access point sends slowly in spite of a good signal | The channel or the access point is busy. | Turn Wi-Fi off and on again. |
| Your router does not answer | The router is frozen or disconnected. | Restart the router. |
| Data gets lost on the way to your router | The channel is busy, or a cable is defective. | [Choose another channel](#choose-a-wi-fi-channel), or replace the cable. |
| Your router answers slowly | A large upload or download is in progress. | Pause uploads, downloads, and backups. |
| Names of websites are not found | No name server answers. | Restart the router. |
| A name server does not answer | One of several name servers is off. | Remove the silent server in the network settings. |
| Your name servers answer slowly | A name server is slow. | Add another server in the network settings, such as `1.1.1.1`. |
| Your Internet provider is not reachable | The provider has an outage, or the modem has no connection. | Look at the lights of the modem. |
| Data gets lost between your router and the provider | The line, the modem, or the provider is the cause. | Restart the modem. |
| The Internet is not reachable behind your provider | The provider has an outage. | Wait for a few minutes. |
| Data gets lost on the Internet | The line is busy, or the provider is the cause. | Pause large uploads and downloads. |
| The Internet answers slowly | The line is busy. | Pause uploads, downloads, and backups. |
| IPv6 does not work | The router or the provider is the cause. | Restart the router. |
| Your VPN interrupts the connection | The VPN does not answer. | Disconnect the VPN, and connect the VPN again. |
| Your VPN slows down the connection | The location of the VPN is distant. | Choose a closer location. |
| Two devices use the same address | Somebody entered an address manually. | Reconnect your Mac, or set the other device to DHCP. |

The finding **A VPN carries your traffic** is only a notice and needs no action.

### See each server

To see every server that Vicinity measures, click **Measured servers**:

| Column | Content |
| --- | --- |
| **Time** | The median of the times until the answer |
| **Highest** | The longest time |
| **Jitter** | The average change between two answers. A high value disturbs calls and games. |
| **Lost** | The share of the requests without an answer |

If a part has several servers, the route shows the best one. One silent server therefore does not cause a false alarm.

### Measure the speed

The section **Speed** measures how much data your connection transfers. Vicinity never starts the test automatically.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/diagnosis-dark.png">
  <img src="images/diagnosis-light.png" alt="The page Diagnosis with the title “Your connection works well”. All parts have the state Good. The section Speed at the lower end explains the test and has the button “Measure the speed”.">
</picture>

> [!IMPORTANT]
> The test transfers a large amount of data. At 100 Mbit/s, the test uses up to 375 MB in each direction, and a higher speed uses more.
>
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

The text next to the values explains the result. If Vicinity finds a cause for a low value, the text names the cause.

- **Stop:** To stop the test, click **Stop**.
- **Automatic end:** The test also ends if you close the window or change the network, even while the measurements are paused.
- **Effect on the diagnosis:** The test makes all answers slower, so the route and the findings can show a problem during the test. Two minutes after the test, the values describe your usual connection again.
- **Effect on other devices:** Other devices on your network can be slower during the test.
- **Servers:** Vicinity uses the command `networkQuality` of macOS, which connects to servers of Apple.

### Pause, restart, and share the measurements

| Goal | Action |
| --- | --- |
| Pause or resume the measurements | Click **Pause** or **Resume**, or press <kbd>⇧⌘P</kbd>. |
| Restart the measurements from the beginning | Press <kbd>⌘R</kbd>. |
| Copy the results as text | Click **Copy report**, or press <kbd>⇧⌘C</kbd>. |

- **Automatic restart:** Vicinity also restarts the measurements after your Mac sleeps or changes the network.
- **Charts:** The charts keep the earlier results after a pause, but not after a change of the network.

You can send the report to your provider or publish the report:

- **Content:** The report contains the measurements, the findings, the result of the speed test, and the version of Vicinity.
- **Absent data:** The report contains neither the name of your Wi-Fi network nor an address. For a name server, the report shows **Server 1** instead of the address.

## Find the devices on your network

> [!IMPORTANT]
> Scan only a network that you own or administer. Some companies forbid scans.

1. Open the page **Devices**.
2. Click **Scan**. To stop the scan, press <kbd>⌘.</kbd>.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/devices-dark.png">
  <img src="images/devices-light.png" alt="The page Devices with a list of 16 devices. The details of a speaker show its name, kind, notes, addresses, model, and services.">
</picture>

- **Size:** One scan covers at most 1,022 addresses (a /22 network). If the network is not larger, the scan covers the entire network.
- **Larger network:** Click the range in the toolbar, and select the part to scan.
- **IPv6:** A network has too many IPv6 addresses to ask each one. Vicinity therefore sends requests to all devices at once, and reads the address table of macOS.
- **Device without an IPv4 address:** If the address table contains the device, Vicinity also sends a request to the device. The list shows the device with its IPv6 address.
- **Several addresses:** Vicinity combines the IPv4 and IPv6 addresses with the same hardware address (MAC) to one device.
- **Windows computers, printers, and scanners:** Vicinity asks for their types, names, manufacturers, and models with WS-Discovery. For a Windows computer, Vicinity uses only the type and the name.

### Read the list

| Label | Meaning |
| --- | --- |
| **New** | Vicinity found the device for the first time after the first complete scan of the network. |
| **Shared address** | Two devices use the same address. |
| **This Mac** | The device is your Mac. |
| **Here now** | The device answered a scan in the last 15 minutes. |
| **No answer** | A scan asked the device in the last 15 minutes, but got no answer. Only the address table of macOS contains the device. |
| **No answer yet** | Only the address table of macOS contains the device. The running scan still waits for an answer, or no scan asked the device. |
| **Seen … ago** | The latest answer or question is older, or a later scan did not find a device with the state **No answer**. |

The state **No answer** has several possible causes:

- **Absence:** The device left the network or is off. macOS keeps the address for up to 20 minutes.
- **Sleep:** The device sleeps. Phones and tablets often sleep while nobody uses them.
- **Ignored requests:** The device ignores the requests, for example because of its firewall.

> [!NOTE]
> A canceled scan, or a scan of another part of the network, does not ask each device.
> Without a question and an answer, the state and the time of a device do not change.

Vicinity decides from complete scans which devices are new or gone:

- **Known devices:** After the first complete scan of a network, Vicinity treats all devices of the scan as known.
- **New devices:** Each later device gets the label **New** until you mark the device as known.
- **Stopped first scan:** If you stop the first scan, the next complete scan counts as the first one.
- **Network with several parts:** Each part has its own first scan.
- **Gone devices:** A device is gone after three complete scans did not find the device. Stopped scans and scans of one part of the network do not count.

| Goal | Action |
| --- | --- |
| Show only new, present, or gone devices | Select **New**, **Here now**, or **Gone** in the toolbar. |
| Search for a device | Press <kbd>⌘F</kbd>, and enter a name, kind, manufacturer, or address. |
| Sort the list | Click **Sort by …**, and select an order. |
| Change the width of a column | Drag the right edge of its title. |
| Mark all new devices as known | Click **Mark all as known**. |
| Copy the address of a device | Right-click the device, and select **Copy the address**. For the selected device, you can also press <kbd>⌘C</kbd>. |
| Export the devices of the network | Press <kbd>⇧⌘E</kbd>. |

> [!WARNING]
> The exported CSV file contains the names, addresses, and notes of your devices.

### See and change the details

Click a device to see its details:

| Section or control | Content |
| --- | --- |
| Name | Enter your own name. To restore the detected name, clear the field. |
| Kind | Select the correct kind if the estimate is wrong. **Automatic** restores the estimate. |
| **Notes** | Your own text |
| **Check ports** | Tries the selected ports of the device, and lists the open ones. The device must still have the same address. |
| **Identify services** | Asks the open ports for their products, versions, and certificates. The button appears after a check that found an open port. |
| **Wake** | Sends a wake message to a sleeping device |
| **Mark as known** | Removes the label **New** |
| **Forget…** | Deletes the record of the device. A later scan can find the device again as a new device. |
| **Addresses** | All IP addresses and the hardware address (MAC) |
| **Device** | Manufacturer, model, host name, and response time |
| **Announced services** | The services that the device offers to the network |
| **How Vicinity knows** | The methods that found the device, and the reasons for its kind |
| **History** | The first and the last scan with the device, and the last 20 changes |

- **Estimated kind:** The reasons include the types that a device announces with WS-Discovery: Windows computer, printer, or scanner. A scanner gets the kind **Printer**.
- **File servers:** A file server can announce itself as a Windows computer. If the manufacturer is Synology or QNAP, the announcement counts for the kind **File server**. The same applies to a device that offers NFS, Time Machine, or a media server.
- **Windows computers with shared media:** A computer that shares its media library with Windows keeps the kind **Computer**.
- **Open ports:** For some open ports, Vicinity shows a button: **Open in Browser**, **Connect with SSH**, **Show Files in Finder**, or **Share Screen**.
- **After a restart:** Vicinity does not store the model and the services. To see both after a restart, scan the network again.

### Check the ports of a device

1. Click the device in the list.
2. Select the ports in the menu below **Check ports**.
3. Click **Check ports**.

| Selection | Ports |
| --- | --- |
| **Common ports** | 100 ports that devices at home and in an office use most. The selection is the default. |
| **Ports 1 to 1,023** | The ports that the registry IANA reserves for services of a system |
| **All ports** | All 65,535 ports |
| **Own ports** | The ports that you enter, such as `22, 80, 8000-8100` |

- **Memory:** Vicinity remembers your selection and your own ports for all devices.
- **Order:** Vicinity checks the common ports of the selection first.
- **Progress:** The open ports appear during the check. After two seconds, Vicinity also estimates the rest of the time.
- **Stop:** **Stop** ends the check within one second and keeps the open ports in the list.
- **Names:** Vicinity shows the usual service of a known port. A port without a name has no widespread purpose.
- **Long list:** The details show at most 200 open ports.

A small device can stop to answer if the device receives many connections at once. Vicinity therefore adapts the check to the device:

| Situation | Reaction |
| --- | --- |
| Start | At most 12 connections at once, and up to 1 second for an answer |
| The device answers without delay. | Vicinity increases the number of connections step by step, up to 64. |
| An answer is absent, although the device answered at least half of the latest ports. | Vicinity tries the port once more. After the first 16 answers, Vicinity also halves the number of connections, down to 2. |
| A firewall ignores the ports: 16 answers in a row are absent, and the device answered less than half of the latest ports. | Vicinity returns to 12 connections at once. |
| Vicinity knows the response time of the device. | The time for an answer is four times the response time, from 150 milliseconds to 1 second. |
| None of the first 200 ports answers. | Vicinity stops. To check the other ports, click **Continue anyway**. |
| The device answered, and then 12 connections in a row do not reach the device. | Vicinity ends the check and keeps the open ports in the list. The number of checked ports does not contain the ports that Vicinity did not reach. |

A firewall prolongs the check of **All ports**:

- **No answer at all:** After **Continue anyway**, the check needs about 90 minutes. Vicinity waits for 1 second at each port, with 12 connections at once.
- **At least one answer:** The check needs about 14 minutes if the device answers within 35 milliseconds. Vicinity then waits for only 150 milliseconds at each port.

### Identify the services

1. [Check the ports](#check-the-ports-of-a-device) of the device.
2. Click **Identify services** below the open ports. Vicinity never identifies the services without the click.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/devices-services-dark.png">
  <img src="images/devices-services-light.png" alt="The details of a file server with four open ports. The ports show OpenSSH 9.7, nginx 1.27, the titles of two web pages, and a self-signed certificate.">
</picture>

| Service | Result |
| --- | --- |
| SSH, FTP, mail, MySQL, MariaDB, VNC, or Telnet | The product and the version, such as `OpenSSH 9.7`, or the text of the service |
| Web server | The product, the version, and the title of the page |
| Encrypted service | The name in the certificate, the issuer, and the end of the validity. For a certificate without an end, Vicinity shows **does not expire**. |

- **Origin of the texts:** The device writes the texts itself, and Vicinity does not verify the texts or the certificate.
- **No judgment:** Vicinity does not search for vulnerabilities, old versions, or weak settings.
- **Printer:** Vicinity sends nothing to the ports 9100 to 9107, because a printer prints each text that arrives.
- **After another check:** A new check removes the results.

[What Vicinity sends](#identify-services) lists the content of the requests.

### Understand private addresses

Phones, tablets, and computers can use a private hardware address:

- **Manufacturer:** A private address does not reveal the manufacturer.
- **Change of the address:** A private address can change. Vicinity then shows the device as new.
- **Similar device:** If the device resembles a known one, the details name the known device.

### Wake a device

1. Click the device in the list.
2. Click **Wake** in the details. The device needs about a minute to start.

**Wake** works only under three conditions:

- The settings of the device permit the wake message.
- Vicinity knows the hardware address of the device.
- The device is on the same network as your Mac.

## Choose a Wi-Fi channel

The page **Wi-Fi** shows your connection and the access points nearby.
Vicinity searches when you open the page, and then every 30 seconds while the page is visible.

> [!NOTE]
> Your connection can be slower during a search.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/wifi-dark.png">
  <img src="images/wifi-light.png" alt="The page Wi-Fi with the channels of the 5 GHz band. The advice below the chart recommends the channels 132 to 144, and a list shows the networks nearby.">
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
2. Read the advice below the chart. The advice names the least busy channel for the width of your network, or tells you to keep your channel.
3. Open the settings of your router, and select the recommended channel. Vicinity does not change the router.

The chart explains the advice:

- **Shape:** Each shape is a network. The width of the shape is the width of the channel, and the height is the signal.
- **Colors:** The colors below the chart show the use by other networks: **Free**, **Lightly used**, **Busy**, or **Crowded**.
- **Radar:** Radar uses some channels of the 5 GHz band. An access point must leave the channel when the access point detects radar. The advice mentions the case.

### Read the list of the networks

| Goal | Action |
| --- | --- |
| Sort the list | Click a column. To reverse the order, click the column again. |
| Emphasize a network in the chart | Select the network. |
| Change the width of a column | Drag the right edge of its title. |
| Copy the BSSID of a network | Right-click the network, and select **Copy the BSSID**. For the selected network, you can also press <kbd>⌘C</kbd>. |

| Text | Meaning |
| --- | --- |
| **Hidden network** | The access point does not send its name. |
| **Hidden by macOS** | Vicinity cannot use your location. To see the names, [change the permission](#change-the-permissions). Without a BSSID, each search clears your selection. |

> [!WARNING]
> If your own network has no password or uses WEP or WPA, the page shows a warning. Select WPA2 or WPA3 in the settings of your router.

## See the interfaces of your Mac

The page **Interfaces** shows each network interface of your Mac: Wi-Fi, cables, VPNs, shared networks, and the loopback interface.

- **Interval:** Vicinity reads the values every 2 seconds, and sends nothing to the network.
- **Hidden window:** Vicinity does not read the values while the window is minimized or completely behind other windows.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="images/interfaces-dark.png">
  <img src="images/interfaces-light.png" alt="The page Interfaces with four interfaces in use. The interface Wi-Fi (en0) has the label “Main connection” and shows its addresses, router, name servers, link speed, and transferred data.">
</picture>

| Goal | Action |
| --- | --- |
| Open or close an interface | Click its name. An interface that is not in use is closed at first. |
| Copy one value | Click the value. The copy of an address does not contain the size of the network, such as `/24`. |
| Copy all values of an interface as text | Click **Copy details**. |
| Read the values immediately | Press <kbd>⌘R</kbd>. |

> [!WARNING]
> The text of **Copy details** contains private values. Remove the private values before you publish the text:
>
> - Your IP addresses and your hardware address (MAC)
> - The addresses of your router and name servers
> - Your search domains, which can include the name of your company

### Read the state of an interface

The interface with the label **Main connection** carries your traffic to the Internet over IPv4.

| State | Meaning |
| --- | --- |
| **Connected** | The interface has a link and an address. |
| **No address** | The interface has no address, or only an address that your Mac selected itself (`169.254.…` or `fe80:…`). For example, no router answered. macOS uses several interfaces with the state for its own services. |
| **Not connected** | The interface is on, but has no link. For example, the cable is absent. |
| **Off** | The interface is off. |

### Read the values

The page shows only the values that macOS knows for the interface:

| Value | Meaning |
| --- | --- |
| **IPv4** and **IPv6** | The addresses with the size of the network and the kind of the address |
| **Router** | The device that forwards your data to other networks |
| **Name server** | The servers that find the addresses of websites. Your own entries in System Settings replace the servers of the network. |
| **Search domain** | The domain that macOS adds to an incomplete host name |
| **DHCP lease** | The end of the IPv4 address. macOS renews the lease before the end. |
| **MAC** | The hardware address that the interface uses |
| **Link speed** | The speed of the connection to the next device. The value of a Wi-Fi interface changes often. |
| **MTU** | The largest packet |
| **Received** and **Sent** | The data since the start of the interface, and the current speed |
| **Errors** | The number of packets with an error since the start of the interface |

| Kind of an address | Meaning |
| --- | --- |
| **Public** | The address is valid on the Internet. |
| **Private** | The address is valid only in your network or in the network of your provider. |
| **Temporary** | macOS replaces the IPv6 address regularly to prevent tracking. |
| **Link-local** | The address reaches only devices on the same link. |
| **Loopback** | The address reaches only your Mac. |

- **First seconds:** The speed appears after the second reading.
- **Restarted interface:** If an interface disappears or its counters start again, the speed is absent until the next reading.

### Solve a problem of an interface

A triangle marks an interface with a problem:

| Message | Condition | Solution |
| --- | --- | --- |
| **The number of errors keeps rising** | Vicinity found new errors in at least three readings of the last minute. | Check the cable and the adapter, or move closer to the access point. |
| **… has the same range …** | Two connected interfaces are in the same range of addresses. | Disconnect one of the two interfaces, or change the range of one network. |

## Change the settings

Press <kbd>⌘,</kbd> to open the settings. To find a setting, enter a word in the search field.

The page **General** contains the settings of the app:

| Setting | Default | Effect |
| --- | --- | --- |
| **Text size** | 16 | Changes the size of the text in the window, from 12 to 22 |
| **Records of devices** | None | **Delete all records…** removes all devices, names, and notes of all networks. |

The page **Measurement** contains the settings of the diagnosis and the scan:

| Setting | Default | Effect |
| --- | --- | --- |
| **Servers on the Internet** | `1.1.1.1`, `8.8.8.8`, `2606:4700:4700::1111`, `2001:4860:4860::8888` | The servers for the measurements of the Internet. Separate the addresses with commas or spaces, and enter at least one IPv4 address. |
| **Look for a sign-in page** | On | Requests a small page from `captive.apple.com` to detect a network that waits for a sign-in |
| **Speed of a scan** | **Normal** | **Normal** sends at most 200 messages per second, and **Gentle** at most 50. Select **Gentle** if your router stops during a scan. |
| **Scan known networks automatically** | Off | Starts a scan when you open the page **Devices** in a network that you scanned before. The scan runs once after each start of the app. |

- **Restore the servers:** Click **Use the defaults**.
- **Restore all settings of a page:** Click the arrow next to the title of the page. The arrow appears after a change.

> [!CAUTION]
> You cannot restore deleted records.

## Change the permissions

| Permission | Purpose | Effect without the permission |
| --- | --- | --- |
| **Local Network** | Vicinity sends messages to your router and to the devices on your network. | The measurement of the router, the scan, **Check ports**, **Identify services**, and **Wake** do not work. The page **Wi-Fi** and the measurements of the Internet work. |
| **Location Services** | macOS shows the names of Wi-Fi networks only to apps that can use your location. | The names and the BSSIDs are absent, and Vicinity uses the region in System Settings as the country. The channels, the signals, and the advice work. |

Vicinity does not read your position. The app uses **Location Services** only to get the names, the BSSIDs, and the country of the networks.

To change a permission later:

1. Open **System Settings** > **Privacy & Security**.
2. Select **Local Network** or **Location Services**.
3. Turn **Vicinity** on or off.

- **macOS 14:** The system has no permission for the local network, so Vicinity works without the permission.
- **After an update:** macOS can ignore the permission for the local network, although the switch is on. The reason is the missing certificate from Apple. Turn the switch off and on again.

## What Vicinity sends

Vicinity has no account, no telemetry, and no search for updates.
The page **Interfaces** only reads values from macOS and sends nothing.

### During the measurements

| Destination | Interval | Content |
| --- | --- | --- |
| Your router | 1 second | An echo request (ping) |
| The servers in the setting **Servers on the Internet** | 1 second | An echo request |
| The first device of your provider | 1 second | An echo request to the first IPv4 server that expires at the device |
| The devices between your Mac and the provider | 5 minutes, or 30 seconds until Vicinity finds the provider | Up to 6 echo requests that find the first device of the provider |
| The name servers of your Mac | 2 seconds | A question for the address of `apple.com` |
| `captive.apple.com` | 30 seconds, or 5 seconds without a connection | An unencrypted request (HTTP) for a small page |

- **VPN:** If a VPN carries all traffic, Vicinity also sends an echo request to the first server outside the VPN every second. The comparison shows whether the VPN causes a problem.
- **Your address outside the VPN:** The first server then sees the address of your own connection.
- **IPv6:** Vicinity measures the IPv6 servers only if your network offers IPv6.
- **Stop all requests in the table:** Click **Pause**.
- **Stop only the requests to `captive.apple.com`:** Turn off the setting **Look for a sign-in page**.

### During a speed test

After you click **Measure the speed**, macOS connects to servers of Apple:

- **Data:** macOS downloads and uploads as much data as your connection permits for up to 30 seconds.
- **Your address:** Apple sees the address of your connection.
- **End:** **Stop** ends the test, but **Pause** does not.

### During a scan

A scan contacts only the addresses of your own network:

| Destination | Content |
| --- | --- |
| Each address in the range that the toolbar shows | An echo request, at most two times |
| All devices on your network | Questions for services with Bonjour and UPnP |
| All devices on your network | A question for their types with WS-Discovery to port 3702 of the address `239.255.255.250`, two times. If your Mac has an IPv6 address, also to `ff02::c`, two times. |
| All devices on your network that use IPv6 | An echo request to the address `ff02::1`, two times |
| Each device that answers over IPv6 | An echo request |
| Each device without an IPv4 address in the address table of macOS | An echo request over IPv6, at most two times |
| Each device in the range that Vicinity found | A question for its NetBIOS name |
| Each device in the range that offers a UPnP description | A request for the description |
| Each device in the range that answers with WS-Discovery | An unencrypted request (HTTP) for the name, the manufacturer, and the model. A device can receive up to 4 requests, because one device can announce several descriptions. |
| Each device that answers with WS-Discovery over IPv6 | The same request for the name, the manufacturer, and the model. If the device with the same hardware address (MAC) also answered over IPv4 with a description, Vicinity sends no request over IPv6. |
| The name servers inside your network | Questions for the host names of the devices |

- **Name servers:** Vicinity does not send the addresses of your devices to a name server outside your network.
- **Order of the name servers:** A server that you entered in System Settings comes before the servers of the network.
- **Several name servers:** Vicinity asks the next server only for the devices whose names the previous servers do not know. A scan asks at most 3 name servers.
- **Descriptions:** Vicinity requests a description only from the address that answered. If the answer names another device, Vicinity does not contact the other device.
- **VPN with the same addresses:** Vicinity requests the descriptions only through the interface of the scanned network. A device behind a VPN gets no request.

### Check ports and wake

**Check ports** opens a connection to each selected port of the device:

- **Content:** Vicinity sends no data over the connections and does not try passwords.
- **Second try:** If a port does not answer, but the device answered at least half of the latest ports, Vicinity connects to the port once more.
- **More than 200 open ports:** Vicinity ends each further connection with a reset. After a normal end, macOS reserves a port of your Mac for 30 seconds, and other apps could find no free port.
- **Comparison of the device:** Your router can give the address of a device to another device. Vicinity therefore first compares the hardware address (MAC) in the address table of macOS.
- **Missing entry:** If the table does not contain the device, Vicinity sends one echo request to the address.
- **Another device:** Vicinity opens no connection if another device uses the address.
- **Long check:** Vicinity compares the hardware address and the network again every minute, and after your Mac slept for a minute or longer.

**Wake** sends three messages to all devices on your network. Only the selected device reacts to the messages.

### Identify services

After you click **Identify services**, Vicinity connects to the open ports in the list, to at most 4 ports at once:

| Step | Content |
| --- | --- |
| Vicinity connects, and waits for 1.5 seconds. | No data. If the service sends a text, Vicinity reads the text and sends nothing. |
| The service sends nothing. | A request for the start page (`GET /`) with the address of the device, the port, and the name `Vicinity` |
| The port is known for encryption, such as 443 or 8443. | The same request over TLS. A mail or FTP server with encryption gets no request. |
| The service rejects the request, because the service requires encryption. | A second connection with the same request over TLS. The port therefore gets the request two times. |
| A port that is known for encryption has none. | The start of a TLS connection, and then a second connection with the request without encryption |

- **No secrets:** Vicinity sends no passwords, no names of your devices, and no other kind of request.
- **Limits:** Vicinity spends at most 5 seconds on each port and reads at most 256 KB from each connection. A text has at most 200 characters.
- **Certificates:** Vicinity accepts each certificate, because the request contains no secret.
- **Comparison of the device:** The rules of **Check ports** apply.

### Comparison of the network

Vicinity makes sure that your Mac is still in the same network before an operation sends messages:

| Operation | Network |
| --- | --- |
| A scan, **Check ports**, **Identify services**, and **Wake** | The network of the list |
| A speed test | The network of the measurements |

## What Vicinity stores

| Content | Location |
| --- | --- |
| The devices of each network with names, notes, addresses, and history, and the names of the networks | `~/Library/Application Support/Vicinity/devices.json` |
| The settings and the position of the window | `~/Library/Preferences/io.github.seijikohara.vicinity.plist` |
| The process ID of the running app. Vicinity locks the file, and therefore runs only once. | `io.github.seijikohara.vicinity.lock` in the temporary folder of your account (`$TMPDIR`) |

- **Measurements:** Vicinity does not store the measurements of the connection. The measurements disappear when you quit the app.
- **History:** The history contains at most 1,000 events for each network.

## Solve a problem

### Connection and speed

| Problem or message | Solution |
| --- | --- |
| **macOS does not let Vicinity reach the devices on your network** | [Turn on the permission](#change-the-permissions) for the local network. If the permission is on, turn the switch off and on again. |
| **This Mac is not connected to a network** | Turn on Wi-Fi, or connect a cable. |
| **The measurements did not start** | Read the reason below the message, and click **Try again**. |
| **The speed test failed** | Read the reason in the message. Make sure that your Mac reaches the Internet, and try again. |
| **The connection of this Mac changed …** below **Speed** | If the measurements are paused, click **Resume**. Then measure the speed again. |
| The part **Provider** has no result. | Some providers do not answer the requests. The other parts still work. |

### Devices

| Problem or message | Solution |
| --- | --- |
| A scan does not find a device. | Wake the device, and scan again. Some devices ignore all requests. A guest network can also hide devices from each other. |
| A device is in the list, but the device is off. | macOS keeps the address for up to 20 minutes. Scan again to see the state **No answer**. |
| A device has the state **No answer**, but the device is on. | The device sleeps or ignores the requests. Wake the device, and scan again. |
| A known device appears as new. | The device uses another private address. Turn off the private address for your network in the settings of the device. |
| The kind of a device is wrong. | Select the correct kind in the details. |
| **The address is not part of your network** | The device belongs to another network. Select a device from the current list. |
| **The connection of this Mac changed** | Vicinity sent nothing, because the list showed another network. Look at the current list, and try again. |
| **Another device uses the address of this device now** | Scan the network again, and select the device in the updated list. |
| **The device does not answer** | Make sure that the device is on, and scan the network again. |
| **The device does not answer. Vicinity stopped after 200 of … ports.** | Make sure that the device is on. If a firewall protects the device, click **Continue anyway**. For **All ports**, the check then needs about 90 minutes. |
| **The device stopped answering during the check** | Make sure that the device is on, and check the ports again. The list contains only the open ports until the interruption. |
| **… is not a port** or **… ends before it starts** | Correct the entry in **Own ports**. Enter numbers from 1 to 65535, or ranges such as `8000-8100`. |
| **The service told nothing about itself** | The service uses a protocol that Vicinity does not know. The name of the port shows the usual service. |
| **Vicinity cannot wake …** | Read the reason below the message. Scan the network, and try again. |

### Files

| Problem or message | Solution |
| --- | --- |
| **There are no devices to export** | Scan the network first. |
| **Vicinity cannot write …** | Select another folder for the CSV file. |
| **The change is not saved** | Make sure that your disk has free space and that you can write to `~/Library/Application Support/Vicinity`. |
| **The file with your devices is damaged** | Vicinity starts with an empty list. The message names the copy of the damaged file. |
| **The file with your devices is not readable** | Correct the permissions of `~/Library/Application Support/Vicinity`, and start Vicinity again. Until then, Vicinity does not save changes. |

### Wi-Fi and settings

| Problem or message | Solution |
| --- | --- |
| **This Mac has no Wi-Fi** | The page **Wi-Fi** needs a Wi-Fi interface. The other pages work with a cable. |
| **Wi-Fi is off** | Turn on Wi-Fi in Control Center. |
| **Vicinity cannot read the interfaces** | Read the reason below the message, and click **Try again**. |
| **Vicinity cannot find Wi-Fi networks** or **The search for Wi-Fi networks failed** | Wait for a few seconds, and click **Scan again**. |
| The names of the Wi-Fi networks are absent. | [Turn on the permission](#change-the-permissions) for the location. |
| **… is not an IP address** | Correct the entry in **Servers on the Internet**. Enter addresses, not names. |
| **Enter at least one IPv4 address** | Add an address such as `1.1.1.1`. |
| **macOS reported an error** | Try again. If the message stays, [report the error](https://github.com/seijikohara/vicinity/issues) with the text of the message. |

## Keyboard shortcuts

| Action | Shortcut |
| --- | --- |
| Show **Diagnosis**, **Devices**, **Wi-Fi**, or **Interfaces** | <kbd>⌘1</kbd>, <kbd>⌘2</kbd>, <kbd>⌘3</kbd>, <kbd>⌘4</kbd> |
| Scan, measure, or read the interfaces again | <kbd>⌘R</kbd> |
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

The following shortcuts work in the lists of the devices and the networks:

| Action | Shortcut |
| --- | --- |
| Select the next or the previous row | <kbd>↓</kbd> or <kbd>J</kbd>, <kbd>↑</kbd> or <kbd>K</kbd> |
| Select the first or the last row | <kbd>Home</kbd> or <kbd>⌘↑</kbd>, <kbd>End</kbd> or <kbd>⌘↓</kbd> |
| Move by one page | <kbd>Page Up</kbd>, <kbd>Page Down</kbd> |
| Clear the selection, and close the details | <kbd>Esc</kbd> |
| Copy the IP address of a device, or the BSSID of a network | <kbd>⌘C</kbd> |

- **Move without the pointer:** To reach a control, press <kbd>Tab</kbd>.
- **Sidebar:** The pages are one stop of the <kbd>Tab</kbd> key. Select a page with <kbd>↑</kbd> or <kbd>↓</kbd>, and press <kbd>Return</kbd>.
- **Dialogs:** To close a dialog, press <kbd>Esc</kbd>.
