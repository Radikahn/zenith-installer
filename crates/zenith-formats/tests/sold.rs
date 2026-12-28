//! What's sold separately, with types and objects that are made up here and only have such names. Needs no game files.

use std::cell::Cell;

use zenith_formats::genesys::{Field, Native, OBJECT, STRING, Storage, Struct, Type, Types, UNIQUE_ID, Value};
use zenith_formats::sold::{
    IsSold, Lead, Refusal, THE_GAME, is_about_owning, is_the_games, refuse, said_twice, says_so, text_in,
};
use zenith_formats::vehicles::Vehicle;
use zenith_formats::{DatabaseId, Import, NameHash, Resource, ResourceId, ResourceType as Kind};

const INT: ResourceId = ResourceId(0x10);
const CHAR: ResourceId = ResourceId(0x13);
const HANDLE: ResourceId = ResourceId(0x14);
const EVENT: ResourceId = ResourceId(0x0100_0000_0000_0001);
const SCREEN: ResourceId = ResourceId(0x0100_0000_0000_0002);
const PART: ResourceId = ResourceId(0x0100_0000_0000_0003);
const NAMELESS: ResourceId = ResourceId(0x0100_0000_0000_0004);
const UNLOCK: ResourceId = ResourceId(0x0100_0000_0000_0005);
/// The game's list of whatever is in it, which has no name and always this ID.
const LIST: ResourceId = ResourceId(0x0100_0000_FFFF_FFF8);
const PACK: NameHash = NameHash(0x2E1D_66C7);
const SOLD: u32 = 70_001;
const FREE: u32 = 60_001;

fn types() -> Types {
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
        Field::new("Condition", STRING, 16, 8),
        Field::new("Parts", PART, 24, 4).stored(Storage::LIST_OF_POINTERS).counted_by(4),
        Field::new("Picture", HANDLE, 32, 8),
        Field::new("PartsCount", INT, 40, 4),
        Field::new("Unlock", UNLOCK, 44, 24).stored(Storage::POINTER),
    ];
    [
        Type::new(INT, Native::Integer, 4, 2),
        Type::new(UNIQUE_ID, Native::Unsigned, 4, 2),
        Type::new(CHAR, Native::Character, 1, 0),
        Type::new(HANDLE, Native::Handle, 8, 2),
        object(EVENT, 24).named("Made.Up.Event").with_fields(event),
        object(PART, 28).named("Made.Up.Part").with_fields(part),
        object(SCREEN, 48).named("Made.Up.Screen").with_fields(screen),
        object(LIST, 24).with_fields(vec![
            own.clone(),
            Field::new("Item", OBJECT, 16, 4).stored(Storage::LIST_OF_POINTERS).counted_by(2),
            Field::new("ItemCount", INT, 20, 4),
        ]),
        object(NAMELESS, 16).with_fields(vec![own.clone()]),
        object(UNLOCK, 16).named("Made.Up.GameUnlock").with_fields(vec![own]),
        text,
        base,
    ]
    .into_iter()
    .collect()
}

fn made(object: &Struct) -> Resource {
    let mut resource = Resource::new(ResourceId(1), Kind::GENESYS_OBJECT, "");
    types().write(object, &mut resource).unwrap();
    resource
}

fn new(ty: ResourceId, number: i64) -> Struct {
    let mut object = types().empty(ty).unwrap();
    object.set_field("GameChangerID", number).unwrap();
    object
}

fn event(pack: u32) -> Struct {
    let mut object = new(EVENT, 50_001);
    object.set_field(PACK, i64::from(pack)).unwrap();
    object
}

fn part(number: i64, condition: &str, car: u32) -> Struct {
    let mut object = new(PART, number);
    object.set_field("Condition", condition).unwrap();
    object.set_field("Car", i64::from(car)).unwrap();
    object
}

fn screen(parts: impl IntoIterator<Item = Struct>) -> Struct {
    let mut object = new(SCREEN, 50_002);
    object.set_field("Parts", parts.into_iter().map(Value::from).collect::<Vec<_>>()).unwrap();
    object
}

fn is_sold(lead: Lead) -> Result<bool, Refusal> {
    Ok(match lead {
        Lead::Number(number) => number == SOLD,
        Lead::Resource(id) => id == sold(),
    })
}

fn sold() -> ResourceId {
    DatabaseId::new(SOLD).into()
}

fn between(before: Option<&Resource>, after: Option<&Resource>) -> Result<(), String> {
    refuse(before, after, &types(), &is_sold).map_err(|refusal| refusal.to_string())
}

fn change(before: &Struct, after: &Struct) -> Result<(), String> {
    between(Some(&made(before)), Some(&made(after)))
}

fn refused(result: Result<(), String>, why: &str) {
    let message = result.expect_err(why);
    assert!(message.contains(why), "{message:?} doesn't say {why:?}");
}

#[test]
fn names_say_what_is_about_owning() {
    for name in ["A.Entitlement", "GamePackList", "X.GameUnlockSet", "Genesys.Gen.StoreFront", "My.DLC", "CarLivery"] {
        assert!(is_about_owning(name), "{name}");
    }
    for name in ["Genesys.Gen.Vehicle", "Restore", "Made.Up.Screen", "Genesys.Gen.UI.Store"] {
        assert!(!is_about_owning(name), "{name}");
    }
}

#[test]
fn a_row_of_the_car_list_says_whose_it_is() {
    let row = |id, livery_id, game_pack_id| Vehicle { id, livery_id, game_pack_id, ..Vehicle::default() };
    assert!(is_the_games(&row(1, 0, THE_GAME)));
    assert!(is_the_games(&row(1, 0, 0)));
    assert!(!is_the_games(&row(1, 0, 5)));
    assert!(!is_the_games(&row(1, 2, THE_GAME)));
}

#[test]
fn other_changes_are_fine() {
    let old = screen([part(1, "", FREE), part(2, "Bucket.IsRaining", 0)]);
    let mut other = old.clone();
    other.set(&"Parts[0].Condition".parse().unwrap(), "Bucket.IsNight").unwrap();
    other.set(&"Parts[1].Car".parse().unwrap(), i64::from(FREE)).unwrap();
    change(&old, &other).unwrap();
    change(&other, &old).unwrap();
    change(&old, &screen([part(3, "", FREE)])).unwrap();
    let mut laps = event(THE_GAME);
    laps.set_field("Laps", 9i64).unwrap();
    change(&event(THE_GAME), &laps).unwrap();
    between(None, Some(&made(&event(THE_GAME)))).unwrap();
    between(Some(&made(&old)), None).unwrap();
}

#[test]
fn nothing_about_owning_changes() {
    let (one, other) = (new(UNLOCK, 1), new(UNLOCK, 2));
    refused(change(&one, &other), "Made.Up.GameUnlock");
    refused(between(None, Some(&made(&one))), "Made.Up.GameUnlock");
    refused(between(Some(&made(&one)), None), "can't be taken out");
    between(Some(&made(&one)), Some(&made(&one))).unwrap();
    assert!(says_so(&one));

    // Also where it's a part of something else.
    let old = screen([]);
    let mut with = old.clone();
    with.set_field("Unlock", one).unwrap();
    refused(change(&old, &with), "about owning");
    refused(change(&with, &old), "about owning");
    assert!(says_so(&with) && !says_so(&old));
}

#[test]
fn a_type_without_a_name_is_left_alone() {
    refused(change(&new(NAMELESS, 1), &new(NAMELESS, 2)), "has no name");
    refused(between(None, Some(&made(&new(NAMELESS, 1)))), "has no name");
}

/// All races of the game are in one object, and the type of that has no name.
#[test]
fn a_list_of_anything_goes_by_what_is_in_it() {
    let list = |items: Vec<Struct>| {
        let mut list = new(LIST, 50_003);
        list.set_field("Item", items.into_iter().map(Value::from).collect::<Vec<_>>()).unwrap();
        list
    };
    let race = |number: i64, pack: u32, laps: i64| {
        let mut race = event(pack);
        race.set_field("GameChangerID", number).unwrap();
        race.set_field("Laps", laps).unwrap();
        race
    };
    let before = list(vec![race(1, THE_GAME, 3), race(2, SOLD, 3), new(UNLOCK, 3), new(NAMELESS, 4)]);
    let with = |at: usize, item: Struct| {
        let mut items = vec![race(1, THE_GAME, 3), race(2, SOLD, 3), new(UNLOCK, 3), new(NAMELESS, 4)];
        items[at] = item;
        change(&before, &list(items))
    };
    with(0, race(1, THE_GAME, 9)).unwrap();
    refused(with(1, race(2, THE_GAME, 3)), "says what it belongs to");
    refused(with(2, new(UNLOCK, 7)), "about owning");
    refused(with(3, new(NAMELESS, 7)), "has no name");
    refused(with(0, new(NAMELESS, 7)), "has no name");
}

#[test]
fn whom_an_event_belongs_to_stays() {
    refused(change(&event(SOLD), &event(THE_GAME)), "says what it belongs to");
    refused(change(&event(SOLD), &event(0)), "says what it belongs to");
    refused(change(&event(THE_GAME), &event(SOLD)), "belonging to a pack");
    refused(between(None, Some(&made(&event(SOLD)))), "belonging to a pack");
    refused(between(Some(&made(&event(SOLD))), None), "can't be taken out");
    assert!(says_so(&event(SOLD)) && !says_so(&event(THE_GAME)));
}

#[test]
fn a_condition_stays_where_it_is() {
    let asks = "Bucket.IsEntitledTo && Bucket.IsNight";
    let old = screen([part(1, asks, 0), part(2, "", 0)]);
    // Another element before it moves it, and it still stands in its own.
    change(&old, &screen([part(3, "", 0), part(1, asks, 0), part(2, "", 0)])).unwrap();
    // Without the whole element, nobody sees it.
    change(&old, &screen([part(2, "", 0)])).unwrap();
    refused(change(&old, &screen([part(1, "", 0), part(2, "", 0)])), "had the condition");
    refused(change(&old, &screen([part(1, "Bucket.IsNight", 0), part(2, "", 0)])), "had the condition");
    refused(change(&old, &screen([part(1, "", 0), part(2, asks, 0)])), "had the condition");
}

#[test]
fn an_object_with_another_number_is_still_the_same_one() {
    let mut old = screen([]);
    old.set_field("Condition", "Bucket.IsCarPurchasable").unwrap();
    let mut after = old.clone();
    after.set_field("GameChangerID", 50_003i64).unwrap();
    change(&old, &after).unwrap();
    after.set_field("Condition", "").unwrap();
    refused(change(&old, &after), "had the condition");
}

#[test]
fn nothing_new_leads_to_what_is_sold() {
    let old = screen([part(1, "", SOLD), part(2, "", FREE)]);
    // The one that was there can stay.
    change(&old, &screen([part(1, "", SOLD), part(2, "", 0)])).unwrap();
    refused(change(&old, &screen([part(1, "", SOLD), part(2, "", SOLD)])), "leads to 70001");
    refused(change(&old, &screen([part(1, "", SOLD), part(2, "", FREE), part(3, "", SOLD)])), "leads to 70001");
    // In a text, a number or an ID.
    let in_text = |text: &str| change(&old, &screen([part(1, "", SOLD), part(2, text, FREE)]));
    refused(in_text("Go(70001)"), "leads to 70001");
    refused(in_text(&format!("Show {}", sold())), "sold separately");
    in_text("Go(60001)").unwrap();
    // A picture.
    let mut picture = old.clone();
    picture.set_field("Picture", sold()).unwrap();
    refused(change(&old, &picture), "sold separately");
    // An amount isn't a car, but a field for such numbers has no amounts.
    let asked = Cell::new(0);
    let count: &IsSold = &|_| {
        asked.set(asked.get() + 1);
        Ok(false)
    };
    let mut laps = event(THE_GAME);
    laps.set_field("Laps", 70i64).unwrap();
    refuse(None, Some(&made(&laps)), &types(), count).unwrap();
    assert_eq!(asked.get(), 1, "only its own number is that of something");
}

#[test]
fn what_nobody_can_tell_is_refused() {
    let cant: &IsSold = &|lead| Err(Refusal::new(format!("nobody knows {lead}")));
    let error = refuse(None, Some(&made(&screen([part(1, "", FREE)]))), &types(), cant).unwrap_err();
    assert!(error.to_string().contains("nobody knows"));
    // The types aren't there.
    let error = refuse(None, Some(&made(&event(THE_GAME))), &Types::default(), &is_sold).unwrap_err();
    assert!(error.to_string().contains("nobody can tell"), "{error}");
}

#[test]
fn lists_types_and_the_state_machine_stay() {
    let of = |kind, byte: u8| Resource::new(ResourceId(1), kind, vec![byte; 40]);
    for (kind, why) in
        [(Kind::VEHICLE_LIST, "list of cars"), (Kind::GENESYS_TYPE, "a type"), (Kind::HSM_DATA, "state machine")]
    {
        refused(between(Some(&of(kind, 1)), Some(&of(kind, 2))), why);
        refused(between(None, Some(&of(kind, 2))), why);
        between(Some(&of(kind, 1)), Some(&of(kind, 1))).unwrap();
    }
    refused(between(Some(&of(Kind::VEHICLE_LIST, 1)), None), "can't be taken out");
    refused(between(Some(&of(Kind::HSM_DATA, 1)), None), "can't be taken out");
    between(Some(&of(Kind::TEXTURE, 1)), None).unwrap();
    let ty = |name| types().named(name).unwrap().to_resource();
    refused(between(Some(&ty("Made.Up.GameUnlock")), None), "Made.Up.GameUnlock");
    between(Some(&ty("Made.Up.Event")), None).unwrap();
    refused(between(Some(&of(Kind::TEXTURE, 1)), Some(&of(Kind::MATERIAL, 1))), "would be a");
}

fn text(text: &str) -> Resource {
    let data = [&(text.len() as u32).to_le_bytes(), text.as_bytes(), &[0; 5]].concat();
    Resource::new(ResourceId(1), Kind::TEXT_FILE, data)
}

#[test]
fn widgets_have_the_same_rules() {
    let old = text(r#"{"GameChangerID": 9, "Visible": "Bucket.IsEntitledTo", "Text": "hello"}"#);
    let other = text(r#"{"GameChangerID": 9, "Visible": "Bucket.IsEntitledTo", "Text": "bye"}"#);
    between(Some(&old), Some(&other)).unwrap();
    refused(between(Some(&old), Some(&text(r#"{"GameChangerID": 9, "Text": "hello"}"#))), "less often");
    refused(between(Some(&old), None), "can't be taken out");
    between(Some(&text(r#"{"Text": "hello"}"#)), None).unwrap();
    // The word is there as often, but where nobody asks it.
    let moved = text(r#"{"GameChangerID": 9, "Visible": "", "Text": "Bucket.IsEntitledTo"}"#);
    refused(between(Some(&old), Some(&moved)), "had the condition");
    refused(between(None, Some(&text(r#"{"Go": 70001}"#))), "leads to 70001");
    refused(between(None, Some(&text(r#"[{"0x2e1d66c7": 70001}]"#))), "belonging to a pack");
    between(None, Some(&text(r#"[{"0x2e1d66c7": 17127, "Go": 60001}]"#))).unwrap();
}

/// JSON keeps the last one, and the game may take the first.
#[test]
fn a_name_that_stands_twice_hides_nothing() {
    // The first leads to a car that's sold.
    refused(between(None, Some(&text(r#"{"Go": 70001, "Go": 60001}"#))), "\"Go\" twice");
    refused(between(Some(&text(r#"{"Go": 60001}"#)), Some(&text(r#"{"Go": 70001, "Go": 60001}"#))), "\"Go\" twice");
    let hash = NameHash::of("Go");
    for same in [
        r#"{"Parts": {"Go": 70001}, "Text": "a", "Parts": {}}"#.to_owned(),
        r#"{"a": [0, {"b": {"Go": 70001, "Go": null}}, 1.5], "c": -1, "d": true}"#.to_owned(),
        r#"{"Go": 70001, "\u0047o": 60001}"#.to_owned(),
        format!(r#"{{"Go": 70001, "{hash}": 60001}}"#),
        r#"{"two words": 1, "two words": 1}"#.to_owned(),
    ] {
        refused(between(None, Some(&text(&same))), "twice in one object");
    }
    // The same name in others is what every list of elements has.
    let fine = r#"{"Go": 60001, "Parts": [{"Go": 60001}, {"Go": 60001}], "go": 1, "Text": "Go"}"#;
    between(None, Some(&text(fine))).unwrap();
    assert_eq!(said_twice("print('not JSON')"), None);
}

#[test]
fn others_point_at_nothing_new_that_is_sold() {
    let to = |id| Resource::new(ResourceId(1), Kind::MATERIAL, vec![1; 32]).with_imports([Import::handle(id, 16)]);
    let free = to(ResourceId(5));
    refused(between(Some(&free), Some(&to(sold()))), "sold separately");
    refused(between(None, Some(&to(sold()))), "sold separately");
    between(Some(&to(sold())), Some(&free)).unwrap();
}

#[test]
fn a_text_file_has_its_length_and_zeros() {
    assert_eq!(text_in(&[2, 0, 0, 0, b'h', b'i', 0, 0]), Some("hi"));
    assert_eq!(text_in(&[2, 0, 0, 0, b'h', b'i', 0, 1]), None);
    assert_eq!(text_in(&[9, 0, 0, 0, b'h', b'i']), None);
    assert_eq!(text_in(&[1, 0]), None);
}
