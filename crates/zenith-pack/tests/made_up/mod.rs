//! A game that's made up by code, and a small writer of packs. The names of its types only look like the game's.

// Each test program has its own copy of this, and none needs all of it.
#![allow(dead_code)]

#[path = "../../../zenith-formats/tests/common/states.rs"]
pub mod states;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zenith_find::GAME_PROGRAM;
use zenith_formats::genesys::{Field, Native, OBJECT, STRING, Storage, Struct, Type, Types, UNIQUE_ID, Value};
use zenith_formats::sold::THE_GAME;
use zenith_formats::states::{Links, StateMachine, Way};
use zenith_formats::texts::Texts;
use zenith_formats::vehicles::{Layout, Vehicle, VehicleList};
use zenith_formats::{Bundle, DatabaseId, Import, NameHash, Resource, ResourceId, ResourceType as Kind};
use zenith_pack::{
    About, Block, Change, FORM, Fit, Game, List, MAGIC, Made, Original, Pack, Piece, Problem, Put, sum_of,
};

/// What a player reads of anything that another game or another version may have.
pub const UNKNOWN: &str = "this isn't laid out as the game has it. Maybe it's made for another game, or for another \
                           version of this one";
pub const ONE: &str = "UI/ONE.BNDL";
pub const TWO: &str = "UI/TWO.BNDL";
pub const TEXTS: &str = "UI/TEXTS.BNDL";
pub const EVENTS: &str = "EVENTS.BNDL";
pub const CARS: &str = "VEHICLES/VEHICLELIST.BNDL";
pub const FREE_CAR: &str = "VEHICLES/VEH_60001_HI.BNDL";
pub const SOLD_CAR: &str = "VEHICLES/VEH_70001_HI.BNDL";

pub const FREE: u32 = 60_001;
pub const SOLD: u32 = 70_001;

pub const PICTURE: ResourceId = ResourceId(0x501);
pub const MATERIAL: ResourceId = ResourceId(0x502);
pub const WIDGET: ResourceId = ResourceId(0x503);
pub const SCRIPT: ResourceId = ResourceId(0x504);
pub const SMALL: ResourceId = ResourceId(0x505);
pub const PANEL: ResourceId = ResourceId(0x506);
pub const ENGLISH: ResourceId = ResourceId(0x511);
pub const GERMAN: ResourceId = ResourceId(0x512);
pub const FREE_PAINT: ResourceId = ResourceId(0x521);
pub const SOLD_PAINT: ResourceId = ResourceId(0x522);
pub const CAR_LIST: ResourceId = ResourceId(0x523);
pub const STATES: ResourceId = ResourceId(0x524);

pub fn screen() -> ResourceId {
    DatabaseId::new(50_002).into()
}
pub fn free_event() -> ResourceId {
    DatabaseId::new(50_003).into()
}
pub fn sold_event() -> ResourceId {
    DatabaseId::new(50_004).into()
}
pub fn unlock() -> ResourceId {
    DatabaseId::new(50_005).into()
}
pub fn nameless() -> ResourceId {
    DatabaseId::new(50_006).into()
}
/// What an object says that has a script.
pub fn scripted() -> ResourceId {
    DatabaseId::new(50_007).into()
}

/// What has a list of plain numbers.
pub fn curve() -> ResourceId {
    DatabaseId::new(50_009).into()
}

/// What has a list of keys, each with its time, and none with a number of its own.
pub fn timeline() -> ResourceId {
    DatabaseId::new(50_010).into()
}

const INT: ResourceId = ResourceId(0x10);
const FLOAT: ResourceId = ResourceId(0x11);
const CHAR: ResourceId = ResourceId(0x13);
const EVENT: ResourceId = ResourceId(0x0100_0000_0000_0001);
const SCREEN: ResourceId = ResourceId(0x0100_0000_0000_0002);
const PART: ResourceId = ResourceId(0x0100_0000_0000_0003);
const NAMELESS: ResourceId = ResourceId(0x0100_0000_0000_0004);
const UNLOCK: ResourceId = ResourceId(0x0100_0000_0000_0005);
const SCRIPTED: ResourceId = ResourceId(0x0100_0000_0000_0006);
const CURVE: ResourceId = ResourceId(0x0100_0000_0000_0007);
const TIMELINE: ResourceId = ResourceId(0x0100_0000_0000_0008);
const KEY: ResourceId = ResourceId(0x0100_0000_0000_0009);
const PACK: NameHash = NameHash(0x2E1D_66C7);

fn all_types() -> Vec<Type> {
    let base = Type::new(OBJECT, Native::Object, 12, 2).named("Genesys.Object");
    let own = Field::new("GameChangerID", INT, 12, 4);
    let object = |id, size| Type::new(id, Native::Object, size, 2).based_on(&base);
    let text = Type::new(STRING, Native::Struct, 8, 2).with_fields(vec![
        Field::new("Characters", CHAR, 0, 1).stored(Storage::TEXT).counted_by(1),
        Field::new("Length", INT, 4, 4),
    ]);
    let event = vec![own.clone(), Field::new(PACK, INT, 16, 4), Field::new("Laps", INT, 20, 4)];
    let part = vec![own.clone(), Field::new("Condition", STRING, 16, 8), Field::new("Car", UNIQUE_ID, 24, 4)];
    let screen = vec![
        own.clone(),
        Field::new("Title", STRING, 16, 8),
        Field::new("Parts", PART, 24, 4).stored(Storage::LIST_OF_POINTERS).counted_by(3),
        Field::new("PartsCount", INT, 28, 4),
        Field::new("LuaModules", STRING, 32, 8),
    ];
    let scripted = vec![
        own.clone(),
        Field::new("LuaAsset", INT, 16, 4),
        Field::new("LuaHooks", STRING, 20, 8),
        Field::new("LuaModules", STRING, 28, 8),
        Field::new("Volume", INT, 36, 4),
    ];
    let curve = vec![
        own.clone(),
        Field::new("Points", FLOAT, 16, 4).stored(Storage::LIST).counted_by(2),
        Field::new("PointsCount", INT, 20, 4),
        Field::new("About", STRING, 24, 8),
    ];
    let timeline = vec![
        own.clone(),
        Field::new("Keys", KEY, 16, 8).stored(Storage::LIST).counted_by(2),
        Field::new("KeysCount", INT, 20, 4),
    ];
    let key = vec![Field::new("Time", FLOAT, 0, 4), Field::new("Value", FLOAT, 4, 4)];
    vec![
        Type::new(INT, Native::Integer, 4, 2),
        Type::new(FLOAT, Native::Float, 4, 2),
        Type::new(UNIQUE_ID, Native::Unsigned, 4, 2),
        Type::new(CHAR, Native::Character, 1, 0),
        object(EVENT, 24).named("Made.Up.Event").with_fields(event),
        object(PART, 28).named("Made.Up.Part").with_fields(part),
        object(SCREEN, 40).named("Made.Up.Screen").with_fields(screen),
        object(SCRIPTED, 40).named("Made.Up.ScreenScript").with_fields(scripted),
        object(CURVE, 32).named("Made.Up.Curve").with_fields(curve),
        object(TIMELINE, 24).named("Made.Up.Timeline").with_fields(timeline),
        Type::new(KEY, Native::Struct, 8, 2).named("Made.Up.Key").with_fields(key),
        object(NAMELESS, 16).with_fields(vec![own.clone()]),
        object(UNLOCK, 16).named("Made.Up.GameUnlock").with_fields(vec![own]),
        text,
        base,
    ]
}

pub fn types() -> Types {
    all_types().into_iter().collect()
}

pub fn object(id: ResourceId, value: &Struct) -> Resource {
    let mut resource = Resource::new(id, Kind::GENESYS_OBJECT, "");
    types().write(value, &mut resource).unwrap();
    resource
}

fn new(ty: ResourceId, number: i64) -> Struct {
    let mut object = types().empty(ty).unwrap();
    object.set_field("GameChangerID", number).unwrap();
    object
}

pub fn part(number: i64, condition: &str, car: u32) -> Struct {
    let mut object = new(PART, number);
    object.set_field("Condition", condition).unwrap();
    object.set_field("Car", i64::from(car)).unwrap();
    object
}

pub fn a_screen(parts: impl IntoIterator<Item = Struct>) -> Struct {
    let mut object = new(SCREEN, 50_002);
    object.set_field("Title", "A title that the game has").unwrap();
    object.set_field("LuaModules", "string").unwrap();
    object.set_field("Parts", parts.into_iter().map(Value::from).collect::<Vec<_>>()).unwrap();
    object
}

pub fn the_screen() -> Struct {
    a_screen([part(11, "", FREE), part(12, "Bucket.IsEntitledTo", 0), part(13, "Bucket.IsNight", SOLD)])
}

pub fn event(number: i64, pack: u32) -> Struct {
    let mut object = new(EVENT, number);
    object.set_field(PACK, i64::from(pack)).unwrap();
    object.set_field("Laps", 3i64).unwrap();
    object
}

pub fn a_scripted(asset: i64, hooks: &str) -> Struct {
    let mut object = new(SCRIPTED, 50_007);
    object.set_field("LuaAsset", asset).unwrap();
    object.set_field("LuaHooks", hooks).unwrap();
    object
}

pub fn a_curve(number: i64, points: &[f32], about: &str) -> Struct {
    let mut object = new(CURVE, number);
    object.set_field("Points", points.iter().map(|point| Value::from(*point)).collect::<Vec<_>>()).unwrap();
    object.set_field("About", about).unwrap();
    object
}

pub fn a_timeline(keys: &[(f32, f32)]) -> Struct {
    let keys = keys.iter().map(|(time, value)| {
        let mut key = types().empty(KEY).unwrap();
        key.set_field("Time", *time).unwrap();
        key.set_field("Value", *value).unwrap();
        Value::from(key)
    });
    let mut object = new(TIMELINE, 50_010);
    object.set_field("Keys", keys.collect::<Vec<_>>()).unwrap();
    object
}

pub fn picture(id: ResourceId, shade: u8) -> Resource {
    Resource::new(id, Kind::TEXTURE, vec![shade; 32]).with_graphics(vec![shade; 200])
}

pub fn material(texture: ResourceId) -> Resource {
    Resource::new(MATERIAL, Kind::MATERIAL, vec![7; 32]).with_imports([Import::handle(texture, 16)])
}

/// A model whose corners all hang on this bone. There's none above 47.
pub fn panel(bone: u8, material: ResourceId) -> Resource {
    let corners = [vec![7; 60], vec![bone; 4]].concat();
    Resource::new(PANEL, Kind::RENDERABLE, vec![6; 48])
        .with_imports([Import::handle(material, 16)])
        .with_graphics(corners)
}

pub fn text_file(id: ResourceId, text: &str) -> Resource {
    let data = [&(text.len() as u32).to_le_bytes(), text.as_bytes(), &[0; 3]].concat();
    Resource::new(id, Kind::TEXT_FILE, data)
}

pub fn texts(id: ResourceId, language: u32, entries: &[(u32, &str)]) -> Resource {
    let mut texts = Texts::new(language);
    for (number, text) in entries {
        texts.add(*number, text).unwrap();
    }
    Resource::new(id, Kind::LANGUAGE, texts.to_bytes().unwrap())
}

pub fn bundle(resources: impl IntoIterator<Item = Resource>) -> Bundle {
    let mut bundle = Bundle::new();
    for resource in resources {
        bundle.add(resource).unwrap();
    }
    bundle
}

fn with_types(resources: impl IntoIterator<Item = Resource>) -> Bundle {
    bundle(all_types().iter().map(Type::to_resource).chain(resources))
}

pub fn car_list(rows: &[(u32, u32)]) -> Resource {
    let mut list = VehicleList::new(Layout::Later);
    for (id, game_pack_id) in rows {
        // The reader tells the layout of later versions by the acceleration.
        list.add(Vehicle { id: *id, game_pack_id: *game_pack_id, acceleration: 3.5, ..Vehicle::default() }).unwrap();
    }
    Resource::new(CAR_LIST, Kind::VEHICLE_LIST, list.to_bytes().unwrap())
}

/// A program that says this version of itself, and has nothing else in it.
fn program([a, b, c, d]: [u16; 4]) -> Vec<u8> {
    let mark = [0xBD, 0x04, 0xEF, 0xFE, 0, 0, 1, 0];
    [0; 9].into_iter().chain(mark).chain([b, a, d, c].into_iter().flat_map(u16::to_le_bytes)).collect()
}

pub struct Player {
    pub folder: TempDir,
}

/// Somebody who has the unchanged game.
pub fn player() -> Player {
    let player = Player { folder: tempfile::tempdir().unwrap() };
    let widget = text_file(WIDGET, r#"{"Text": "a widget of the game, with enough in it"}"#);
    let script = text_file(SCRIPT, "print('a script of the game, with enough in it')");
    let small = Resource::new(SMALL, Kind::TEXTURE, vec![1; 8]);
    let paint = |id, shade| Resource::new(id, Kind::TEXTURE, vec![shade; 64]);
    let states = resource_of(&the_states());
    let scripted = object(scripted(), &a_scripted(50_008, "Pause"));
    let screens =
        [object(screen(), &the_screen()), scripted, picture(PICTURE, 5), material(PICTURE), widget, script, small];
    player.put(ONE, &with_types(screens));
    player.put(TWO, &with_types([picture(PICTURE, 5), object(nameless(), &new(NAMELESS, 50_006)), states]));
    let english = texts(ENGLISH, 0, &[(1, "one of the game's texts"), (2, "and another one of them")]);
    player.put(TEXTS, &bundle([english, texts(GERMAN, 1, &[(1, "ein Text des Spiels"), (2, "und noch ein Text")])]));
    player.put(
        EVENTS,
        &with_types([
            object(free_event(), &event(50_003, THE_GAME)),
            object(sold_event(), &event(50_004, 70_000)),
            object(unlock(), &new(UNLOCK, 50_005)),
        ]),
    );
    player.put(CARS, &bundle([car_list(&[(FREE, THE_GAME), (SOLD, 70_000)])]));
    player.put(FREE_CAR, &bundle([paint(FREE_PAINT, 8), panel(60, MATERIAL)]));
    player.put(SOLD_CAR, &bundle([paint(SOLD_PAINT, 9)]));
    player.with_version([1, 0, 0, 0])
}

impl Player {
    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn root(&self) -> PathBuf {
        self.path("game")
    }

    pub fn put(&self, name: &str, bundle: &Bundle) {
        let path = self.root().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        bundle.write(path).unwrap();
    }

    pub fn with_version(self, version: [u16; 4]) -> Self {
        fs::write(self.root().join(GAME_PROGRAM), program(version)).unwrap();
        self
    }

    pub fn game(&self) -> Game {
        Game::open(&self.root()).unwrap()
    }

    pub fn bundle(&self, name: &str) -> Bundle {
        Bundle::read(self.root().join(name)).unwrap()
    }

    pub fn resource(&self, name: &str, id: ResourceId) -> Resource {
        self.bundle(name).require(id).unwrap().clone()
    }

    /// How a pack names something of the game.
    pub fn original(&self, file: &str, id: ResourceId) -> Original {
        let resource = self.resource(file, id);
        let sum = sum_of(&resource).unwrap();
        Original { kind: resource.kind(), file: file.into(), stream: 0, id, size: sum.size, sum: sum.sum }
    }

    /// Applies it, and gives back the folder with what came out.
    pub fn apply(&self, pack: &Pack) -> PathBuf {
        let game = self.game();
        let fit = Fit::of(pack, &game).map_err(|problems| said(&problems)).unwrap();
        let out = self.path("out");
        fs::create_dir(&out).unwrap();
        fit.write(&out, |_| Ok(())).unwrap();
        out
    }

    /// Why it doesn't fit.
    pub fn refuses(&self, pack: &Pack) -> String {
        match Fit::of(pack, &self.game()) {
            Ok(_) => panic!("it fits"),
            Err(problems) => said(&problems),
        }
    }
}

pub fn said(problems: &[Problem]) -> String {
    problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
}

/// A pack that changes nothing yet.
pub fn list() -> List {
    List {
        about: About { title: "Made up".into(), author: "Somebody".into(), version: "1".into(), ..About::default() },
        game: "1.0.0.0".into(),
        blocks: vec![],
        originals: vec![],
        made: vec![],
        files: vec![],
    }
}

pub fn change(path: &str, put: Vec<Put>) -> Change {
    Change { path: path.into(), new: None, put, take_out: vec![] }
}

pub fn put(id: ResourceId, was: Option<usize>, made: usize) -> Put {
    Put { stream: 0, id, was, made }
}

/// A pack that puts one thing into one place of the game. Whatever is there before comes behind `originals`.
pub fn one(player: &Player, path: &str, id: ResourceId, originals: Vec<Original>, made: Made) -> List {
    let was = player.bundle(path).get(id).is_some().then(|| player.original(path, id));
    let mut list = List { originals, made: vec![made], ..list() };
    let was = was.map(|was| match list.originals.iter().position(|known| *known == was) {
        Some(known) => known,
        None => {
            list.originals.push(was);
            list.originals.len() - 1
        }
    });
    list.files = vec![change(path, vec![put(id, was, 0)])];
    list
}

fn pack(data: &[u8]) -> Vec<u8> {
    let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    packer.write_all(data).unwrap();
    packer.finish().unwrap()
}

/// The file with this list. The sizes of the blocks are put into it.
pub fn file(mut list: List, blocks: &[&[u8]]) -> Vec<u8> {
    let packed: Vec<_> = blocks.iter().map(|block| pack(block)).collect();
    let sizes = blocks.iter().zip(&packed);
    list.blocks =
        sizes.map(|(block, packed)| Block { packed: packed.len() as u32, size: block.len() as u32 }).collect();
    let form = list.form();
    let file = file_of(&serde_json::to_value(list).unwrap(), &packed.concat());
    with_form(form, &file[0x2C..])
}

/// The file with whatever somebody claims to be a list, and what lies behind it.
pub fn file_of(list: &Json, behind: &[u8]) -> Vec<u8> {
    let list = serde_json::to_vec(list).unwrap();
    let packed = pack(&list);
    let sizes = [packed.len() as u32, list.len() as u32].map(u32::to_le_bytes).concat();
    with_sum(&[&sizes, &packed, behind].concat())
}

pub fn with_sum(summed: &[u8]) -> Vec<u8> {
    with_form(1, summed)
}

pub fn with_form(form: u32, summed: &[u8]) -> Vec<u8> {
    [&MAGIC[..], &form.to_le_bytes(), Sha256::digest(summed).as_slice(), summed].concat()
}

pub fn read_any(file: Vec<u8>) -> zenith_pack::Result<Pack> {
    Pack::from_bytes_to_try(file, FORM)
}

pub fn read(list: List, blocks: &[&[u8]]) -> Pack {
    read_any(file(list, blocks)).unwrap()
}

pub fn files_in(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(next) = open.pop() {
        for entry in fs::read_dir(next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else {
                found.push(path.strip_prefix(folder).unwrap().to_str().unwrap().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

// ---- the state machine --------------------------------------------------------------------------

/// The made-up one, with enough in the places for new states, and at the fair, to make room for something.
pub fn the_states() -> StateMachine {
    let mut machine = states::made_up();
    for place in [states::TITLE, states::VIDEO] {
        machine.state_mut(place).unwrap().parameters = vec![states::parameter("TEXT", &format!("{place} ").repeat(90))];
    }
    for at in 0..40 {
        let way = states::into(states::TITLE);
        machine.set_exit(states::FAIR, states::VIDEO, states::name(&format!("WAY {at}")), way).unwrap();
    }
    machine
}

pub fn resource_of(machine: &StateMachine) -> Resource {
    Resource::new(STATES, Kind::HSM_DATA, machine.to_bytes().unwrap())
}

/// A pack by somebody who has only this mod, and so starts with the first place.
pub fn of_states(title: &str, change: impl FnOnce(&mut StateMachine)) -> Pack {
    let data = resource_of(&built(change)).data().unwrap().to_vec();
    let ours = vec![Piece::Ours { ours: data.len() as u32 }];
    let made = Made::Bytes { kind: Kind::HSM_DATA, block: Some(0), data: ours, imports: vec![], graphics: vec![] };
    let mut list = one(&player(), TWO, STATES, vec![], made);
    list.about.title = title.into();
    read(list, &[&data])
}

pub fn built(change: impl FnOnce(&mut StateMachine)) -> StateMachine {
    let mut machine = the_states();
    change(&mut machine);
    // As a build leaves it: no larger than the game's.
    let unused: Vec<_> = Links::new(&machine).unused().iter().map(|state| state.number).collect();
    machine.no_larger(the_states().to_bytes().unwrap().len(), unused).unwrap();
    machine
}

pub fn a_screen_called(called: &'static str) -> Pack {
    of_states(called, |machine| add_screen(machine, called))
}

pub fn add_screen(machine: &mut StateMachine, called: &str) {
    let new = machine.one_like(states::ITEMS, states::TITLE, called, &[].into()).unwrap();
    machine.take_over(states::TITLE, new).unwrap();
    machine.set_exit(states::MENU, states::ITEMS, states::name(called), states::into(states::TITLE)).unwrap();
    machine.set_exit(states::MENU, states::TITLE, states::name("BACK"), states::into(states::ITEMS)).unwrap();
}

pub fn leading(network: u32, state: u32, exit: &'static str, way: Way) -> Pack {
    of_states(exit, |machine| drop(machine.set_exit(network, state, states::name(exit), way).unwrap()))
}
