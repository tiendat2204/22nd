22nd for Windows (W1 portable build)
====================================

Run
---
Unzip anywhere and double-click 22nd.exe. Nothing is installed; 22nd.ico is
the app icon, kept alongside for shortcuts.
The C runtime is linked into 22nd.exe (static MSVC CRT), so the
"VC++ Redistributable" is not needed.

Build from source
-----------------
1. Install Rust (stable, MSVC toolchain) and the Visual Studio Build Tools.
2. git clone the repository, then in PowerShell:
     cargo build --release --target x86_64-pc-windows-msvc -p twenty2nd
     target\x86_64-pc-windows-msvc\release\22nd.exe
3. To produce this zip:
     pwsh scripts\windows\package-zip.ps1
   (output: dist\22nd-<version>-windows-x64.zip)
   The static C runtime comes from .cargo\config.toml
   (target-feature=+crt-static). Do not set RUSTFLAGS when building a
   release: it replaces that setting and 22nd.exe would then need
   VCRUNTIME140.dll.

Limits in this W1 release
-------------------------
- Terminals close when the app closes. Sessions that survive quitting arrive
  in W2.
- Accounts (sign-in and usage views) arrive in W3.
- Desktop notifications arrive in W4.

Hand check
----------
The owner's Windows hand-check list (track V) is in
.superpowers/sdd/2026-12-04-windows-w1/ in the repository. Work through it
after the first build and report anything that differs.

Licences
--------
LICENSE is the 22nd licence. Font and icon licences are in the licenses folder
(IBM Plex Mono and Doto under the SIL OFL, Lucide under its own licence).
