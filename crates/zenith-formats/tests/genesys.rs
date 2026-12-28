//! GeneSys, with made-up types and objects. Needs no game files.

use serde_json::json;
use zenith_formats::genesys::{
    Choice, Field, Native, OBJECT, Path, STRING, Storage, Struct, Type, Types, Value, offset_of,
};
use zenith_formats::{Bundle, ErrorKind, Import, NameHash, Names, Resource, ResourceId, ResourceType, Result};

const INT: ResourceId = ResourceId(0x10);
const FLOAT: ResourceId = ResourceId(0x11);
const BYTE: ResourceId = ResourceId(0x12);
const CHAR: ResourceId = ResourceId(0x13);
const HANDLE: ResourceId = ResourceId(0x14);
const COLOUR: ResourceId = ResourceId(0x15);
const VECTOR: ResourceId = ResourceId(0x16);
const SHAPE: ResourceId = ResourceId(0x0100_0000_0000_0001);
const CIRCLE: ResourceId = ResourceId(0x0100_0000_0000_0002);
const WORLD: ResourceId = ResourceId(0x0100_0000_0000_0003);
const PICTURE: ResourceId = ResourceId(0x99);

fn all_types() -> Vec<Type> {
    let base = Type::new(OBJECT, Native::Object, 12, 2).named("Genesys.Object");
    let shape_fields = [Field::new("Name", STRING, 12, 8), Field::new("Colour", COLOUR, 20, 2)];
    let shape = Type::new(SHAPE, Native::Object, 24, 2)
        .named("Shape")
        .with_version(1)
        .based_on(&base)
        .with_fields(shape_fields.to_vec());
    let centre = [Field::new("Centre", VECTOR, 32, 16)];
    let circle = Type::new(CIRCLE, Native::Object, 48, 4)
        .named("Circle")
        .with_version(2)
        .based_on(&shape)
        .with_fields([&shape_fields[..], &centre].concat());
    let world =
        Type::new(WORLD, Native::Object, 52, 2).named("World").with_version(3).based_on(&base).with_fields(vec![
            Field::new("Shapes", SHAPE, 12, 4).stored(Storage::LIST_OF_POINTERS).counted_by(7),
            Field::new("Best", SHAPE, 16, 24).stored(Storage::POINTER),
            Field::new("Scores", INT, 20, 4).stored(Storage::LIST).counted_by(8),
            Field::new("Picture", HANDLE, 24, 8),
            Field::new("First", INT, 32, 4),
            Field::new("Title", STRING, 36, 8),
            Field::new("Dice", BYTE, 47, 1).stored(Storage::ARRAY).with_room_for(3).counted_by(9),
            Field::new("ShapesCount", BYTE, 44, 1),
            Field::new("ScoresCount", BYTE, 45, 1),
            Field::new("DiceCount", BYTE, 46, 1),
        ]);
    let text = Type::new(STRING, Native::Struct, 8, 2).with_fields(vec![
        Field::new("Characters", CHAR, 0, 1).stored(Storage::TEXT).counted_by(1),
        Field::new("Length", INT, 4, 4),
    ]);
    let vector = Type::new(VECTOR, Native::Struct, 16, 4)
        .with_fields(vec![Field::new("Values", FLOAT, 0, 4).stored(Storage::ARRAY).with_room_for(3)]);
    let colour = Type::new(COLOUR, Native::Enumeration, 2, 1)
        .named("Colour")
        .with_fields(vec![Field::choice("Red", 0), Field::choice("Green", 7)]);
    vec![
        base,
        Type::new(INT, Native::Integer, 4, 2),
        Type::new(FLOAT, Native::Float, 4, 2),
        Type::new(BYTE, Native::Unsigned, 1, 0),
        Type::new(CHAR, Native::Character, 1, 0),
        Type::new(HANDLE, Native::Handle, 8, 2),
        colour,
        vector,
        text,
        shape,
        circle,
        world,
    ]
}

fn types() -> Types {
    all_types().into_iter().collect()
}

fn path(text: &str) -> Path {
    text.parse().unwrap()
}

fn floats(values: &[f32]) -> Value {
    values.iter().map(|value| Value::from(*value)).collect::<Vec<_>>().into()
}

fn ints(values: &[i64]) -> Value {
    values.iter().map(|value| Value::from(*value)).collect::<Vec<_>>().into()
}

fn world(types: &Types) -> Struct {
    let (mut circle, mut shape) = (types.empty(CIRCLE).unwrap(), types.empty(SHAPE).unwrap());
    circle.set_field("Name", "round").unwrap();
    let green = Choice::of(types.get(COLOUR).unwrap(), 7);
    circle.set_field("Colour", Value::Choice(green)).unwrap();
    circle.set(&path("Centre.Values"), floats(&[1.5, -2.0, 3.0])).unwrap();
    shape.set_field("Name", "plain").unwrap();
    let mut value = types.empty(WORLD).unwrap();
    value.set_field("Shapes", vec![circle.clone().into(), shape.into()]).unwrap();
    value.set_field("Best", circle).unwrap();
    value.set_field("Scores", ints(&[3, -1])).unwrap();
    value.set_field("Picture", PICTURE).unwrap();
    value.set_field("Title", "A world").unwrap();
    value.set_field("Dice", ints(&[6, 1])).unwrap();
    value
}

fn written(types: &Types, value: &Struct) -> Resource {
    let mut resource = Resource::new(ResourceId(1), ResourceType::GENESYS_OBJECT, "");
    types.write(value, &mut resource).unwrap();
    resource
}

fn with(resource: &Resource, data: impl Into<Vec<u8>>) -> Resource {
    let imports = resource.imports().unwrap().to_vec();
    Resource::new(resource.id(), resource.kind(), data.into()).with_imports(imports)
}

// ---- types -----------------------------------------------------------------------------------

#[test]
fn types_are_read_as_they_were_written() -> Result<()> {
    let mut bundle = Bundle::new();
    for each in all_types() {
        bundle.add(each.to_resource())?;
    }
    let types = Types::of(&Bundle::from_bytes(bundle.to_bytes()?)?)?;
    assert_eq!(types.len(), 12);
    let world = types.named("World")?;
    assert_eq!((world.id(), world.base(), world.version(), world.size()), (WORLD, Some(OBJECT), 3, 52));
    let lengths: Vec<_> = world.fields().iter().filter_map(|field| field.count_field).collect();
    assert_eq!(lengths, [7, 8, 9]);
    assert_eq!(world.visible_fields().len(), 7);
    assert!(world.is_length(world.field("DiceCount").unwrap()));
    assert_eq!(types.named(&INT.to_string())?.to_string(), "type 0x10");
    assert_eq!(types.named("Wrold").unwrap_err().kind(), ErrorKind::Missing);
    Ok(())
}

#[test]
fn types_know_what_they_need() -> Result<()> {
    let types = types();
    let circle = types.named("Circle")?;
    assert!(types.is_based_on(circle, SHAPE) && types.is_based_on(circle, OBJECT));
    assert!(!types.is_based_on(types.named("Shape")?, CIRCLE));
    let needed: Vec<_> = types.needed_by(CIRCLE)?.iter().map(|each| each.id()).collect();
    assert_eq!(needed, [FLOAT, CHAR, INT, COLOUR, VECTOR, OBJECT, STRING, SHAPE, CIRCLE].sorted());
    Ok(())
}

trait Sorted {
    fn sorted(self) -> Vec<ResourceId>;
}

impl<const N: usize> Sorted for [ResourceId; N] {
    fn sorted(mut self) -> Vec<ResourceId> {
        self.sort();
        self.to_vec()
    }
}

#[test]
fn a_type_with_a_bad_name_is_still_a_type() -> Result<()> {
    let resource = all_types()[9].to_resource();
    let mut data = resource.data()?.to_vec();
    let name_at = data.windows(5).position(|each| each == b"Shape").unwrap();
    data[name_at] = 0xFF;
    let bad = with(&resource, data);
    assert!(Type::read(&bad).unwrap_err().to_string().contains("its name can't be read"));
    let (read, warnings) = Type::read_tolerant(&bad)?;
    assert_eq!((read.name(), read.fields().len(), warnings.len()), (None, 2, 1));
    assert_eq!(warnings[0].resource, Some(SHAPE));
    Ok(())
}

#[test]
fn damaged_types_are_refused() {
    let resource = all_types().pop().unwrap().to_resource();
    let good = resource.data().unwrap().to_vec();
    let changed = |at: usize, value: u8| {
        let mut data = good.clone();
        data[at] = value;
        with(&resource, data)
    };
    let kind = |bad: &Resource| Type::read_tolerant(bad).unwrap_err().kind();
    assert_eq!(kind(&changed(0, 3)), ErrorKind::Unsupported); // another version
    assert_eq!(kind(&changed(1, 10)), ErrorKind::Unsupported); // an unknown sort
    assert_eq!(kind(&changed(3, 1)), ErrorKind::Damaged); // more fields than there are
    assert_eq!(kind(&changed(0x1B, 1)), ErrorKind::Damaged); // far too large
    assert_eq!(kind(&changed(0x24 + 8, 1)), ErrorKind::Damaged); // the length in half a field
    assert_eq!(kind(&changed(0x24 + 0x1B, 0b0101)), ErrorKind::Unsupported); // a pointer to a pointer
    assert_eq!(kind(&with(&resource, &good[..0x20])), ErrorKind::Damaged);
}

// ---- objects ---------------------------------------------------------------------------------

#[test]
fn an_object_is_read_as_it_was_written() -> Result<()> {
    let types = types();
    let value = types.read(&written(&types, &world(&types)))?;
    assert_eq!(value, world(&types));
    let shapes = value.field("Shapes")?.list()?;
    let kinds: Vec<_> = shapes.iter().map(|each| each.object().unwrap().ty().to_string()).collect();
    assert_eq!(kinds, ["Circle", "Shape"]);
    let Value::Choice(colour) = shapes[0].object()?.field("Colour")? else { panic!() };
    assert_eq!((colour.value, colour.hash), (7, Some(NameHash::of("Green"))));
    assert_eq!(value.field("Picture")?.reference()?, Some(PICTURE));
    assert_eq!(value.field("Title")?.text()?, "A world");
    assert_eq!(value.fields().len(), 7);
    Ok(())
}

/// Byte for byte: what a field points to follows in the order of the fields, lists last.
#[test]
fn the_layout() -> Result<()> {
    let types = types();
    let mut value = types.empty(WORLD)?;
    value.set_field("Scores", ints(&[5]))?;
    value.set_field("Title", "ab")?;
    value.set_field("Best", types.empty(SHAPE)?)?;
    let resource = written(&types, &value);
    let data = resource.data()?;
    let words: Vec<_> = data.as_chunks().0.iter().map(|word| u32::from_le_bytes(*word)).collect();
    // An empty list of pointers has the address where its elements would be, another one has none.
    assert_eq!(words[..13], [0, 0, 3, 80, 52, 80, 0, 0, 0, 41, 3, 0x0100, 0]);
    let shape = [[0; 8].as_slice(), &[1, 0, 0, 0], &[12, 0, 0, 0], &[1, 0, 0, 0], &[0; 5]].concat();
    assert_eq!(data[52..80], [&shape, b"ab\0".as_slice()].concat());
    assert_eq!(data[80..], [[5, 0, 0, 0].as_slice(), &[0; 12]].concat());
    assert_eq!(resource.imports()?, [Import::handle(WORLD, 0), Import::handle(SHAPE, 52)]);
    Ok(())
}

#[test]
fn lists_grow_and_shrink() -> Result<()> {
    let types = types();
    let before = written(&types, &world(&types));
    let mut value = types.read(&before)?;
    let mut new = value.get(&path("Shapes[0]"))?.clone();
    new.object_mut()?.set_field("Name", "a longer name than before")?;
    new.object_mut()?.set(&path("Centre.Values[0]"), 9.0)?;
    value.insert(&path("Shapes[1]"), new.clone())?;
    value.insert(&path("Shapes[Name=\"plain\"]"), new.clone())?;
    value.insert(&path("Scores"), 7i64)?;
    value.insert(&path("Scores[3]"), 8i64)?;

    let after = written(&types, &value);
    let mut again = types.read(&after)?;
    assert_eq!(again.get(&path("Shapes[1]"))?, &new);
    assert_eq!(again.get(&path("Scores"))?, &ints(&[3, -1, 7, 8]));
    assert_eq!(again.get(&path("Shapes[0].Centre.Values[0]"))?, &1.5.into(), "a clone is independent");
    assert_eq!(after.imports()?.iter().filter(|import| import.id == CIRCLE).count(), 4);

    assert_eq!(again.remove(&path("Shapes[1]"))?, new);
    again.remove(&path("Shapes[1]"))?;
    again.remove(&path("Scores[=7]"))?;
    again.remove(&path("Scores[=8]"))?;
    assert!(written(&types, &again).same_content(&before)?);
    Ok(())
}

#[test]
fn values_are_found_by_path() -> Result<()> {
    let value = world(&types());
    let get = |text: &str| value.get(&path(text));
    assert_eq!(get("Shapes[Name=\"plain\"].Colour")?, &Value::Choice(Choice { value: 0, hash: None }));
    assert_eq!(get("Shapes[Colour=Green].Name")?.text()?, "round");
    assert_eq!(get("0x42657374")?.object()?.field("Name")?.text()?, "round");
    let message = |text: &str| get(text).unwrap_err().to_string();
    assert_eq!(message("Best.Speed"), format!("{}: Circle has no field {}", "Best.Speed", hash("Speed")));
    assert_eq!(message("Shapes[2].Name"), "Shapes[2]: there is no element 2, because the list has 2");
    assert_eq!(message("Shapes.Name"), "Shapes.Name: it's a list, not a struct. Say which element, such as [0]");
    assert!(message("Shapes[Colour=Blue]").contains("none of the 2 elements fits"));
    assert!(message("ShapesCount").contains("is the length of a list, and follows from it"));
    let mut twice = value.clone();
    twice.insert(&path("Scores"), 3i64)?;
    let error = twice.get(&path("Scores[=3]")).unwrap_err().to_string();
    assert!(error.contains("more than one element fits: [0] and [2]. Say which"), "{error}");
    Ok(())
}

#[test]
fn structs_are_found_everywhere_in_an_object() -> Result<()> {
    let types = types();
    let mut value = world(&types);
    let round = |each: &Struct| each.find_field(NameHash::of("Name")) == Some(&"round".into());
    let found = value.find_all(&round);
    let paths: Vec<_> = found.iter().map(|(path, _)| path.clone()).collect();
    assert_eq!(paths, [path("Shapes[0]"), path("Best")]);
    assert_eq!(value.get(&paths[0])?.object()?, found[0].1);
    assert_eq!(value.find_all(&|each| each.ty().id() == WORLD)[0].0, Path::default());
    assert_eq!(value.find_all(&|each| each.ty().id() == VECTOR)[1].0, path("Best.Centre"));

    // An element with a number of its own is found by that, unless another has the same.
    let shape = types.named("Shape")?;
    let numbered = [shape.fields(), &[Field::new("GameChangerID", INT, 24, 4)]].concat();
    let mut types = types.clone();
    types.insert(Type::new(SHAPE, Native::Object, 28, 2).named("Shape").with_fields(numbered));
    let with_number = |number: i64| {
        let mut shape = types.empty(SHAPE).unwrap();
        shape.set_field("GameChangerID", number).unwrap();
        Value::from(shape)
    };
    value.set_field("Shapes", vec![with_number(5), with_number(6), with_number(6)])?;
    let stable = |text: &str| value.stable_path(&path(text)).to_string();
    let list = path("Shapes").to_string();
    assert_eq!(stable("Shapes[0].Name"), format!("{list}[{}=5].Name", hash("GameChangerID")));
    assert_eq!(stable("Shapes[1].Name"), format!("{list}[1].Name"));
    assert_eq!(stable("Scores[1]"), path("Scores[1]").to_string());
    Ok(())
}

#[test]
fn a_field_is_where_the_type_in_the_file_says() -> Result<()> {
    let types = types();
    let object = ResourceId(1);
    let mut resource = Resource::new(object, ResourceType::GENESYS_OBJECT, "");
    types.write(&world(&types), &mut resource)?;
    let file = |world: Option<&Type>| {
        let mut file = Bundle::new();
        file.add(resource.clone()).unwrap();
        world.map(|world| file.add(world.to_resource()).unwrap());
        file
    };
    let first = types.named("World")?;
    assert_eq!(offset_of(&file(Some(first)), object, "First")?, Some(32));
    assert_eq!(offset_of(&file(Some(first)), object, "Second")?, None);
    // A list isn't a value that lies there.
    let error = offset_of(&file(Some(first)), object, "Scores").unwrap_err().to_string();
    assert!(error.contains("World") && error.contains("isn't a plain value"), "{error}");
    // Another version of the type has it elsewhere.
    let mut fields = first.fields().to_vec();
    fields.iter_mut().find(|each| each.hash == NameHash::of("First")).unwrap().offset = 28;
    let later = Type::new(WORLD, Native::Object, 52, 2).named("World").with_fields(fields);
    assert_eq!(offset_of(&file(Some(&later)), object, "First")?, Some(28));
    let error = offset_of(&file(None), object, "First").unwrap_err().to_string();
    assert!(error.contains("isn't in this bundle"), "{error}");
    Ok(())
}

/// As a message shows the name of a field that not everybody knows.
fn hash(name: &str) -> String {
    Names::shipped().portable(NameHash::of(name))
}

#[test]
fn what_does_not_fit_is_refused() {
    let types = types();
    let refused = |place: &str, value: Value| {
        let mut object = world(&types);
        object.set(&path(place), value).unwrap();
        let error = types.to_main(&object).unwrap_err().to_string();
        assert!(error.starts_with("World: "), "{error}");
        error
    };
    let cases: [(&str, Value, &str); 14] = [
        ("Scores", ints(&[0; 256]), "the list has 256 elements, and 255 is the most"),
        ("Dice", ints(&[0; 4]), "the list has 4 elements, and 3 is the most"),
        ("Dice", ints(&[256]), "256 doesn't fit: 0 to 255 does"),
        ("Scores[1]", "two".into(), "it needs a whole number, not a text"),
        ("First", (1i64 << 31).into(), "2147483648 doesn't fit: -2147483648 to 2147483647 does"),
        ("Title", "schön".into(), "Only ASCII"),
        ("Title", Value::Nothing, "it's nothing, not a text"),
        ("Shapes[1]", world(&types).into(), "it needs an object of Shape, not of World"),
        ("Shapes[1]", 5i64.into(), "it's a whole number, not a struct"),
        ("Shapes[0].Centre", types.empty(CIRCLE).unwrap().into(), "not of Circle"),
        ("Shapes[0].Colour", "Blue".into(), "it needs a choice of Colour"),
        ("Shapes[0].Centre.Values", floats(&[1.0; 4]), "the list must have 3 elements, not 4"),
        ("Shapes[0].Centre.Values[2]", 1i64.into(), "it needs a number with a fraction"),
        ("Picture", 5i64.into(), "it needs a reference to a resource, or none"),
    ];
    for (place, value, message) in cases {
        let error = refused(place, value);
        assert!(error.contains(message), "{error}");
        // The message says where, in a form that can be used as a path again.
        let said = error["World: ".len()..].split(": ").next().unwrap();
        assert!(path(said).steps().starts_with(path(place).steps()), "{error}");
    }
}

#[test]
fn an_object_goes_to_a_bundle_with_other_types_only_whole() {
    let (types, mut others) = (types(), types());
    let value = world(&types);
    assert_eq!(others.to_main(&value).unwrap(), types.to_main(&value).unwrap());

    // There the circle has one field more, or one less.
    let circle = types.named("Circle").unwrap();
    let mut fields = circle.fields().to_vec();
    fields.push(Field::new("Speed", FLOAT, 24, 4));
    others.insert(circle.as_ref().clone().with_fields(fields));
    assert!(others.to_main(&value).unwrap_err().to_string().contains("Circle has no field"));
    let foreign = others.empty(CIRCLE).unwrap();
    let mut changed = value.clone();
    changed.set_field("Best", foreign).unwrap();
    let error = types.to_main(&changed).unwrap_err().to_string();
    assert!(error.contains("Circle has no field") && error.contains("in this bundle"), "{error}");

    let without: Types = all_types().into_iter().filter(|each| each.id() != CIRCLE).collect();
    let error = without.to_main(&value).unwrap_err().to_string();
    assert!(error.contains("the bundle doesn't have the type Circle"), "{error}");
}

#[test]
fn another_layout_is_read_only_when_asked_for() -> Result<()> {
    let types = types();
    let good = written(&types, &world(&types));
    let data = good.data()?.to_vec();
    // More zeros at the end, as a tool with another idea of alignment leaves them.
    let longer = with(&good, [&data[..], &[0; 16]].concat());
    let error = types.read(&longer).unwrap_err();
    assert_eq!((error.kind(), error.resource()), (ErrorKind::Unsupported, Some(ResourceId(1))));
    let (value, warnings) = types.read_tolerant(&longer)?;
    assert_eq!((value, warnings.len()), (world(&types), 1));

    // A text without a pointer is empty, whatever its length.
    let mut without_title = data;
    without_title[36..40].fill(0);
    let (value, warnings) = types.read_tolerant(&with(&good, without_title))?;
    assert_eq!((value.field("Title")?.text()?, warnings.len()), ("", 1));
    Ok(())
}

#[test]
fn damaged_objects_are_refused() -> Result<()> {
    let types = types();
    let good = written(&types, &world(&types));
    let data = good.data()?.to_vec();
    for length in 0..data.len() - 16 {
        assert!(types.read(&with(&good, &data[..length])).is_err(), "{length}");
    }
    // Every word once as rubbish. Reading may work, but has to end, and never panics.
    for at in (0..data.len() - 3).step_by(4) {
        for word in [0u32, 1, 48, 0xFFFF_FFFF, 0x7FFF_FFF0] {
            let mut bad = data.clone();
            bad[at..at + 4].copy_from_slice(&word.to_le_bytes());
            let _ = types.read_tolerant(&with(&good, bad));
        }
    }
    let imports = good.imports()?[1..].to_vec();
    let headless = Resource::new(good.id(), good.kind(), data).with_imports(imports);
    assert_eq!(types.read_tolerant(&headless).unwrap_err().kind(), ErrorKind::Damaged);
    let wrong_kind = Resource::new(ResourceId(1), ResourceType::TEXTURE, "");
    assert_eq!(types.read(&wrong_kind).unwrap_err().kind(), ErrorKind::Mismatch);
    Ok(())
}

/// Objects that lead into each other: `next` twice, so that a reader without a limit would
/// take 2^n steps for n of them.
#[test]
fn circles_end() {
    let node = ResourceId(0x20);
    let base = Type::new(OBJECT, Native::Object, 12, 2);
    let pointer = |name: &str, at| Field::new(name, node, at, 20).stored(Storage::POINTER);
    let ty =
        Type::new(node, Native::Object, 20, 2).based_on(&base).with_fields(vec![pointer("A", 12), pointer("B", 16)]);
    let types: Types = [base, ty].into_iter().collect();
    let count = 40u32;
    let (mut data, mut imports) = (Vec::new(), Vec::new());
    for n in 0..count {
        imports.push(Import::handle(node, n * 20));
        let next = if n + 1 < count { (n + 1) * 20 } else { 0 };
        for word in [0, 0, 0, next, next] {
            data.extend(u32::to_le_bytes(word));
        }
    }
    let shared = Resource::new(ResourceId(1), ResourceType::GENESYS_OBJECT, data.clone()).with_imports(imports.clone());
    assert!(types.read_tolerant(&shared).unwrap_err().to_string().contains("leads back into itself"));
    let own = 20u32.to_le_bytes();
    data[32..36].copy_from_slice(&own);
    let circle = Resource::new(ResourceId(1), ResourceType::GENESYS_OBJECT, data).with_imports(imports);
    assert!(types.read_tolerant(&circle).unwrap_err().to_string().contains("leads back into itself"));
}

/// Each place that has a text gets a copy, so a small object could fill the memory.
#[test]
fn one_long_text_in_many_places_is_refused() -> Result<()> {
    let types = types();
    let mut value = world(&types);
    // A text can only lie behind what leads to it, so it's the last one's.
    let long = "A".repeat(1000);
    let mut shapes = vec![types.empty(SHAPE)?; 100];
    shapes[99].set_field("Name", long.as_str())?;
    value.set_field("Shapes", shapes.into_iter().map(Value::from).collect::<Vec<_>>())?;
    let good = written(&types, &value);
    let data = good.data()?;
    let text_at = data.windows(1000).position(|each| each == long.as_bytes()).unwrap();
    let shapes: Vec<_> =
        good.imports()?.iter().filter(|import| import.id == SHAPE).map(|import| import.offset).collect();
    assert_eq!(shapes.len(), 100);
    let with_that_name = |many: usize| {
        let mut data = data.to_vec();
        for shape in &shapes[..many] {
            let at = *shape as usize + 12;
            data[at..at + 4].copy_from_slice(&((text_at - at) as u32).to_le_bytes());
            data[at + 4..at + 8].copy_from_slice(&1001u32.to_le_bytes());
        }
        types.read_tolerant(&with(&good, data)).map(|(value, _)| value)
    };
    let one = with_that_name(1)?;
    assert_eq!(one.get(&path("Shapes[0].Name"))?.text()?, long);
    let error = with_that_name(100).unwrap_err();
    assert!(error.to_string().contains("longer than the object, all together"), "{error}");
    Ok(())
}

// ---- JSON ------------------------------------------------------------------------------------

#[test]
fn json_and_back() -> Result<()> {
    let types = types();
    let value = world(&types);
    let json = value.to_json(Names::shipped());
    assert_eq!(json["$type"], "World");
    let key = |name: &str| Names::shipped().label(NameHash::of(name));
    assert_eq!(json[key("Picture")], "0000000000000099");
    assert_eq!(json[key("Scores")], json!([3, -1]));
    let circle = &json[key("Shapes")][0];
    assert_eq!((&circle["$type"], &circle[key("Centre")][key("Values")]), (&json!("Circle"), &json!([1.5, -2.0, 3.0])));

    // The same object from its parts, field by field.
    let mut again = types.empty(WORLD)?;
    for (field, _) in value.fields() {
        let place = types.place_of(field)?;
        again.set_field(field.hash, types.from_json(&place, &json[Names::shipped().label(field.hash)])?)?;
    }
    assert_eq!(again, value);
    Ok(())
}

#[test]
fn json_is_read_by_what_the_place_allows() -> Result<()> {
    let types = types();
    let mut value = world(&types);
    let set = |value: &mut Struct, at: &str, json: serde_json::Value| -> Result<()> {
        let at = path(at);
        let new = types.from_json(&types.place(value, &at)?, &json)?;
        value.set(&at, new).map(drop)
    };
    set(&mut value, "Shapes[0].Colour", json!("Red"))?;
    set(&mut value, "Shapes[1].Colour", json!(7))?;
    set(&mut value, "Shapes[0].Centre.Values", json!([1, 0.1, "-inf"]))?;
    set(&mut value, "Best", json!({"$type": "Circle", "Name": "new"}))?;
    set(&mut value, "Picture", json!(null))?;
    assert_eq!(value.get(&path("Shapes[0].Colour"))?, &Value::Choice(Choice { value: 0, hash: None }));
    assert_eq!(value.get(&path("Shapes[0].Centre.Values"))?, &floats(&[1.0, 0.1, f32::NEG_INFINITY]));
    assert_eq!(value.get(&path("Best.Centre.Values"))?, &floats(&[0.0; 3]), "what's missing is zero");
    assert_eq!(value.field("Picture")?.reference()?, None);
    set(&mut value, "Best", json!(null))?;
    assert_eq!(value.field("Best")?, &Value::Nothing);
    types.to_main(&value)?;

    let place = types.place(&value, &path("Shapes[2]"))?;
    assert_eq!((place.ty().id(), place.is_optional(), place.is_list()), (SHAPE, true, false));
    let dice = types.place(&value, &path("Dice"))?;
    assert_eq!((dice.is_list(), dice.exactly(), dice.room()), (true, None, Some(3)));
    assert_eq!(types.place(&value, &path("Shapes[0].Centre.Values"))?.exactly(), Some(3));

    for (at, wrong, message) in [
        ("First", json!(1.5), "it needs a whole number, not 1.5"),
        ("Title", json!(5), "it needs a text, not 5"),
        ("Scores", json!([1, "x"]), "[1]: it needs a whole number, not \"x\""),
        ("Shapes[0].Colour", json!("Blue"), "\"Blue\" isn't a choice of Colour. It has: "),
        ("Shapes[0].Centre.Values[1]", json!(1e300), "it needs a number"),
        ("Shapes[0]", json!({"Speed": 1}), "Shape has no field"),
        ("Shapes[0]", json!({"$type": "World"}), "it needs an object of Shape, not of World"),
        ("Shapes[0]", json!({"$type": "Square"}), "the bundle has no type Square"),
        ("Picture", json!("somewhere"), "somewhere"),
        ("First[0]", json!(1), "it isn't a list"),
        ("Dices", json!([]), "World has no field"),
    ] {
        let error = set(&mut value, at, wrong).unwrap_err().to_string();
        assert!(error.contains(message), "{at}: {error}");
    }
    Ok(())
}

#[test]
fn hashes_write_the_same_bytes_without_shipped_names() -> Result<()> {
    let types = types();
    let mut value = world(&types);
    let hash_path: zenith_formats::genesys::Path = format!("{:#010x}", NameHash::of("First").0).parse()?;
    value.set(&hash_path, Value::from(42i64))?;
    let mut json_keys = serde_json::Map::new();
    for (field, _) in value.fields() {
        json_keys.insert(field.hash.to_string(), value.field(field.hash)?.to_json(&Names::default()));
    }
    let mut rebuilt = types.empty(WORLD)?;
    for (field, _) in value.fields() {
        let place = types.place_of(field)?;
        rebuilt.set_field(field.hash, types.from_json(&place, &json_keys[&field.hash.to_string()])?)?;
    }
    assert_eq!(types.to_main(&rebuilt)?, types.to_main(&value)?);
    // Names only affect how fields are formatted, never the bytes.
    assert!(Names::shipped().is_empty());
    Ok(())
}

#[test]
fn genesys1_resources_are_refused() {
    let def = Resource::new(ResourceId(1), ResourceType(0x12), vec![0; 0x48]);
    let inst = Resource::new(ResourceId(2), ResourceType(0x13), vec![0; 0x30]);
    let mut bundle = Bundle::new();
    bundle.add(def.clone()).unwrap();
    let err = Types::of(&bundle).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Unsupported);
    assert!(err.to_string().contains("this build doesn't read"), "{err}");
    assert_eq!(Type::read(&def).unwrap_err().kind(), ErrorKind::Unsupported);
    assert_eq!(Types::default().read(&inst).unwrap_err().kind(), ErrorKind::Unsupported);
    let (_, warnings) = Types::tolerant_of(&bundle);
    assert!(warnings.iter().any(|w| w.message.contains("this build doesn't read")), "{warnings:?}");
}
