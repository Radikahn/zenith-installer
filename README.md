# Zenith Installer

A small program for Windows. It installs and removes `.zmod` mod packs (or `.zip` files containing them) in a Need for Speed: Most Wanted (2012, PC) folder created by "Zenith with friends" (with `Base` and `Game` inside).

It never goes online, never runs scripts from mods, never modifies `Base`, and cannot build mods or packs.

## Get it (Windows 10 or 11, 64-bit)

1. Download `Zenith-Installer.zip` from [Releases](https://github.com/Radikahn/zenith-installer/releases) and extract it.
2. Check it if you like: `certutil -hashfile Zenith-Installer.zip SHA256` in a terminal has to print the checksum that's written beside the download.
3. Windows may warn you the first time, because the program has no paid signature: **More info**, then **Run anyway**. Do that only if the checksum was right. With Smart App Control on, Windows 11 may refuse it altogether.

"Zenith with friends", the program that makes the folder, isn't public yet. Without such a folder there's nothing to install into.

## Window

1. Start `zenith-installer.exe`. It looks for your "Zenith with friends" folder automatically; if needed, click **Change…** to pick it.
2. Drop `.zmod` or `.zip` files onto the window, or click **Choose files…**.
3. Read what it reports, then click **Install**.

- **Take out**: select a mod in the list and click to remove it from `Game`.
- **Put them in again**: reinstall mods that are waiting.
- **Clear**: forget the dropped files without installing them.

## Command line

```sh
zenith-installer --into FOLDER --no-window FILE...   # install .zmod or .zip files
zenith-installer --into FOLDER --list                # list installed and waiting packs
zenith-installer --into FOLDER --take-out SUM        # remove a pack by checksum
zenith-installer --into FOLDER --make-way            # remove all packs and remember them
zenith-installer --into FOLDER --put-back            # reinstall remembered packs
```

Progress goes to stderr. Stdout prints one line of JSON (`{"in": [...], "waiting": [...]}`, `{"out": N}` for `--make-way`, or `{"problem": "..."}` with exit code 1).

## Build

The download is built from this repository. The commit is written beside it.

Requires Rust 1.100.1 (`rust-toolchain.toml`) and a C compiler for zlib (`libz-sys`).

```sh
cargo build --release
cargo test
```

## More

- Folder layout and merging rules: [docs/installer.md](docs/installer.md)
- Pack format: [docs/formats/pack.md](docs/formats/pack.md)
- Licence: [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT). Third-party notices: [NOTICE.md](NOTICE.md).
- Not affiliated with or endorsed by Electronic Arts or Criterion Games.
