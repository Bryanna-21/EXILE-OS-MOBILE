# Put EXILE OS on your own phone, with Claude

You have never written code? Fine. EXILE OS itself was built this way: one
person who plugs in cables and decides, and Claude (an AI that writes code)
doing the code. This guide takes you from "I have an old phone in a drawer"
to "my phone runs EXILE OS".

**How long:** an afternoon if someone already did your phone, days or weeks
if nobody did. Claude does the code. You plug the cable, press buttons on
the phone and say yes or no.

**What can go wrong:** unlocking a phone can erase it, and a mistake while
writing to the phone's memory can leave it unable to start until you
restore it. That is why step 2 (backup) is not optional, and why Claude
must ask you before every command that writes to the phone.

[Italiano](PORT-WITH-CLAUDE.it.md)

---

## What you need

- **The phone**, charged, with its USB cable.
- **A computer.** For the Lumia install, Windows. For the porting work, a
  computer that runs Linux: Ubuntu installed, or Ubuntu inside Windows
  (WSL2). Claude can walk you through installing either one.
- **A microSD card** of 16 GB or more (Lumias boot EXILE OS from it).
- **Claude**, with [Claude Code](https://claude.com/claude-code): the
  version of Claude that can run commands and edit files on your computer.
- **A GitHub account** (free), to keep your work and build the system in
  the cloud: your computer does not have to compile anything.

---

## Step 1. Can your phone run it?

Open Claude and paste this, with your phone's name:

```
My phone is a <brand and model> (<model code from the label under the
battery or in Settings>). Can it run EXILE OS
(github.com/cheipstudio-cmyk/cheip-os)? Check: can its bootloader be
unlocked, is there a mainline Linux kernel or a close one for its chip,
does lk2nd support it, does Nura (postmarketOS) list it. Answer yes, maybe
or no, and why, in simple words.
```

| Answer | What it means |
| --- | --- |
| **Already supported** (the [device list](https://cheipstudio-cmyk.github.io/cheip-os/#devices) says Ready) | Skip this guide: use the [installer](https://cheipstudio-cmyk.github.io/cheip-os/install.html). |
| **Yes** | Same chip as a supported phone, or already running mainline Linux somewhere. Go on. |
| **Maybe** | Possible, but slow. Go on if you have the patience. |
| **No** | Locked bootloader or no mainline kernel. Choose another phone, or [ask for it](https://github.com/cheipstudio-cmyk/cheip-os/issues/new?template=device.yml) so others know there is interest. |

---

## Step 2. Back up the phone (never skip this)

Ask Claude:

```
Before I touch anything: how do I make a full backup of my <phone> so I
can always put it back as it is today? Step by step, for someone who has
never done it.
```

- **Lumia:** WPInternals in mass storage mode copies every partition to
  your PC. Keep that folder somewhere safe, not on the phone.
- **Android:** download the stock firmware for your exact model, and back up
  your photos and data: unlocking erases the phone.

---

## Step 3. Unlock the bootloader

The bootloader is the first program that runs when you turn the phone on.
Locked, it only starts the system the maker installed. Unlocked, it starts
anything you give it.

- **Lumia (Windows Phone):** WPInternals unlocks it and Windows Phone
  stays on the phone. The [installer page](https://cheipstudio-cmyk.github.io/cheip-os/install.html)
  shows every click with pictures; the steps are the same for the 830, 640,
  640 XL and 735.
- **Android:** turn on Developer options, enable *OEM unlocking*, then
  from the computer `fastboot flashing unlock` (or `fastboot oem unlock`).
  Some makers want a code from their website first (Motorola, Sony, Xiaomi).
  Ask Claude: "How do I unlock the bootloader of my <phone>, step by step?"

---

## Step 4. The Cheip bootloader

Linux does not start straight from the maker's bootloader on most of these
phones. A small second bootloader sits in between: it starts Linux from
the microSD or from the phone's memory, and shows a menu if you hold a
key. EXILE OS uses [lk2nd](https://github.com/msm8916-mainline/lk2nd)
for this, built by our releases with a patch that reads the microSD
(`lk/cheip-sd.patch`).

| Your phone | The Cheip bootloader | How it gets on the phone |
| --- | --- | --- |
| **Lumia 735, 830, 640, 640 XL** (Snapdragon 400) | BootShim + lk1st (lk2nd that starts directly), built by `release.yml` with your phone's name | The installer copies it next to Windows; Windows Phone keeps working, EXILE OS starts from the microSD |
| **Other Lumias** (550, 650, 930, 950...) | Same idea, different chip: needs its own lk2nd build | Claude builds it in your fork; the installer pattern is the same |
| **Android, Qualcomm chip supported by lk2nd** (Moto G 2013/2014/4G and many others) | lk2nd | `fastboot flash boot lk2nd.img` once; then EXILE OS is installed through lk2nd's own fastboot |
| **Android, other chips** | None: the maker's bootloader starts Linux directly | `fastboot flash boot boot.img` (Claude prepares the file) |

To build it for your phone, ask Claude:

```
Build the Cheip bootloader for my <phone> (<codename>, <chip>): lk2nd
(or lk1st for a Lumia) with lk/cheip-sd.patch from the cheip-os repo and
my phone's device tree name. Do it in a GitHub Actions workflow in my
fork, so I only download the result. Then tell me exactly how to put it on
the phone, and ask me before anything that writes to the phone.
```

---

## Step 5. Get Claude ready

1. On GitHub, open [cheip-os](https://github.com/cheipstudio-cmyk/cheip-os)
   and press **Fork**: you get your own copy.
2. Install [Claude Code](https://claude.com/claude-code) on the Linux
   computer and open it in a folder with your fork inside
   (`git clone https://github.com/<you>/cheip-os`).
3. Make a folder next to it called `<phone>-dump` and put in it what Claude
   asks for in the next message. You do not need to know what the files are.
4. Paste this:

```
Read docs/PORTING.md, docs/PORT-WITH-CLAUDE.md and docs/OTA.md in this
repo. I want to port EXILE OS to my <phone> (<codename>, <chip>). I have
never written code: explain every step in simple words and tell me
exactly what to click or type. The backup is done and the bootloader is
unlocked. First tell me which files to collect from the phone into
../<phone>-dump/ and how. Rules: ask me before any command that writes
to the phone (fastboot flash, dd, anything on its storage); one change
per restart; no vendor files in git; builds run in GitHub Actions in my
fork.
```

---

## Step 6. Let it work

From here Claude leads. A normal round looks like this:

1. Claude reads the maker's files for one part (screen, touch, Wi-Fi...).
2. It writes the change and starts a build on GitHub.
3. It tells you what to do: download, plug in, restart the phone.
4. You tell it what you see on the phone (a photo helps), it reads the
   phone's log over the cable and fixes.

Parts come in this order: screen, touch, USB, battery, Wi-Fi, graphics,
sensors, Bluetooth, sound, modem, camera, deep sleep. You can use the phone
long before the end of the list.

**Your only rules:**

- Read what Claude wants to run on the phone before you say yes. If it
  says *flash*, *erase*, *dd* or *format* and you did not expect it, say no
  and ask why.
- Keep the backup off the phone.
- If the phone does not start any more: do not panic, tell Claude. The
  backup and the unlocked bootloader always bring it back.

---

## Step 7. Share it

When your phone starts into EXILE OS, ask Claude:

```
Fill in devices/<codename>/device.json with what works and what doesn't,
and open a pull request to cheipstudio-cmyk/cheip-os.
```

Once it is merged, your phone gets official builds, updates over the air,
and its own page in the installer. Everyone with the same phone can then
install it in a few clicks.

---

## Stuck?

- Ask Claude: "Explain this error in simple words and what we try next."
- Open an [issue](https://github.com/cheipstudio-cmyk/cheip-os/issues) with
  the phone's log (`http://172.16.42.1/log.txt` while it is on the cable).
- The technical version of this guide is [PORTING.md](PORTING.md).

## Stuck?

Ask in the [Telegram group](https://t.me/cheipos): paste what Claude and the phone say, someone has been there.
