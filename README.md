# Zenith Installer

A small program for Windows. It puts mods (`.zmod` files, or `.zip` files with some in them) into your Need for Speed: Most Wanted (2012, PC), takes them out again, and brings the original game back.

It never goes online, never runs scripts from mods, and cannot build mods or packs.

## Get it (Windows 10 or 11, 64-bit)

1. Download `Zenith-Installer.zip` from [Releases](https://github.com/Radikahn/zenith-installer/releases) and extract it.
2. Check it if you like: `certutil -hashfile Zenith-Installer.zip SHA256` in a terminal has to print the checksum that's written beside the download.
3. Windows may warn you the first time, because the program has no paid signature: **More info**, then **Run anyway**. Do that only if the checksum was right. With Smart App Control on, Windows 11 may refuse it altogether.

## Window

1. Close the game and start `zenith-installer.exe`. It looks for your game. If it finds none, or the wrong one, click **Change…** and choose the folder with `NFS13.exe` in it.
2. Drop `.zmod` or `.zip` files onto the window, or click **Choose files…**.
3. Read what it says, then click **Install**. Start the game as always.

- **Restore original game**: takes all mods out and brings back the original of every file that they changed.
- **Take out**: select a mod in the list and click to remove only that one.
- **Put them in again**: reinstall mods that are waiting.
- **Clear**: forget the dropped files without installing them.

Good to know:

- **Your game isn't copied, it's changed.** The original of every changed file is kept in `Zenith originals` in the game's folder. Don't delete that folder while mods are in.
- **Take your mods out before you play online.**
- If Windows only lets an administrator change your game's folder, the program asks whether to start again as administrator. In that window, use **Choose files…**: Windows may not let you drop files onto it.
- After an update or a repair by the store, start this once more. It says what happened to your mods.
- A folder that "Zenith with friends" made works too. Mods go into its `Game`, and `Base` is never changed.

## Command line

```sh
zenith-installer --into FOLDER --no-window FILE...   # install .zmod or .zip files
zenith-installer --into FOLDER --list                # list installed and waiting packs
zenith-installer --into FOLDER --take-out SUM        # remove a pack by checksum
zenith-installer --into FOLDER --make-way            # remove all packs and remember them
zenith-installer --into FOLDER --put-back            # reinstall remembered packs
zenith-installer --into FOLDER --restore             # bring the original game back
```

Progress goes to stderr. Stdout prints one line of JSON, such as `{"in": [...], "waiting": [...]}`, or `{"problem": "..."}` with exit code 1. [All answers](docs/installer.md#the-command-line).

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
