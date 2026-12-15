# Optional: your own connection server (free Oracle Cloud VM)

> **You don't need this to connect over the Internet.** Uranium Remote has built-in online
> servers (ADR-008) that work with no setup. Use your own server only if a direct connection
> fails on a strict network, since it adds a video relay.

This guide puts the Uranium Remote connection server on an Oracle Cloud "Always Free"
VM, then connects a work PC to a home PC by Device ID with nobody sitting at the home PC.

Time: about 30 to 45 minutes the first time. Cost: ₱0 on Always Free resources.

## What runs where

| Piece | Where | What it does |
|---|---|---|
| Uranium Remote app | each PC | Screen, input, encryption. Same installer on every PC. |
| `uranium-relay` | Oracle VM, TCP 47900 | Finds PCs by Device ID and pipes their already encrypted connection. It cannot see screens, input or passwords. |
| coturn | Oracle VM, 3478 and UDP 49160-49200 | Relays video only when the two PCs cannot reach each other directly. |

## Facts and limits to know first

- **Always Free** (Oracle docs, checked Dec 2026): up to 2 `VM.Standard.E2.1.Micro` VMs
  (1/8 OCPU, 1 GB RAM, about 50 Mbps each), Ampere A1 up to 2 OCPU and 12 GB in total,
  and 10 TB a month of outbound data. The console shows the current limits.
- Oracle asks for a card at sign-up to verify identity. Stay on Always Free resources and
  **do not click "Upgrade to Pay As You Go"**.
- **Idle reclaim:** Oracle may stop an Always Free VM that stays idle for 7 days (CPU,
  network and, for A1, memory all under 20%). If the server stops answering, start it again
  from the console.
- The installer is not code-signed yet, so Windows SmartScreen shows "Windows protected your
  PC". Click **More info**, then **Run anyway**.
- Video through coturn on the Micro VM is limited to about 50 Mbps. Direct connections do not
  send video through the VM at all.

## Step 1. Create the Oracle account (you do this)

1. Go to <https://www.oracle.com/cloud/free/> and click **Start for free**.
2. Pick a **home region** close to you (for example Singapore or Tokyo). It cannot be changed later.
3. Finish the verification.

## Step 2. Create the VM

1. In the Oracle Cloud console: **Menu → Compute → Instances → Create instance**.
2. **Name:** `uranium-relay`.
3. **Image:** click *Change image* → **Canonical Ubuntu 24.04**.
4. **Shape:** click *Change shape*:
   - Recommended: **Ampere → VM.Standard.A1.Flex**, 1 OCPU, 6 GB memory.
   - If it says *Out of capacity*, use **VM.Standard.E2.1.Micro** (AMD). The script adds swap
     so it can compile on 1 GB.
   - Pick only a shape marked **Always Free-eligible**.
5. **Networking:** keep *Create new virtual cloud network* and *Create new public subnet*, and make
   sure **Assign a public IPv4 address** is on.
6. **Add SSH keys:** choose **Generate a key pair for me** and click **Save private key**.
   Save it as `C:\Users\<you>\.ssh\oracle-uranium.key`.
7. Click **Create**. When it says *Running*, copy the **Public IP address**.

## Step 3. Open the ports in Oracle's cloud firewall

1. On the instance page, click the **subnet** link, then the **Default Security List**
   (in newer consoles: the VCN's **Security** tab → *Default Security List*).
2. **Add Ingress Rules**, each with *Source CIDR* `0.0.0.0/0`:

| IP protocol | Destination port range | Purpose |
|---|---|---|
| TCP | 47900 | Uranium Remote connection server |
| UDP | 3478 | coturn (video relay) |
| TCP | 3478 | coturn over TCP (networks that block UDP) |
| UDP | 49160-49200 | coturn relay ports |

The install script opens the same ports in the VM's own firewall.

## Step 4. Install the server (one command)

In **PowerShell** on your PC (Windows 10/11 include the `ssh` client):

```powershell
# Let only you read the key, or ssh refuses to use it
$key = "$env:USERPROFILE\.ssh\oracle-uranium.key"
icacls $key /inheritance:r /grant:r "$($env:USERNAME):(R)"

# Log in to the VM (replace with your VM's public IP)
ssh -i $key ubuntu@YOUR.VM.PUBLIC.IP
```

Then, on the VM:

```bash
curl -fsSL https://raw.githubusercontent.com/DarenSensei/uranium-remote/main/apps/relay/deploy/setup-ubuntu.sh | sudo bash
```

It installs Rust, builds the server from this repository, sets up coturn, the services and the
firewall, and ends with a box like this:

```
 Server link : uranium://YOUR.VM.PUBLIC.IP:47900#<64 hex characters>
 Access code : <28 characters>
```

Copy both. Keep the access code private: without it, nobody can use your server.
To see them again: `sudo journalctl -u uranium-relay | grep uranium://` and
`sudo cat /etc/uranium-relay/code.txt`. Running the install command again updates the server
and keeps the same link and code.

## Step 5. Set up the home PC (the one you will connect to)

1. Install Uranium Remote with the setup file.
2. **Settings → Access password:** set a strong password (8 or more characters). This lets you
   connect, and pair a new PC, with nobody there to press Allow. Five wrong tries lock it for a
   minute, and every use is written to the audit log.
3. **Settings → Internet:** paste the **Server link** and **Access code**, click **Save**.
   The status should change to *Online via YOUR.VM.PUBLIC.IP:47900*.
4. **Settings → Startup:** turn on starting with Windows, so the PC is reachable after a restart.
5. Write down the **Device ID** from the Dashboard (for example `594 515 446`).

## Step 6. Set up the work PC and connect

1. Install Uranium Remote and do **Settings → Internet** the same way (same link and code).
2. Go to **Devices → Connect to another PC**.
3. Type the home PC's **Device ID** and its **Access password**, then click **Connect**.

The first time, this pairs the two PCs with the password instead of the 6-digit codes, then
starts the session. After that the home PC appears on the Dashboard: click it, type the
password and click **Connect with password**.

The app tries the home PC's last LAN address and the local network first, and uses the
connection server only when the PCs are on different networks.

## Troubleshooting

| What you see | What to check |
|---|---|
| Settings → Internet stays on *Connecting to...* | The Step 3 rule for TCP 47900; `sudo systemctl status uranium-relay` on the VM. |
| "The other PC refused the access password" | The password set on the home PC; wait a minute after 5 wrong tries. |
| Connected but no picture | The coturn rules in Step 3 (UDP 3478 and 49160-49200); `sudo systemctl status coturn`. |
| Server stopped working after days unused | Oracle stopped it while idle: start the instance in the console. |

## Turning it off

- On a PC: **Settings → Internet → Turn off**.
- On the VM: `sudo systemctl disable --now uranium-relay coturn`.
- To delete everything: terminate the instance in the Oracle console.
