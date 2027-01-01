# Notice

Nebula Office Notes is a modified version of **Notes**, part of The Everything Project by Puter Technologies Inc.

- Source: https://github.com/HeyPuter/everything, folder `src/notes`
- Commit: `29453aee8ca22aa6128d7eb7a5e91353de000631` (2026-12-17)
- License: GNU Affero General Public License v3.0 only, see [LICENSE](LICENSE)

The first commit of this repository is an unmodified copy. Nebula Systems has changed it since December 2026:
the Puter SDK, accounts, cloud storage, published links and web analytics were removed; notes are stored on
the device; a desktop app and its file storage were added in Rust; the name, icon and colours are new.

Nebula Office Notes is not affiliated with or endorsed by Puter Technologies Inc.

## Native apps

`native/` draws the same icons as the web app: line icons by Lucide (ISC), and letters in the others from
Open Sans and Caladea (Apache-2.0). `native/desktop/shaders` are GPUI's own shaders (Apache-2.0), compiled.
The desktop app uses GPUI (Apache-2.0) and the phone app uses Slint (GPL-3.0-only, one of its licenses).
