//! A car's model that's made up, laid out as the game and Zenith do it.

// Each test program has its own copy of this, and none needs all of it.
#![allow(dead_code)]

use zenith_formats::{Import, Resource, ResourceId, ResourceType as Kind};
use zenith_pack::Layout;

pub const PAINT: ResourceId = ResourceId(7);
pub const STRIDE: usize = 36;

/// What a corner has in it: what it is, how it's stored, and where.
pub const ELEMENTS: [[u32; 3]; 6] = [[1, 13, 0], [13, 30, 8], [14, 28, 12], [5, 34, 16], [9, 13, 20], [6, 16, 28]];

pub fn numbers(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

pub fn descriptor(elements: &[[u32; 3]], stride: usize) -> Resource {
    let mut data = vec![0; 12];
    data.extend(numbers(&[elements.len() as u32]));
    for [what, format, at] in elements {
        data.extend(numbers(&[*what, *format, *at, 0, stride as u32]));
    }
    Resource::new(ResourceId(3), Kind::VERTEX_DESCRIPTOR, data)
}

pub fn layout() -> Layout {
    Layout::read(&descriptor(&ELEMENTS, STRIDE)).unwrap()
}

/// So many corners in two rows, half a metre from the middle and a tenth of one apart. After twenty it starts over.
pub fn corners(count: u16) -> Vec<u8> {
    let corner = |n: u16| {
        let along = 328 * i16::try_from(n / 2 % 10).unwrap();
        let up = if n.is_multiple_of(2) { 0 } else { 1638 };
        let mut corner: Vec<u8> = [1638i16, up, along, 32767].iter().flat_map(|part| part.to_le_bytes()).collect();
        corner.extend([0, 0, 0, 0, 255, 0, 0, 0]);
        corner.extend([0x3C00u16, 0].iter().flat_map(|part| part.to_le_bytes()));
        corner.extend([0i16, 0, 0, 32767].iter().flat_map(|part| part.to_le_bytes()));
        corner.extend([0.5f32, 1.0].iter().flat_map(|part| part.to_le_bytes()));
        corner
    };
    (0..count).flat_map(corner).collect()
}

pub fn strip(indices: &[u16]) -> Vec<u8> {
    indices.iter().flat_map(|index| index.to_le_bytes()).collect()
}

/// A model with these meshes, each with its indices and corners.
pub fn model(meshes: &[(Vec<u8>, Vec<u8>)]) -> Resource {
    let first = (0x20 + 4 * meshes.len()).next_multiple_of(16);
    let place = |n: usize| (first + 0x60 * n) as u32;
    let mut data: Vec<u8> = [0.5f32, 0.25, 0.25, 1.0].iter().flat_map(|part| part.to_le_bytes()).collect();
    data.extend([12, 0, meshes.len() as u8, (meshes.len() >> 8) as u8]);
    data.extend(numbers(&[0x20]));
    data.extend([0, 0xFF, 0, 0, 0, 0, 0, 0]);
    data.extend(numbers(&(0..meshes.len()).map(place).collect::<Vec<_>>()));
    data.resize(first, 0);
    let mut graphics = Vec::new();
    let mut add = |bytes: &[u8]| -> [u32; 2] {
        graphics.resize(graphics.len().next_multiple_of(32), 0);
        let at = graphics.len();
        graphics.extend(bytes);
        graphics.resize(graphics.len().next_multiple_of(16), 0);
        [at as u32, (graphics.len() - at) as u32]
    };
    for (n, (indices, corners)) in meshes.iter().enumerate() {
        let at = place(n);
        let ([index_at, index_size], [corner_at, corner_size]) = (add(indices), add(corners));
        // Half a metre out, a metre to each side.
        data.extend([0, 0x20, 0, 0x40, 0, 0, 0, 0, 128, 128, 128, 128, 126, 0, 0, 0]);
        data.extend(numbers(&[5, 0, 0, (indices.len() / 2) as u32, 0]));
        data.extend([0, 1, 0, 4]);
        data.extend(numbers(&[at + 0x30, at + 0x48, 0, 1, 3, index_at, index_size, 2]));
        data.extend(numbers(&[0, 1, 2, corner_at, corner_size, 0]));
    }
    graphics.resize(graphics.len().next_multiple_of(128), 0);
    let imports: Vec<_> = (0..meshes.len()).map(|n| Import::pointer(PAINT, place(n) + 0x20)).collect();
    Resource::new(ResourceId(1), Kind::RENDERABLE, data).with_graphics(graphics).with_imports(imports)
}

pub fn good() -> Resource {
    let one = (strip(&[0, 1, 2, 3, 0xFFFF, 2, 3, 4]), corners(5));
    model(&[one, (strip(&[0, 1, 2]), corners(3))])
}

/// Three renderables, seven states and five distances, as a rim has them.
pub fn states(renderables: [u64; 3]) -> Resource {
    let mut data = numbers(&[0x38, 0x1C, 0x24]);
    data.extend(2500f32.to_le_bytes());
    data.extend([0; 4]);
    data.extend([3, 0, 7, 5, 5, 0, 0, 0]);
    data.extend([1, 2, 0, 0, 0xFF, 0, 0xFF, 0]);
    data.extend([25f32, 100.0, 400.0, 900.0, 1e6].iter().flat_map(|part| part.to_le_bytes()));
    data.resize(0x50, 0);
    let places = (0x38..).step_by(4);
    let imports: Vec<_> = renderables.iter().zip(places).map(|(id, at)| Import::pointer(ResourceId(*id), at)).collect();
    Resource::new(ResourceId(2), Kind::MODEL, data).with_imports(imports)
}
