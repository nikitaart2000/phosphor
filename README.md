# Phosphor

Desktop GUI for Proxmark3. Scan, clone and manage RFID/NFC cards without touching the command line.

![Windows](https://img.shields.io/badge/Windows-10%2B-blue) ![License](https://img.shields.io/badge/license-GPL--3.0-green) ![Version](https://img.shields.io/badge/version-1.1.0-brightgreen)

## What it does

Phosphor wraps the Proxmark3 client into a visual wizard. You plug in your Proxmark, place a card on the reader, and Phosphor handles the rest: identifying the card type, reading its data, detecting the right blank, and writing the clone. The whole process is point-and-click.

**LF (125 kHz)** cards are cloned in seconds. **HF (13.56 MHz)** cards like MIFARE Classic go through automatic key recovery (autopwn) with real-time progress, then write to a magic card.

## Supported cards

### LF (125 kHz) - 22 types

HID ProxII, EM4100, AWID, IOProx, Indala, FDX-B, HID Corporate 1000, Paradox, Keri, Viking, Visa2000, Noralsy, Presco, Jablotron, NexWatch, PAC/Stanley, SecuraKey, Gallagher, GProxII, Pyramid, NEDAP, T55x7

### HF (13.56 MHz) - 6 types

MIFARE Classic 1K/4K (with autopwn key recovery), MIFARE Ultralight, NTAG, iCLASS/PicoPass, DESFire (detection only, non-cloneable)

### Supported magic blanks

T5577 (LF), Gen1a, Gen2/CUID, Gen3, Gen4 GTU, Gen4 GDM/USCUID (HF)

## Requirements

- **Proxmark3** device (Easy, RDV4, or compatible clone)
- **Windows 10** or later (x64)
- USB cable (data cable, not charge-only)

Proxmark3 firmware v4.20728+ recommended. Phosphor bundles its own PM3 client binary, so you don't need a separate Proxmark3 installation.

## Installation

1. Download `Phosphor_1.1.0_x64-setup.exe` from [Releases](../../releases)
2. Run the installer
3. Plug in your Proxmark3
4. Launch Phosphor

## Features

- **One-click cloning** for LF and HF cards
- **Auto-detection** of card type and frequency
- **MIFARE Classic autopwn** with live progress (dictionary, nested, darkside, hardnested attacks)
- **Magic card detection** identifies Gen1a through Gen4 GDM
- **Blank card data check** warns if the blank already has data written to it
- **Firmware flash** with variant picker (RDV4, RDV4+BT, Generic)
- **T5577 chip detection** and password-protected chip handling
- **Sound effects** and terminal-style UI

## Building from source

```bash
# Prerequisites: Node.js 18+, Rust 1.70+, Proxmark3 client binary

git clone https://github.com/nikitaart2000/phosphor.git
cd phosphor
npm install
npx tauri dev      # development
npx tauri build    # production build
```

The PM3 client binary and its DLLs go in `src-tauri/binaries/` and `src-tauri/pm3-libs/`. See `tauri.conf.json` for the resource mapping.

### EMV application discovery

The scanner probes unrecognized ISO14443-A / ISO14443-4 cards with a PPSE
SELECT (`emv pse -sa2`). Only a successful response containing the contactless
payment directory and valid application AIDs confirms EMV. The result shows
application labels, AIDs and selection priorities alongside the radio metadata.

This is read-only application discovery, not a payment or cloning workflow.
It does not send GPO, GENERATE AC, PIN verification or record-reading commands.
A card that does not expose PPSE remains unconfirmed; an `EMV` hint in HF search
output alone does not identify it. Tests use synthetic responses, not card scans.

### EMV records and tags

After identifying an EMV card, **READ RECORDS** runs the installed client's
`emv reader -v` in incognito mode. The client selects an application, requests
processing options (GPO) and reads its advertised records. This may update
card-side counters. No payment is submitted, and Phosphor does not issue PIN
verification, GENERATE AC, or card-write commands through this action.

Available names, dates, language/currency and the full PAN are displayed in a
temporary panel. Raw stdout/stderr are not sent to the UI or saved by Phosphor;
`--incognito` disables PM3 session logs/history for this operation. Tracks and
security fields are discarded by an allowlist. Record results are not included
in saved-card metadata. A successful process exit alone is not considered a
successful read, and available fields are not a guarantee of a complete dump.

The operation uses the bundled sidecar (or the Linux client wrapper), is bounded
to 60 seconds, and terminates its child on timeout. Existing manual terminal
commands are outside this private result path and retain their usual logging.

The detailed view correlates READ RECORD APDUs with their responses and shows
application AID, SFI, record number, response status and a nested tag list.
Card refusals, missing responses and malformed TLV are reported separately.
The verbose reader can also query transaction-log records where supported;
these appear as additional READ RECORD attempts. Retries are shown separately.
This is a view of the queries made by the client, not a full memory map.
PAN is displayed in full; track data and unknown/private tag values are hidden. Container
values never expose raw concatenated child bytes. Only allowlisted fields expose
hex values. Record results remain temporary and outside the save-card path.

## Tech stack

Tauri v2, React 19, TypeScript, XState v5, Rust. Dual state machine architecture: Rust backend (WizardMachine) and frontend (XState) stay in sync through Tauri commands.

## Author

Created by **nik shuv**

## License

[GPL-3.0](LICENSE) — Copyright 2025-2026 nik shuv
