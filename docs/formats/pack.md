# Packs

A pack is a finished mod in one file, to give away. It says what changes in the player's own game, and holds no byte of that game. Applied to the unchanged game, it gives the modified bundle files byte for byte.

`zenith-pack` reads and applies packs, to the unchanged game or [over other packs](#applying-several-packs-together). It knows no recipe and makes none: Zenith does, from a mod that's finished. The name of the file ends in `.zmod`.

## Forms

| Form | What it can say | State |
|---|---|---|
| 1 | Everything on this page that isn't marked with another form | **Fixed** since the first public installer, 28 December 2026. What it refuses is fixed too: something unknown in form 1 is refused and never guessed. That's about a pack by itself. Whether two packs go together, a later program can judge more strictly |
| 2 | Also [a car's models](#a-cars-models): [parts that move](#parts-that-move), some of the maker's own, and which is drawn when and where | **Fixed** since 28 December 2026. The same goes for what it refuses as for form 1. A pack of form 2 needs an installer that's newer than the first one, and the first one says so |

- **A pack has the lowest form that says all of it.** One with nothing of form 2 in it is form 1, byte for byte as before form 2 was there, and whoever has the first installer can use it.
- **What a pack needs follows from what's in its list,** and is decided in one place, `List::form`. The reader asks the same place, and refuses a pack that says a higher or a lower form than it needs. A new field doesn't compile until its form is said there, and `tests/form_1.rs` has a list of form 1 written out that has to stay as it is.
- **Only a form that's given out is read.** `GIVEN_OUT` says the newest one, and `FORM` the newest one that's understood. Both are 2 now, and the second goes up first, while somebody works on the next form. `Pack::read` takes nothing above the first, and says of such a pack what it says of one that it has never heard of: that it needs a newer program. Whoever works on the next form calls `Pack::read_to_try` and says the number. This crate asks nobody else for it, no variable and no file, so nobody can be talked into opening it.
- **A form is given out when `GIVEN_OUT` goes up.** Its date comes into this table with that change. From then on it stays as it is, and whatever is new after form 2 is form 3.
- **A program that doesn't know the form** says that it needs a newer one. The first installer says no more than that. From form 2 on it also says where one gets it.

## The file

Everything is little endian.

| At | | |
|---|---|---|
| 0x00 | 8 bytes | `89 5A 50 4B 0D 0A 1A 0A`. As with a PNG, a transfer that takes it for text spoils these, and one sees it at once |
| 0x08 | u32 | [the form](#forms), 1 or 2. It stands before the sum, because a later form may have another |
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
| `moved` (form 2) | [Parts of a car's model that move](#parts-that-move) | Which model, which of its parts, and how far |
| `model` (form 2) | [A part of a car](#a-cars-models) that's the maker's own | Pieces, as with `bytes` |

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

**A model of the maker's own** ([form 2](#a-cars-models)) is read whole by `zenith-pack` (`model.rs`) before the game has it. Zenith makes such a pack of a mod that puts a wheel of the maker's own on a car. This is what's looked at:

- **One form,** the one that Zenith writes. Each place in the file follows from the counts before it, so nothing overlaps, nothing is left over, and nothing is repaired. What's filled up has to be zeros.
- **Every index** leads to a corner of its own mesh. **Every bone** is below 48. **Every number** is one, and none is larger than 65504. No corner faces nowhere.
- **The box around each mesh isn't turned, and it and the ball around all of it** have every corner in them, to a centimetre: the game leaves out what they say isn't in the picture.
- **How a corner is stored** is taken from the player's own game, by the shader of the mesh's material. If that doesn't come out even with what's there, it's refused.
- **At most** 64 meshes and 1,000,000 indices for each, and 32 MB for the graphics chip for all models of a pack together. No memory is taken for what a model says about itself.
- **The list of which model is drawn when** (0x51) has at most 8 models and shows only what it has. It has at most 7 states, and exactly as many distances, but no more than 5. *Looked up*: in all cars of 1.0.0.0 and 1.5.0.0 it's 1 and 1, 3 and 3, 4 and 4, 5 and 5, or 7 and 5.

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

**The state machine** (0x501) is one resource for the whole game, and every pack with a screen of its own changes it. One that's larger than the game's is refused before it's read, also from a pack by itself: the game has no room for it. Each pack holds it as it's made from the unchanged one, with its new states in places that the game doesn't use, and always in the first of them. So a state's number in a pack says nothing about where it will be: what goes in later gets other places, and nothing else in a pack may count on that number. Two packs with the same exit name at the same item of a menu don't go together, so a name with something of one's own in it is better than `NEW`.

**In an object, a list that both changed** goes together if everything that the game had in it is still there in both, once and in its order. What's new keeps its place between those, and where both put something at the same place, what was there first comes first. So two packs with an item each in the same menu go together, wherever in it they put them. Where something was taken out or moved, or where two elements would have the same number, they don't. Nor do they if both changed the same element without a number and one of them added something: then nobody can tell whether it's still the same element at that place.

- **A list that ascends has to stay so.** The keys of a curve are elements without a number of their own, by their time, and one in the wrong place would spoil the curve without a word. So if the elements ascend in a field with a fraction in all three, and not in what comes of them, the two don't go together. 1.5.0.0 has thousands of such lists (*looked up*: 1,487 of `ModulatingDoubleValue`, the gears of 142 gearboxes, the hours of all 25 `EnvironmentTimeline`). Which field gives the order isn't written anywhere, so if two ascend, both have to.
- **Whole numbers don't count for that.** They ascend by chance: in 15 of the game's menus, the numbers of the items' texts do.
- **What this can't see:** a field somewhere else that names an element by its *place* in the list. None is known, and each mod that puts something into the middle has that risk by itself already.

## Parts that move

A car's brakes move in or out with a wheel of another width. Each corner of them is the game's then, and still no row of bytes is. So a pack says only what happened, and the player's game has the rest:

`{"way": "moved", "of": 4, "meshes": [0, 2], "by": [-40, 0, 0]}`

| Part | What | Refused |
|---|---|---|
| `of` | The original: a model (0x05) in the file of a car, `VEHICLES/VEH_…` | Anything else |
| `meshes` | The parts of it that are in the new one, by their places from the front, from 0 on | None, one twice, another order, and one that the model doesn't have |
| `by` | For each axis, by how many of the file's own steps every corner of them moves. One is 10 m / 32767, about 0.3 mm | More or fewer than three, a fraction, what 16 bits don't hold, and a corner that would come out beyond what they hold |

What comes out has the parts one after the other, laid out as Zenith does it, each with the material of the original's. Two things are made anew:

- **The box around each part and the ball around all of them,** measured from the corners as they're stored. Two programs do that, the one that makes packs and `zenith-pack` from a pack, and both have to calculate the same to the last bit. So it's only `+ - * /`, a square root and rounding, in a fixed order.
- **A bone that no car has becomes 0 where it moves nothing,** as in each car that Zenith writes.

How a part's corners are stored follows from its material in the same file: that names its shader, and the shader its layout, both wherever the game has them.

*Verified* with 1.5.0.0: with 17 wheel designs of Zenith's on all 93 cars, each of the 11,767 models with moved brakes comes out as Zenith builds it, byte for byte.

## A car's models

*Form 2.* A wheel of somebody's own is four kinds of things in a car's file, and each is looked at in its own way:

| What | How it's said | What has to be true |
|---|---|---|
| The model of a part (0x05) | `model` | It's [read whole](#models). That it's the maker's own stands in the pack and isn't guessed, because a row of numbers in it can be the game's by chance. A model among `bytes` is one of the game's with other materials, as in form 1 |
| What's drawn of a part when (0x51) | `bytes` | It's read whole too, and leads only to models (0x05) in the same file |
| The list of a car's parts (0x106) | `bytes` | It's the one that was there, and only leads elsewhere: the same bytes, the same places, and in each place something of the same kind as before. It can't be taken out |
| What it's painted with | `bytes`, as in form 1 | A model of the maker's own leads only to materials that the same pack puts into the same file. Each of those has exactly one shader, at place 8, and that one exactly one layout, at 156, as everywhere in the game: another one elsewhere in the table would say something that the game doesn't go by. Both are the game's own. A pack that puts anything in their place, wherever, gets no model in |
| A model of the game's, copied, moved, or with other materials | As above, and as in form 1 | In a file that gets any of these, each of its materials is in that file, and wants the same corners as the one that the model had in the game. So the brakes of one car that move don't get into the file of another car that has nothing for them to be made of |

- **Only the file of a car that the game has can get these,** none that's sold separately, and an original of the two new kinds has to come from a car's file.
- **What's new has a number that the car's file doesn't have:** a model of the maker's own, one that moved, what's drawn of a part when, and each material that a model of the maker's own leads to. Under the game's number, all that leads to the game's part would lead to the new one, and another pack that changes the same part couldn't be told from it.
- **A new number is one thing in all of the game.** What's in memory under a number isn't loaded again from the next file, so with two things under one number a car could get a part that was made for something else. So a new model, what's drawn of it when, and a material are looked up in every other file, in the unchanged game and over other packs, and in the rest of the same pack. The same thing under the same number is fine. Zenith makes these numbers from the finished bytes (the car's number, the kind, a CRC-32 of all that the part consists of), so the same number is the same part, whichever version of Zenith made it, up to one chance in four billion. But anybody can write a pack, with whatever numbers they like. What's in a picture doesn't count: a file that's too large gets smaller ones under the same number, and a wrong picture only looks wrong. But whatever a pack of form 2 newly brings into a car's file, a picture and a value too, may not have the number of something **of another kind** anywhere. If a picture is in memory first, whatever leads to the model with that number would get the picture. In the unchanged game 1.5.0.0 none of its 61,529 numbers is of two kinds, so there's no exception.
- **100 new resources for one car's file,** counted in its first stream, which has all that's to be seen of a car. The game keeps those of all loaded cars in one pool with a fixed number of places, and waits for good for a file that finds too few: a race doesn't begin, or the city stops loading. A pack of form 2 with more isn't read, for whichever car. One of form 1 is, because that form stays as it is. But the installer takes no more than 100 for a car **from all packs together**, whatever form they have, and so Zenith makes no pack with more. Zenith's own 17 wheels bring 25 to 45 on the game's cars, and 20 to 33 in the simple file for cars far away.

  *The reckoning, on paper and from the files:* up to twelve different cars can be loaded at once. The largest twelve ask for 2,667 places, with what all cars share, the traffic and all of Zenith's own mods. That's in the worst order: a file needs free places for all that's in it, also for what's there already, so the most are asked for when eleven others are there and the last one has much in common with them. In the order from the largest to the smallest it's 2,649. Each may wear a wheel out of the garage, of at most 101: 1,212. And each may have 100 from packs: 1,200. That's 5,079, and with Zenith's library the pool has 5,461.

  *A copy with many cars that mods have added* can ask for more than 2,667: 3,705 in one with 54 of them. So the installer doesn't trust the 100 alone there. It counts the files of the copy itself, with the packs that are in and the new one: the twelve cars that need the most, each with the largest of its wheels to choose from, and the last with its whole file. If that's more than 5,461, the pack stays out and it says why. That copy comes to 3,774 with its wheels, because its largest cars have none to choose from. With 100 from packs on each of the twelve it's 4,974 at most, and fits [counted from its files, not seen in the game].

  Without Zenith's library the pool has 2,500 places, and the game's own cars can ask for 2,494 of them in version 1.5.0.0, counted the same way. So a copy that has lost the library gets nothing new into a car's file, whatever form the pack has, and no pack of form 2 at all.

  *Somebody's own game* never has the library, so there whatever adds something to a car is refused, and a pack of form 2 too. How much room there is by itself can be counted, and the installer has that already. **It's switched off** (`SEEN_IN` in `crates/zenith-install/src/room.rs`) until it was seen in the game, for each version by itself. It takes the files as they lie there, with whatever somebody else has put into them, together with the originals of those that packs changed, and the new pack. Of the 2,500, **100 stay free**: the count was never held against a game without the library, and with one place too few that game waits for good. In 1.0.0.0 the game's own cars ask for 2,102. So each of them has room for the 100 that packs may add to one car, and all of the largest twelve together for 298. In 1.5.0.0 less than 100 is free before the first pack. The game bears that with its own cars, so what's asked for may be as much as before, and nothing more. That leaves nothing for the 13 cars that make up the most, and between 1 and 29 things for each of the other 80, 9 in the middle [counted from the files, *assumed* for the game]. That the count of 2,494 is the most was looked for with exchanged cars from 144 different starts, and not proved.
- **32 MB for a car's file.** That's the game's room for all pictures and models of one file, and every car after a larger one is torn. It's counted as the game does, each at a multiple of 128 bytes, with what's there already. The models of all cars in a pack may have 32 MB together.
- **What a pack takes out is needed by nothing that stays:** no list, model or material in the file leads there any more.
- **Over other packs, all of it is asked again,** with what those have put there: the room, what each model leads to, and how its corners are stored.
- **Another mod may have put something of its own into the list of a car's parts.** Or it has led some of its places elsewhere, such as the one for the body, so that a livery can be put on it. The pack's change goes together with both if the list is otherwise as in the unchanged game: without one stretch of whole words, in front of a place that leads somewhere, each word is the same, or a pointer to something behind the stretch that moved by its length. Every place is still there, and each one that's new is in the stretch. Those that the pack changes lead where they did, or already where the pack leads them. Then the pack's parts come to their places, wherever those are now, and all else stays as the other mod has it. If the stretch could be at either of two places, they don't go together. Nobody looks at what's in it, but the pack may take out nothing that it leads to. Anything else doesn't go together. **Two packs with other parts for one car** go by the same rule: they go together if each leads other places elsewhere, and not if both lead the same one to something else, as two with wheels do. ([`parts.rs`](../../crates/zenith-pack/src/parts.rs))
- **Nor does a pack harm what another one has brought,** whatever form it has. Two can each be fine by themselves, and the second puts another shader behind the material of the first one's model. So if something in a car's file that isn't the unchanged game's would be read in another way than before, or lead to nothing, the two don't go together.

- **Two shaders want the same corners** if their layouts have the same elements: what each is and which one of those, how it's stored, where, and the size of a corner. Of the 150 layouts that the game has, `zenith-pack` can read 55. The other 95 are for the world, its effects and the screens, and no material of a car leads to one, in either version. A model can't come with such a one. In form 1, a shader or a material with one is in nobody's way.
- **All that's to be seen of a car is in the first stream of its file,** in each of the 197 files of cars in 1.5.0.0 and the 117 in 1.0.0.0. The other three have sounds and values. So in a file whose models change, a pack puts only values and their types into another stream, and no number gets there twice but those of values and types.
- **What takes a place is of the same kind as what was there,** in every file and in form 1 too.

**Not looked at:**

- Whether the bones and the places of a model make sense on this car, and whether it looks like a wheel. A wrong one looks wrong and doesn't end the game.
- A model of the game's that stays as it is, while the pack changes the material under its number. That was so in form 1 already. Whoever makes the pack is told.
- Whether a pack of form 1 brings something into a car's file under a number that is of another kind elsewhere. That form stays as it is.

## Not in any form yet

Files that aren't bundles, a pack for both versions, a mod's own settings, a signature.
