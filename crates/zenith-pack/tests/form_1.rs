//! Form 1 as it's written, letter by letter. It's what the first public installer reads, so it stays like this.
//!
//! **If this test goes red, the form is wrong and not the test.** Something new is another form: see `List::form`.

mod made_up;

use made_up::with_form;
use zenith_pack::{List, Pack};

/// A list with everything that form 1 can say: each kind of resource, step, piece, part and change, and each field. Its
/// lines are only for whoever reads it here. In a pack it's one line, without the blanks before each.
const LIST: &str = r##"
{"about":{"title":"Made up","about":"Two\nlines","author":"Somebody","version":"1.2","licence":"CC BY 4.0",
    "credits":[{"what":"The letters","by":"Somebody else","licence":"OFL-1.1"}],
    "mods":[{"title":"One","about":"What it does"},{"title":"Two"}]},
"game":"1.5.0.0",
"blocks":[{"packed":16,"size":5},{"packed":15,"size":4},{"packed":12,"size":1}],
"originals":[
    {"type":"GenesysObject","file":"UI/SCREENS2/1.BNDL","id":"0000000000000001","size":64,
        "sum":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"},
    {"type":"GenesysObject","file":"UI/SCREENS2/1.BNDL","stream":3,"id":"0000000000000002","size":64},
    {"type":"Language","file":"UI/SCREENS2/1.BNDL","id":"0000000000000003","size":64},
    {"type":"Texture","file":"UI/SCREENS2/1.BNDL","id":"0000000000000004","size":64},
    {"type":"Renderable","file":"VEHICLES/VEH_1_HI.BNDL","id":"0000000000000005","size":64},
    {"type":"TextFile","file":"UI/SCREENS2/1.BNDL","id":"0000000000000006","size":64},
    {"type":"Material","file":"UI/SCREENS2/1.BNDL","id":"0000000000000007","size":64},
    {"type":"Shader","file":"UI/SCREENS2/1.BNDL","id":"0000000000000008","size":64},
    {"type":"ShaderProgramBuffer","file":"UI/SCREENS2/1.BNDL","id":"0000000000000009","size":64},
    {"type":"Font","file":"UI/SCREENS2/1.BNDL","id":"000000000000000a","size":64},
    {"type":"HSMData","file":"UI/SCREENS2/1.BNDL","id":"000000000000000b","size":64},
    {"type":"GenesysType","file":"UI/SCREENS2/1.BNDL","id":"000000000000000c","size":64},
    {"type":"Wave","file":"UI/SCREENS2/1.BNDL","id":"000000000000000d","size":64},
    {"type":"ColourCube","file":"UI/SCREENS2/1.BNDL","id":"000000000000000e","size":64},
    {"type":"MaterialState","file":"UI/SCREENS2/1.BNDL","id":"000000000000000f","size":64},
    {"type":"SamplerState","file":"UI/SCREENS2/1.BNDL","id":"0000000000000010","size":64},
    {"type":"VertexDescriptor","file":"UI/SCREENS2/1.BNDL","id":"0000000000000011","size":64},
    {"type":"VertexProgramState","file":"UI/SCREENS2/1.BNDL","id":"0000000000000012","size":64}],
"made":[
    {"way":"fields","of":0,"steps":[
        {"do":"set","at":"0x193ad61b[3].0x00000001","to":0.5},
        {"do":"set_like","at":"0x193ad61b","like":{"of":1,"at":"0x193ad61b[0x00000002=7]"},"but":[
            {"do":"set","at":"0x00000003","to":{"0x00000004":[1,true,"text",null]}}]},
        {"do":"insert","at":"0x193ad61b","to":"text"},
        {"do":"insert_like","at":"0x193ad61b","like":{"of":0,"at":"0x193ad61b[0]"},"but":[]},
        {"do":"remove","at":"0x193ad61b[1]"}]},
    {"way":"texts","of":2,"steps":[{"number":1,"text":"Ours"},{"number":2,"of":2,"there":3}]},
    {"way":"bytes","type":"Texture","block":0,
        "data":[{"ours":3},{"of":3,"part":"data","at":3,"size":29}],
        "imports":[{"of":3,"part":"imports","at":0,"size":16}],
        "graphics":[{"ours":2},{"of":3,"part":"graphics","at":2,"size":6}]},
    {"way":"bytes","type":"Renderable","block":1,
        "graphics":[{"changed":{"of":4,"part":"graphics","at":0,"size":16},"bytes":2}]},
    {"way":"bytes","type":"TextFile","block":2,
        "data":[{"of":5,"part":"widget","at":0,"size":8},{"ours":1}]},
    {"way":"bytes","type":"Shader","data":[{"of":7,"part":"data","at":0,"size":8}]},
    {"way":"copy","of":6},{"way":"copy","of":7},{"way":"copy","of":8},{"way":"copy","of":9},{"way":"copy","of":10},
    {"way":"copy","of":11},{"way":"copy","of":12},{"way":"copy","of":13},{"way":"copy","of":14},{"way":"copy","of":15},
    {"way":"copy","of":16},{"way":"copy","of":17}],
"files":[
    {"path":"UI/FONTS/9000500.BNDL","new":{"streams":["","","",""]},"put":[{"id":"0000000000000101","made":1}]},
    {"path":"UI/SCREENS2/1.BNDL",
        "put":[{"id":"0000000000000001","was":0,"made":0},{"stream":3,"id":"0000000000000102","made":4},
            {"id":"0000000000000103","made":5},{"id":"0000000000000104","made":6},{"id":"0000000000000105","made":7},
            {"id":"0000000000000106","made":8},{"id":"0000000000000107","made":9},{"id":"0000000000000108","made":10},
            {"id":"0000000000000109","made":11},{"id":"000000000000010a","made":12},{"id":"000000000000010b","made":13},
            {"id":"000000000000010c","made":14},{"id":"000000000000010d","made":15},{"id":"000000000000010e","made":16},
            {"id":"000000000000010f","made":17}],
        "take_out":[{"id":"0000000000000003","was":2},{"stream":3,"id":"0000000000000002","was":1}]},
    {"path":"UI/SCREENS2/9000500.BNDL","new":{"streams":["UI","GRAPHICS","",""],"default":"0000000000000201"},
        "put":[{"id":"0000000000000201","made":0},{"stream":1,"id":"0000000000000202","made":2}]},
    {"path":"VEHICLES/VEH_1_HI.BNDL","put":[{"id":"0000000000000005","was":4,"made":3}]}]}
"##;

/// Zlib without packing anything. So the sizes in the list stay as they are, whatever packs the others.
fn plain(data: &[u8]) -> Vec<u8> {
    let size = data.len() as u16;
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    let sum = (b << 16 | a).to_be_bytes();
    [&[0x78, 0x01, 0x01][..], &size.to_le_bytes(), &(!size).to_le_bytes(), data, &sum].concat()
}

#[test]
fn form_1_stays_as_it_is() {
    let list: String = LIST.lines().map(str::trim_start).collect();
    let blocks = [&[1, 2, 3, 4, 5][..], &[3, 0, 6, 7], b"}"].map(plain).concat();
    let packed = plain(list.as_bytes());
    let sizes = [packed.len() as u32, list.len() as u32].map(u32::to_le_bytes).concat();
    let file = with_form(1, &[&sizes, &packed[..], &blocks].concat());

    let pack = Pack::from_bytes(file).unwrap();
    assert_eq!(pack.list().form(), 1);
    let written = serde_json::to_string(pack.list()).unwrap();
    let same = list.bytes().zip(written.bytes()).take_while(|(one, other)| one == other).count();
    let from = |text: &str| text.chars().skip(same.saturating_sub(40)).take(120).collect::<String>();
    assert!(written == list, "it's written in another way:\n{}\nand was\n{}", from(&written), from(&list));
    assert_eq!(serde_json::from_str::<List>(&written).unwrap(), *pack.list());
}
