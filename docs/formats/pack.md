# Packs

A pack is a finished mod in one file, to give away. It says what changes in the player's own game, and holds no byte of that game. Applied to the unchanged game, it gives the modified bundle files byte for byte.

**Form 1.** `zenith-pack` reads and applies packs, to the unchanged game or [over other packs](#applying-several-packs-together). It knows no recipe and makes none: Zenith does, from a mod that's finished. This form can still change, and until it's settled a pack is for trying on the computer that it was made on. The name of the file ends in `.zmod`.

## The file

Everything is little endian.

| At | | |
|---|---|---|
| 0x00 | 8 bytes | `89 5A 50 4B 0D 0A 1A 0A`. As with a PNG, a transfer that takes it for text spoils these, and one sees it at once |
| 0x08 | u32 | the form, 1. A reader that doesn't know the number says that a newer one is needed |
| 0x0C | 32 bytes | SHA-256 of everything behind it. It finds a damaged download. It proves nothing about who made the pack |
| 0x2C | u32, u32 | the size of the list, packed and unpacked |
| 0x34 | | the list: JSON, packed with zlib. Then our own bytes in blocks, each packed for itself, in the order of the list, and each used by exactly one resource. After the last one the file ends |

The list has these parts. **A field that the reader doesn't know is an error,** because it would otherwise apply half a mod.

| Part | What |
|---|---|
| `about` | Title, what it's about, author, version, licence, `credits` (what, by whom, under which licence), and the title and the sentence of each mod in it. All of it is **what the maker says**, and is shown as that |
| `game` | The version that it was built for, such as `1.5.0.0`. One pack is for one version, because the same mod gives other files in another |
| `blocks` | The size of each block of our bytes, packed and unpacked |
| `originals` | Each resource of the game that's changed, copied or taken out: its type and [its sum](#sums) |
| `made` | Each new resource: its type, and how it's made. One that goes into 178 files is here once |
| `files` | By path: which places get which of `made`, what has to be there before, and which places are emptied. A new file also has [what it says about itself](#a-new-files-frame) |

A place is a stream and an ID. The same changes with the same title, author and so on give the same bytes on every computer: no time, no path, no name of the computer or of who sat at it.

### A new file's frame

`"new": {"streams": ["UI", "SOUND", "", ""], "default": "0100000000895634"}`. A bundle says more about itself than which resources are in it, but in the game's own packed ones nearly all of it follows from two things (*verified*: every bundle of 1.0.0.0 and 1.5.0.0 was looked at, and only the three `SHADERS` files have another flag):

| What | In a pack |
|---|---|
| The names of its four streams | `streams`. A name has to be one of the seven that the game has: `UI`, `SOUND`, `GRAPHICS`, `SOUNDGLOBAL`, `PHYSICS`, `NAV`, `GAMEDATA`, each at most once. A stream has a name exactly if something is in it. If none has one, everything is in the first |
| The object that the game starts with, in the first stream: the screen, in the file of a screen | `default`, and it has to be an object (0x15) that the pack puts there |
| Flags | Aren't in a pack. 1 (packed) always, 8 (several streams) if a stream has a name, 0x20 (a default resource) if there's one |
| Something behind the resources | Isn't in a pack either. No packed bundle of 1.0.0.0 except `SHADERS.BNDL` has trailing data; in 1.5.0.0 some hundred have, and what it is there isn't known |

A changed file keeps the frame that the game's has.

## How a resource is made

| Way | For | What the pack has |
|---|---|---|
| `copy` | One that the game has elsewhere, such as what a new screen needs beside it | From which file, stream and ID |
| `fields` | An object (0x15) that the game has, changed or copied | Steps in their order: *set* this field, *insert* an element here, *remove* that one. A new element can be "a copy of that one, but …" |
| `texts` | A list of texts (0x201) | The number and the new text, or "the text with this number in that language" |
| `bytes` | All others, and whatever the ways above can't say | Pieces: so many bytes from there in that original, so many of ours |

- **A field goes by the hash of its name and an element by its own number,** `0x…[0x655d3f5f=9000512].0x…`, without names. So reading needs no list of names, and two packs that change the same screen can go together later.
- **The types that an object is read and changed with** are those of the files that its originals name. The same object can lie in files with other types, so the pack names one that has what's needed, and two if none has all of it.
- **Values are those of `Types::from_json`,** choices by their number and types by their ID. Whole numbers and texts are exact, and a fraction is the shortest number that gives the same 32 bits.
- **`fields` and `texts` don't depend on where things lie,** so they stay small, and nothing of the game's layout is in them.
- **The table of what a resource points at** is a part like its data and its graphics, 16 bytes for each line: the ID, the place in the data with the highest bit set for a handle, and four zeros. So pieces can be taken from it too.

**A third kind of piece is a stretch of an original with some bytes changed:** `{"changed": {"of": 3, "part": "graphics", "at": 0, "size": 900}, "bytes": 180}`. Without it, a table with a change in each line would put the game's own bytes between two changes into the pack, because each row of them is too short to be a piece.

- **What the pack has for it,** as the next of its own bytes: a bit for each byte of the stretch, the lowest first, filled up to whole bytes, and then the bytes that come there, in their order. So a pack has where something is changed and what it becomes, and nothing of what was there.
- **Each stretch is said in one way.** At least one byte is changed, none from behind the end, there are as many bytes as bits that are set, and none of them is what's there already. Everything else is an error.

**A widget (0x70) has one more part that pieces can come from,** `"part": "widget"`: its JSON text without blanks outside of its strings, with its length in front, at least one 0 behind it, and zeros up to a multiple of 16. Numbers and signs stay as the game has them: nothing is read as a value and written again, because another program could print it in another way.

- **Only from a widget into a widget:** both have the type 0x70, and the original's text has to be a JSON object or list as a whole. A script has the same type and no such part.

**In the graphics of a model (0x05) such a piece may only make bytes 0,** and only if the original lies in a car's file, `VEHICLES/VEH_…`. This supports clearing references to bones that no car has in modified car files.

- The byte before has to be 48 or more, which no bone is. Where the original has 0xFFFF, both bytes become 0 or neither. It's looked at in what comes out, and all the rest of the model has to be as it was, but for the materials it names.
- **What a stranger can do with it:** bend or spoil how a car looks, because any byte of 48 or more in its graphics can become 0, and not only bones. `zenith-pack` can't tell them apart: that takes the layout of the shader.
- **Why that leads nowhere:** the graphics of a model are vertices and indices of 16 bits and nothing else. In an index, a byte that becomes 0 makes a smaller number, which still is a corner of the same mesh. 0xFFFF is no index but ends a row of triangles, and half of it would be a large one, so that has its own rule. In a vertex, no number becomes infinite or none by it, as reckoned from how they're stored, not tried in the game.

**A fourth kind of piece may come later:** one that *adds* a repeating pattern of at most 8 bytes to a piece of the original. It isn't in the code, and a reader of this form refuses it.

**Which program packs the bytes** matters only for reproducibility: `flate2` with `miniz_oxide`, both at the versions in `Cargo.lock`, at the best level. A reader takes any zlib.

### Sums

Each original has one SHA-256, over its type, the lengths of its blocks, its data, its imports and its graphics. Nothing smaller has one: **the sum of a single number gives the number away,** because one can try them all. For the same reason an original with fewer than 32 bytes that aren't 0 has only its size and no sum. A larger one can't be guessed as a whole.

Numbers that name something are in the pack as they are: IDs, the numbers of texts and of elements, hashes of fields. Without them nothing could be found.

## What a pack may hold

`zenith-pack` knows no recipe, so it goes by the kind of resource. It's an allowlist in [`kind.rs`](../../crates/zenith-pack/src/kind.rs), and any other kind is an error:

| It may | Kinds |
|---|---|
| Change, make, copy and take out | Objects (0x15), texts (0x201), files as JSON (0x70), pictures (0x01), materials (0x02), shaders (0x53), programs for the graphics chip (0x08), letters (0x30). The state machine (0x501), as far as [the rule](#whats-sold-separately) lets it |
| The same, but of a model (0x05) only what it points at | A material can be repointed on one of the game's models. All its other bytes have to be those of one original, and the table keeps its lines and their places: only the IDs may be others. In a car's file, [missing bones](#how-a-resource-is-made) may become 0 too |
| Copy as they are, and take out | What a new screen or material brings along: types (0x14), sounds (0x81), tables of colours (0x52), and the four kinds of states that belong to a material (0x03, 0x04, 0x06, 0x07) |

### Programs

Nothing in a pack is ever run by the installer. What the game runs of it are programs for the graphics chip (shaders).

**A script in Lua is refused in this form.** The game runs it, and a script can open files, start programs and load a Windows library if its object gives it `io` or `package`; no reader can prove that it doesn't. `zenith-pack` refuses a text file (0x70) that isn't JSON, and anything of type 0x74. **The game's own scripts get no more to do than they have:** which script an object is for (`LuaAsset`), which functions of the game that one gets (`LuaHooks`) and which libraries of Lua (`LuaModules`, `LuaModulesIncluded`) stay as they were. In a new object they're as in the original that it's made from, and without one they're empty. The JSON of a widget has the same fields as its object, so the last three may not stand in one from a pack, at any depth. A new object may use a script of the game that stands beside it.

**Reading a pack doesn't look for scripts.** `Pack::read` refuses the type 0x74, and takes a text file (0x70) whatever is in it: only `Fit::of`, with a game, looks whether it's JSON and what an object says about scripts. So nobody may say "no script in it" of a pack that was only read, or that doesn't fit. `Pack::scripts` finds those that are all the pack's own bytes without a game, for whoever wants to say it early. Finding none there proves nothing.

Programs for the graphics chip run on the GPU, where there are no files and no network.

### What's sold separately

Who has what is between the player and the game. **`zenith-pack` refuses,** by what comes out and not by how the pack says it, so no way of making a resource gets around it. The rule is in one place, [`zenith_formats::sold`](../../crates/zenith-formats/src/sold/mod.rs). It goes by names alone. Nobody has looked into such an object of the game to write it, and its tests make up types that only have such names.

1. **Any change to the list of cars** (0x105). It says which pack a car belongs to, and no allowed mod needs it.
2. **An object about owning or buying,** changed, new or taken out: a type with `Entitlement`, `Nucleus`, `GamePack`, `GameUnlock`, `Livery`, `Dlc`, `RolloutConfig` or `Thankyou` in its name, or that starts with `Genesys.Gen.Store`. `GameUnlock` is among them because one that asks for nothing would give a car to everybody. The same for such a part of another object.
3. **An object whose type has no name that can be read,** changed or new. Nobody can tell then whether it's one of those. Types themselves can't be changed or added either. **One type has no name and is let in:** `0x01000000FFFFFFF8`, a number and a list of any objects, in which the game has all its races among other things. It says nothing itself, so what's in it is judged one by one, and there too an object without a name is refused.
4. **A field that says it,** in any object: the pack of an event (`0x2e1d66c7`) and those called `Entitlement…` have the value from before. In something new they're empty, or say that it belongs to the game itself.
5. **A copy of what's sold separately,** whole or in pieces, whatever the copy says of itself afterwards: nothing is taken from an object that says it belongs to another pack than the game, or that has to do with owning, and nothing out of the files of a car that isn't the game's own. Such an original may only be the source of what goes into its own place.
6. **A new way to it.** No ID and no number of a sold car, event or pack may come out in a place that didn't have it before. That goes for objects, for the JSON of a widget, for numbers and IDs inside texts, and for what a material or another resource points at. Numbers under 10,000 only count where the field is one for numbers of the database.
7. **A condition about it,** a text with `IsEntitledTo`, `Is…Purchasable` or `GamePack`: each stands in its element as before, or the whole element is gone. In files with the same as JSON, such words are there as often as before, and one with such a word can't be taken out, not even together with its object. An element is known by its own number, so one that only moved in its list is still the same.
8. **A state that asks,** in the state machine (0x501). By words in the name and the label of what it does, and in all its values, because many only say there what they ask: whether somebody owns, bought or unlocked something, or is signed in or online. Such a state stays whole. So does each way into it, each exit of it, and each exit with which a state around it passes on the answer. What states do, their first values, the networks, and every state that the game uses stay as well. Where all others lead is the mod's business, and a state that the game doesn't use can become anything but one that asks and is led to. Taking the state machine out is refused.

What nobody can tell, such as an object that can't be read, is an error too.

## A pack comes from a stranger

**What isn't checked.** The bytes of a picture, a material, a shader, a font and a program for the graphics chip go to the game as they stand in the pack, because `zenith-pack` can't read them. So a broken pack can crash the game, by accident or on purpose, and nobody can promise that a crash is the worst that comes of it. What it points at has to lie within the resource, and that's all that's known. Whoever applies a pack trusts its maker that far.

What it can read, it reads once and whole before the game gets it, and refuses what it can't: objects, texts, JSON and the state machine, if a pack puts them together from bytes. In JSON, a name that stands twice in one object is an error, because the game may take the first where a reader of ours takes the last. In the last, nothing may lead to a state or an entry that isn't there. They have to be laid out as the game does it, so nothing can stand behind the end either.

All of this is checked before memory is taken for it or anything is written, and each has a test with a broken pack:

| What | At most |
|---|---|
| The file | 512 MB |
| The list | 16 MB unpacked. Texts in `about` have 200 letters and one line, a description 4,000 and as many lines as it likes. [Nothing in them may be hidden](#what-nobody-sees) |
| A block, or a resource that's made | 256 MB, as in a bundle. All blocks together 1 GB, all resources 4 GB. What `fields` and `texts` give is only known when they're made, so it's counted on the way |
| Originals, resources, files | 100,000 each, none twice, and 1,000,000 places |
| Originals together | 1 GB, unpacked. Each one's size is held against the game before it's unpacked |
| Written in all | 16 GB, unpacked |
| Values that come into one object | 4,000,000 |
| Steps inside each other | 8 |
| Values inside each other, and steps of a path | 128, a list and its element counting as two |

- **Unpacking stops at the size that the list says,** so a small file can't fill the memory. A piece has to lie within its original, and ours have to be used up exactly. An original, a resource or a block that nothing uses is an error: nothing can lie in a pack that nobody is told of.
- **A path** has only A to Z, a to z, 0 to 9, `_`, `-`, `.` and `/`, and ends in `.BNDL`. No `..`, no empty part, none that starts or ends with a dot, no folder with a dot in it, no drive, none of the names that Windows keeps for itself (`CON`, `NUL`, `COM1` …), no two that differ only in capitals. The game has no such folder, and one called `A.BNDL` would stand in the way of the bundle. So the program, `NFS13.par` and a `.dll` can't be named at all.
- **A changed file has to be there already,** a bundle of the game. **A new one is called by a number:** `UI/SCREENS2/<number>.BNDL`, the same with `_TRANSITIONS`, and `UI/FONTS/<number>.BNDL`. It must not be there yet.
- **All of it is worked out before anything is written,** and then only into an empty folder outside of the game.

### What nobody sees

A person reads what a pack says about itself, and so does any tool that helps them. Whatever is invisible has no place there. So these signs are an error in `about`:

- control characters, and those that turn the direction of what follows (U+202A to U+202E, U+2066 to U+2069 and the like): a title could look like another with them.
- Signs that look like nothing or like a blank, such as U+200B, U+2060, U+FEFF, U+00AD and U+3164, and the whole block from U+E0000 on, in which one can write unseen. The flags of England, Scotland and Wales are made with that block, so they can't be in there.
- Signs that join two letters (U+200C, U+200D) or choose how one looks (U+FE00 to U+FE0F), where they mean nothing: at the start, behind a blank or an English letter, or more than one of a kind in a row. Where Persian, Hindi, Japanese and emoji need them, they may stand.

**The same holds for every error of `zenith-pack`.** Names out of the list can stand in one, such as a field that nobody knows. Such a sign is written out there, as `\u{200b}`, a new line too, and an error ends after 1,000 letters.

**What can be seen can still be a sentence.** The metadata fields (`about`) come from the pack's author and are untrusted text. File names for new files are numeric; names for changed files are capped to 80 safe characters before checking against a game. Names quoted in errors are capped to 80 characters (200 for nested messages).

### When it doesn't fit

The player reads one line for each file that's in the way, and that nothing was written:

| When | What they read |
|---|---|
| Another version | "this pack is for version 1.0.0.0 of the game, and yours is 1.5.0.0. Nothing was written" |
| An original isn't as expected, and the game's folder has `.mw12` or `zenith` in it | "`<file>`: this file isn't as in the unchanged game. There are mods in this game already. Take them out first. Nothing was written" |
| The same, without them | "… Either another mod has changed it, or it's from another version. Let the store that you have the game from check its files, and try again. Nothing was written" |
| A file isn't there | "`<file>`: your game doesn't have this file, and the pack needs it. Nothing was written" |
| A new file is there already | "`<file>`: the pack brings this file, and your game has one there already. Nothing was written" |

## Applying several packs together

[`Fit::over`](../../crates/zenith-pack/src/over.rs) merges packs over a game that already has other mods in it, as described in [the installer documentation](../installer.md).

## Not in this form

Files that aren't bundles, a pack for both versions, a mod's own settings, a signature.
