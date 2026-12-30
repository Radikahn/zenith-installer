# The installer

`zenith-installer` is the small free program with which a player puts [packs](formats/pack.md) into their game. `zenith-install` does the work. There are two kinds of places for them:

- **The copy that "Zenith with friends" made,** which is Zenith's program for playing together and isn't open: a folder with `Base`, the unchanged game, and `Game`, the one that's played. Most of this page is about that one.
- **[Somebody's own game](#in-somebodys-own-game),** as its store put it there, with `NFS13.exe` right in the folder. Nothing is copied.

A folder that could be both is a copy.

## The window

Started with a click, or with files dropped on it, it opens a window. From top to bottom: the folder, with "Change…"; the mods in it, with "Take out" for the one that's chosen, and "Put them in again" if some wait, and in somebody's own game "Restore original game"; a field that says what was dropped, whether it fits, and what its maker says, set in and under a heading of its own; "Clear" and "Install"; a bar and a sentence. Files can be dropped anywhere in it, and what's dropped one after the other adds up until somebody presses one of the two.

- **It looks for the folder by itself:** around the program, where it was the last time, then in `Zenith` beside the program and in the person's own folder, and then where stores put games (`zenith-find`). If there's more than one of those, it names them and nobody picks one for the person. What somebody chooses is written into `%LOCALAPPDATA%\Zenith Installer\folder.txt`.
- **The game is only open while something is done to it.** So "Zenith with friends" can call the command line while a window is open, and in somebody's own game nothing of ours lies there because a window shows it. Two at the same moment: the second one is told that the first is at work.
- **Before the first mod goes into somebody's own game,** it says once what that means, and that the mods should come out before playing online. "Restore original game" asks too, and says how many mods go. Afterwards the field has what `--restore` answers.
- **How much room a mod takes is said when it's dropped,** a little more than less: the originals of what it changes, twice the size of the mod.
- **Only an administrator may write in some games' folders.** That shows when something is to go in or out. Then it asks, and starts itself once more with `--window --into FOLDER FILE…`: what the other one has to know is in that line and in no file. As administrator this program writes nowhere but in the game's folder, so `folder.txt` is written before that. If it still can't write then, more rights are no help, and it names what else can be in the way. Windows is known for keeping files from the Explorer away from a window with more rights. Ours asks for them (`ChangeWindowMessageFilterEx`), but nobody has tried that on Windows yet, so there it only speaks of "Choose files…". That takes what dropping takes: several files at once, zips too, and one after the other.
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

## In somebody's own game

Nothing is copied but the packs. What's different from a copy:

- **The original of each changed file is kept,** in the folder `Zenith originals` inside of the game's. The file gets a second name there, so it takes no room. On a disk that can't do that, it's a copy. What's unchanged is then the game as it lies there, with those originals in the place of ours.
- **"Original" means as it was before the first mod.** If somebody had changed files by hand before that, those come back.
- **Our folder goes with the last mod,** and so does the mark. Whoever only looks (`--list`) writes nothing at all, not even a lock.
- **There's little room for more on a car.** That needs Zenith's library, and a `dinput8.dll` in there can be anybody's. So whatever adds something to a car is refused, and that's so until the other way was seen in the game: to count what it has room for by itself, for all mods together, and to keep some of it free. The installer can do that already, and it's switched off: [the reckoning](formats/pack.md#a-cars-models). In 1.0.0.0 that would be enough for everything that mods may add to one car. In 1.5.0.0 it would be enough for a badge on most cars, and for hardly a wheel of the maker's own, which takes 25 to 45 places. So wheels of the maker's own are for the copy with Zenith's library.
- **What everybody on a server needs the same is refused,** because this is the game that somebody also goes online with. And packs can only name the game's data, so its programs and `Core` are never touched.
- **A game that Zenith built is refused** (`.mw12/record.json` in it): its files aren't the original ones.

**`--restore` brings the original game back.** It takes all mods out, and looks at each file that they changed:

| The file is | Then |
|---|---|
| what we made of it, and the original that we kept has the right sum | The original goes back, with its old time. A file that the game never had goes |
| the original already, because the store repaired the game | Nothing |
| gone | The original comes back |
| something else: an update, or a change by hand. Nobody can tell the two apart | It's left as it is and named |
| what we made of it, but the original is damaged or gone | It's left as it is and named. A damaged original never goes back |
| one that the game never had, and that somebody has changed since | The same. No store repairs that one, so whoever reads it hears that they can delete it |

What happens is written down before the first file changes, so a stop at any moment is finished by the next start. If somebody has deleted `before/` in between, each file that's still the original is kept again before it's replaced. If every file is right in the end, nothing of ours is left. If one was left alone, `Zenith originals` stays with the original that we have, and `READ ME.txt` in it says why. No pack may change that file, until it's the original again or until somebody deletes our folder. Then the files count as the original as they are.

**Without restoring,** a store's repair only means that the mods wait and can be put in again. If a file is something else than we left, nothing goes in or out before the original was restored.

**The mark,** `.zenith-added` beside `NFS13.exe`, is there as long as a file isn't the original. In a copy it's only a number. Here it's a list, because somebody can delete our folder:

```json
{
  "form": 1,
  "files": {
    "UI/A.BNDL": { "original": { "sha256": "…", "size": 1234 }, "ours": [{ "sha256": "…", "size": 1240 }] },
    "UI/FONTS/1.BNDL": { "original": null, "ours": [{ "sha256": "…", "size": 99 }] }
  },
  "folders": ["UI/FONTS"]
}
```

`original` is `null` if the game has no such file. `ours` has two while something changes. `folders` are those that we made. If the mark is there and our folder isn't, `--restore` takes away what the game never had and names every other file that isn't the original. After the store's repair all of them are, and the mark goes. Until then nothing goes in. The same goes if only the list in our folder is gone, but then the originals in it still help. A change that was stopped isn't gone on with then: nobody knows which mods it was about.

**Whether a game has something of ours in it,** `zenith_find::has_added_mods` says: the mark is there, or `Zenith originals/before`. Such a game isn't the unchanged one, and mods are made from that. So Zenith asks for the original game before it builds a mod or makes a pack (`zenith_find::why_no_mod_from` has the sentence). "Zenith with friends" is built without that crate and has both names in its own code.

**Rights:** some games lie where only an administrator may write. It shows when our folder is made, before anything else. Then the answer has `"rights": true`.

## With other mods in it

A pack is made for the unchanged game, and is held against that first, as everywhere. What it makes there is then merged with what's in `Game`:

- **Texts and the game's objects** are put together field by field. What only one of the two changed is that one's. Where both set the same thing, the pack's counts, and the player is told.
- **A picture, a model, a shader** belongs to one of them. If both change it, the pack stays out and it says why, with the name of the other one. If what's there differs from the pack's only where it's the unchanged game's, nothing is lost and the pack goes in.
- **The list of a car's parts** leads to its wheels and to everything else on it. The mods of "Zenith with friends" put something of their own into it, for the wheels that one can choose in the garage. On most cars they also lead one part elsewhere, the body, for the liveries. If the first is one stretch in the middle, and none of the parts that lead elsewhere is one of the pack's, a pack's wheels go in: they're the car's own from then on, and the ones to choose from stay, and so do the liveries. If another mod has changed the list in any other way, such as with other wheels, the pack stays out and says so.
- **A model that only had its bones repaired** and that another mod has taken out stays out, and the rest of the pack goes in. Zenith makes such repairs in each car that it writes, even for a new paint.
- **The game's one state machine,** which says what screen comes next, is put together state by state. So several mods can each bring a screen. Two that lead the same menu item or button to different places don't go together, and nobody wins: one of the two screens would be left without a way to it. The same goes if one takes away a way that the other needs, or if the game has no room for all.
- **All packs together add at most 100 parts and pictures to one car.** The game has a fixed number of places for what's to be seen of all cars, and waits for good when it finds too few. The one that would be too much stays out, with the names of the others. In a copy, a pack that adds anything to a car, pictures too, needs Zenith's library, `dinput8.dll`, which makes that number larger: the game alone has six places left with its own cars. The installer also counts the files of the copy itself, with the packs that are in, before anything of a car gets more: twelve of its largest cars at once, each with wheels to choose from. If that's more than the library's 5,461 places, the pack stays out and it says so. [The reckoning](formats/pack.md#a-cars-models).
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
zenith-installer --into FOLDER --restore             # only in somebody's own game: all out, and the original back
```

One line of JSON is the answer, and what's being done goes to the errors' output. `--make-way` gives `{"out": 2}`, all others `{"in": […], "waiting": […]}`, each with its title, version, maker and sum, and those that wait with `why` if there's a reason. `refused` and `notes` come with it if there are any. If something is in the way: `{"problem": "one sentence"}` and exit 1. With `"changed": true` beside it, somebody else has changed our files. Then no file of `Game` was touched and all packs wait, so the caller can make `Game` anew and call `--put-back`.

In somebody's own game, `changed` means that `--restore` comes first. That one answers `{"out": 2, "restored": […], "removed": […], "left": [{"file": …, "why": …}]}`: how many mods were in, the files that are the original again, those that the game never had, and those that weren't touched. A file that was the original already isn't named. `--list` has `"halfway": true` there if a change is under way or was stopped, and `notes` for whatever else somebody should know.
