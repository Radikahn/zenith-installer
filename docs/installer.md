# The installer

`zenith-installer` is the small free program with which a player puts [packs](formats/pack.md) into their game. It only works on the copy that "Zenith with friends" made: a folder with `Base`, the unchanged game, and `Game`, the one that's played. `zenith-install` does the work.

## The window

Started with a click, or with files dropped on it, it opens a window. From top to bottom: the folder, with "Change…"; the mods in it, with "Take out" for the one that's chosen, and "Put them in again" if some wait; a field that says what was dropped, whether it fits, and what its maker says, set in and under a heading of its own; "Clear" and "Install"; a bar and a sentence. Files can be dropped anywhere in it, and what's dropped one after the other adds up until somebody presses one of the two.

- **It looks for the folder by itself:** around the program, where it was the last time, then in `Zenith` beside the program and in the person's own folder. What somebody chooses is written into `%LOCALAPPDATA%\Zenith Installer\folder.txt`.
- **The copy is only open while something is done to it.** So "Zenith with friends" can call the command line while a window is open. Two at the same moment: the second one is told that the first is at work.
- **"Stop" works until it's decided what happens,** and so does closing the window. After that the button is off and the rest is finished. The bar says how far that is.
- What it shows and does is in `src/screen.rs` and works on every system, so tests can use it. `src/window.rs` is the part for Windows, with nothing but what Windows brings along.

## What it does with the folder

- **`Base` is only read.** Most files of `Game` are the same file under a second name, so nothing is ever written into a file that's there: what's new is written beside it and then takes its name.
- **What comes out doesn't depend on the order of what somebody did.** Each file is worked out from what it was before the first pack, and from the packs that should be in, in their order. So any of them can go again, and when the last one has gone, `Game` is byte for byte as "Zenith with friends" left it.
- **It can be stopped at any moment,** by a power cut too. First everything is made ready. Then `going.json` says what's going to happen, and whoever finds that file finishes it first. A test stops after each single change to the disk.
- **What it needs is in `Own/added-mods`:** the packs, a list (`record.json`), and each file as it was before (`before/`). "Zenith with friends" never deletes `Own`. In `Game` there's only `.zenith-added`, with a number that's in the list too.

**"Zenith with friends" can make `Game` anew without asking,** and it does if it finds our files in there. So at each start:

| `Game` | Then |
|---|---|
| has the mark that the list knows | Nothing is looked at yet. Before something changes, the files that it's about are |
| has none, or another one, and our files are now as "Zenith with friends" left them, or as in `Base` | What we did is forgotten, and all packs wait to be put in again. A change that was stopped halfway isn't finished either: it was for the other `Game` |
| still has some of ours, and the others are as they were left | The same, but it's remembered which are ours |
| has files that are neither | It says: start "Zenith with friends" once more, then this |

**Nothing is read that needn't be.** A file whose size and time are those that we know counts as unchanged. It's read, and its sum taken, before it's written over or taken from our folder.

**Windows holds new files for a moment,** because its virus scanner looks at them. So whatever can't be renamed or deleted is tried again for two seconds. If it's an error then, the work stays decided, and the next click or start goes on with it.

**A file that's marked as read-only can't be replaced on Windows.** That's said before anything is decided, with the name of the file. The program doesn't take the mark away itself, because `Base` has the same file.

A file counts as left by "Zenith with friends" if it has the sum in `Game/.mw12/record.json`, where that program writes down what it made, or else the one of `Base`.

## With other mods in it

A pack is made for the unchanged game, and is held against that first, as everywhere. What it makes there is then merged with what's in `Game`:

- **Texts and the game's objects** are put together field by field. What only one of the two changed is that one's. Where both set the same thing, the pack's counts, and the player is told.
- **A picture, a model, a shader** belongs to one of them. If both change it, the pack stays out and it says why, with the name of the other one. If what's there differs from the pack's only where it's the unchanged game's, nothing is lost and the pack goes in.
- **A model that only had its bones repaired** and that another mod has taken out stays out, and the rest of the pack goes in. Zenith makes such repairs in each car that it writes, even for a new paint.
- **The game's one state machine** can't be merged yet. So a pack with a screen of its own doesn't go in where another mod has one, and "Zenith with friends" has some.
- **What everybody on a server needs the same is refused:** what's solid in the city, and how cars drive. The list is in `crates/zenith-install/src/ground.rs`.

## What somebody drops

A pack, or a zip with packs in it. Both go by what's in them and not by their name. Out of a zip only files that end in `.zmod` are looked at, none of it is unpacked to the disk, and there's a limit to how many and how large. Zenith's own servers have files that are called packs too and are something else (`ZMPPACK`). It says so if somebody drops one.

## The command line

```sh
zenith-installer --into FOLDER --no-window FILE...   # puts these in
zenith-installer --into FOLDER --list
zenith-installer --into FOLDER --take-out SUM
zenith-installer --into FOLDER --make-way            # takes all out and remembers them
zenith-installer --into FOLDER --put-back            # and puts them in again
```

One line of JSON is the answer, and what's being done goes to the errors' output. `--make-way` gives `{"out": 2}`, all others `{"in": […], "waiting": […]}`, each with its title, version, maker and sum, and those that wait with `why` if there's a reason. `refused` and `notes` come with it if there are any. If something is in the way: `{"problem": "one sentence"}` and exit 1. With `"changed": true` beside it, somebody else has changed our files. Then no file of `Game` was touched and all packs wait, so the caller can make `Game` anew and call `--put-back`.
