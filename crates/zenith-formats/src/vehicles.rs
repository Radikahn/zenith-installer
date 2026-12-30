//! The list of cars: `VEHICLES/VEHICLELIST.BNDL`, the resource of type
//! [`VEHICLE_LIST`](crate::ResourceType::VEHICLE_LIST).
//!
//! ```no_run
//! use zenith_formats::vehicles::VehicleList;
//! use zenith_formats::{Bundle, ResourceType};
//!
//! # fn main() -> zenith_formats::Result<()> {
//! let mut bundle = Bundle::read("VEHICLES/VEHICLELIST.BNDL")?;
//! let resource = bundle.only_mut(ResourceType::VEHICLE_LIST)?;
//! let mut cars = VehicleList::from_bytes(resource.data()?)?;
//!
//! let original = cars.require(1085007)?.clone();
//! cars.add(zenith_formats::vehicles::Vehicle { id: 9_000_001, name_id: 9_000_002, ..original })?;
//! resource.set_data(cars.to_bytes()?)?;
//! # Ok(())
//! # }
//! ```
//!
//! A row holds no text, only numbers of texts: see [`texts`](crate::texts). Field names are those
//! of the Burnout Wiki, in our spelling. What a field means is from there too, and only partly
//! verified in the game.

use bitflags::bitflags;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Serialize, Serializer};

use crate::read::{u32_at, u32s_at};
use crate::{Error, Result, Warning};

pub(crate) const VERSION: u32 = 1017;
const HEADER_SIZE: usize = 0x20;
pub(crate) const VEHICLE_SIZE: usize = 0x70;
const MANUFACTURER_SIZE: usize = 0x14;

/// Which columns the list has. Versions 1017 share one version number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// As in 1.0.0.0 (version 1017): every car has a price, and none has a livery.
    #[default]
    First,
    /// As in the later versions (version 1017): rows have the number of a livery, and no price.
    Later,
}

/// One car: a row of the list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, JsonSchema)]
pub struct Vehicle {
    /// The car's own number. For a livery, that of the car it belongs to.
    pub id: u32,
    /// A livery's own number, or 0. Only later versions have it.
    pub livery_id: u32,
    /// A text.
    pub name_id: u32,
    /// A text. The game has none of them.
    pub description_id: u32,
    /// A text.
    pub short_name_id: u32,
    /// A row in the list of makers.
    pub manufacturer_id: u32,
    /// A GeneSys object.
    pub category_id: u32,
    pub selection_image_id: u32,
    pub online_selection_image_id: u32,
    pub name_image_id: u32,
    pub select_sound_id: u32,
    pub game_pack_id: u32,
    /// A GeneSys object.
    pub performance_upgrades_id: u32,
    pub paint_pack_group_id: u32,
    #[serde(serialize_with = "short")]
    pub real_top_speed_mph: f32,
    #[serde(serialize_with = "short")]
    pub handling_top_speed_mph: f32,
    /// Seconds from 0 to 60 mph.
    #[serde(serialize_with = "short")]
    pub acceleration: f32,
    /// Later versions don't have it. There it's 0.
    pub price: i32,
    pub power: i32,
    #[serde(serialize_with = "short")]
    pub rating_acceleration: f32,
    #[serde(serialize_with = "short")]
    pub rating_top_speed: f32,
    #[serde(serialize_with = "short")]
    pub rating_control: f32,
    #[serde(serialize_with = "short")]
    pub rating_strength: f32,
    #[serde(serialize_with = "short")]
    pub rating_offroad: f32,
    #[serde(serialize_with = "short")]
    pub rating_drift: f32,
    #[serde(serialize_with = "short")]
    pub rating_nitrous: f32,
    pub flags: VehicleFlags,
    pub tier: i16,
    pub power_rpm: u16,
    pub year: i16,
}

/// A maker of cars.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Manufacturer {
    pub id: u32,
    /// A text.
    pub name_id: u32,
    pub country_id: u32,
    pub selection_image_id: u32,
    pub movie_id: u32,
}

bitflags! {
    /// What a car is for. As JSON, a list of names in small letters.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VehicleFlags: u32 {
        const COP = 0x01;
        const SELECTABLE = 0x02;
        const CONVERTIBLE = 0x04;
        const TRAFFIC = 0x08;
        const SELECTABLE_ONLINE = 0x10;
        // No others are known, but they're kept.
        const _ = !0;
    }
}

impl Serialize for VehicleFlags {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut known = self.iter_names();
        let mut names: Vec<_> = known.by_ref().map(|(name, _)| name.to_lowercase()).collect();
        let rest = known.remaining();
        names.extend((!rest.is_empty()).then(|| format!("{:#x}", rest.bits())));
        names.serialize(serializer)
    }
}

impl JsonSchema for VehicleFlags {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "VehicleFlags".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "array",
            "items": { "type": "string" },
            "description": "Any of: cop, selectable, convertible, traffic, selectable_online",
        })
    }
}

/// With as few digits as give the same 32 bits again, and not those of the nearest 64-bit number.
fn short<S: Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64(value.to_string().parse().unwrap_or(f64::NAN))
}

impl Vehicle {
    /// The number that this row is known by, which is also the one in the names of the car's
    /// files: that of the livery if it is one, and else the car's.
    pub fn number(&self) -> u32 {
        if self.livery_id != 0 { self.livery_id } else { self.id }
    }

    /// Rows are sorted by this.
    pub(crate) fn place(&self) -> (u32, u32) {
        (self.id, self.livery_id)
    }

    fn parse(row: &[u8; VEHICLE_SIZE], layout: Layout) -> Self {
        let mut words = u32s_at::<28>(row, 0).into_iter();
        let mut next = || words.next().expect("a row has 28 words, and this takes as many");
        let later = layout == Layout::Later;
        // In the order of the file.
        let mut result = Self {
            id: next(),
            livery_id: if later { next() } else { 0 },
            name_id: next(),
            description_id: next(),
            short_name_id: next(),
            manufacturer_id: next(),
            category_id: next(),
            selection_image_id: next(),
            online_selection_image_id: next(),
            name_image_id: next(),
            select_sound_id: next(),
            game_pack_id: next(),
            performance_upgrades_id: next(),
            paint_pack_group_id: next(),
            real_top_speed_mph: f32::from_bits(next()),
            handling_top_speed_mph: f32::from_bits(next()),
            acceleration: f32::from_bits(next()),
            price: if later { 0 } else { next() as i32 },
            power: next() as i32,
            rating_acceleration: f32::from_bits(next()),
            rating_top_speed: f32::from_bits(next()),
            rating_control: f32::from_bits(next()),
            rating_strength: f32::from_bits(next()),
            rating_offroad: f32::from_bits(next()),
            rating_drift: f32::from_bits(next()),
            rating_nitrous: f32::from_bits(next()),
            flags: VehicleFlags::from_bits_retain(next()),
            ..Self::default()
        };
        let [tier, power_rpm] = halves(next());
        (result.tier, result.power_rpm) = (tier as i16, power_rpm);
        result.year = halves(next())[0] as i16;
        result
    }

    fn write(&self, layout: Layout, out: &mut Vec<u8>) {
        let later = layout == Layout::Later;
        let words = [
            Some(self.id),
            later.then_some(self.livery_id),
            Some(self.name_id),
            Some(self.description_id),
            Some(self.short_name_id),
            Some(self.manufacturer_id),
            Some(self.category_id),
            Some(self.selection_image_id),
            Some(self.online_selection_image_id),
            Some(self.name_image_id),
            Some(self.select_sound_id),
            Some(self.game_pack_id),
            Some(self.performance_upgrades_id),
            Some(self.paint_pack_group_id),
            Some(self.real_top_speed_mph.to_bits()),
            Some(self.handling_top_speed_mph.to_bits()),
            Some(self.acceleration.to_bits()),
            (!later).then_some(self.price as u32),
            Some(self.power as u32),
            Some(self.rating_acceleration.to_bits()),
            Some(self.rating_top_speed.to_bits()),
            Some(self.rating_control.to_bits()),
            Some(self.rating_strength.to_bits()),
            Some(self.rating_offroad.to_bits()),
            Some(self.rating_drift.to_bits()),
            Some(self.rating_nitrous.to_bits()),
            Some(self.flags.bits()),
            Some(u32::from(self.tier as u16) | u32::from(self.power_rpm) << 16),
            Some(u32::from(self.year as u16)),
        ];
        out.extend(words.into_iter().flatten().flat_map(u32::to_le_bytes));
    }
}

fn halves(word: u32) -> [u16; 2] {
    [word as u16, (word >> 16) as u16]
}

impl Manufacturer {
    fn parse(row: &[u8; MANUFACTURER_SIZE]) -> Self {
        let [id, name_id, country_id, selection_image_id, movie_id] = u32s_at(row, 0);
        Self { id, name_id, country_id, selection_image_id, movie_id }
    }

    fn write(&self, out: &mut Vec<u8>) {
        let words = [self.id, self.name_id, self.country_id, self.selection_image_id, self.movie_id];
        out.extend(words.into_iter().flat_map(u32::to_le_bytes));
    }
}

/// The whole list, with the cars and their makers. Both are sorted by number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VehicleList {
    pub(crate) layout: Layout,
    pub(crate) vehicles: Vec<Vehicle>,
    pub(crate) manufacturers: Vec<Manufacturer>,
}

impl VehicleList {
    pub fn new(layout: Layout) -> Self {
        Self { layout, ..Self::default() }
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    pub fn vehicles(&self) -> &[Vehicle] {
        &self.vehicles
    }

    /// The row with this [number](Vehicle::number).
    pub fn get(&self, number: u32) -> Option<&Vehicle> {
        self.vehicles.iter().find(|row| row.number() == number)
    }

    pub fn get_mut(&mut self, number: u32) -> Option<&mut Vehicle> {
        self.vehicles.iter_mut().find(|row| row.number() == number)
    }

    pub fn require(&self, number: u32) -> Result<&Vehicle> {
        self.get(number).ok_or_else(|| Error::missing(format!("the car list has no car {number}")))
    }

    /// Puts a new row where its number belongs.
    pub fn add(&mut self, vehicle: Vehicle) -> Result<()> {
        if self.get(vehicle.number()).is_some() {
            return Err(taken("car", vehicle.number()));
        }
        let at = self.vehicles.partition_point(|row| row.place() < vehicle.place());
        self.vehicles.insert(at, vehicle);
        Ok(())
    }

    pub fn manufacturers(&self) -> &[Manufacturer] {
        &self.manufacturers
    }

    pub fn manufacturer(&self, id: u32) -> Option<&Manufacturer> {
        self.manufacturers.iter().find(|row| row.id == id)
    }

    pub fn add_manufacturer(&mut self, manufacturer: Manufacturer) -> Result<()> {
        if self.manufacturer(manufacturer.id).is_some() {
            return Err(taken("maker", manufacturer.id));
        }
        let at = self.manufacturers.partition_point(|row| row.id < manufacturer.id);
        self.manufacturers.insert(at, manufacturer);
        Ok(())
    }

    // ---- the file's form ------------------------------------------------------------------

    /// Reads a Most Wanted (version 1017) list, if [`to_bytes`](Self::to_bytes) would give the
    /// same bytes again.
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        let result = Self::parse(data)?;
        if result.to_bytes()? != data {
            return Err(Error::unsupported("the car list is laid out in a way that couldn't be written back the same"));
        }
        Ok(result)
    }

    /// Reads a Most Wanted (version 1017) list that another tool may have written, and says what's
    /// unusual about it. That includes that it's the list of a later version.
    pub fn tolerant_from_bytes(data: &[u8]) -> Result<(Self, Vec<Warning>)> {
        let mut result = Self::parse(data)?;
        let mut warnings = Vec::new();
        if result.layout == Layout::Later {
            warnings.push(Warning::new("it's the list of a later version, where cars have liveries and no price"));
        }
        if !result.vehicles.is_sorted_by_key(Vehicle::place) || !result.manufacturers.is_sorted_by_key(|row| row.id) {
            result.vehicles.sort_by_key(Vehicle::place);
            result.manufacturers.sort_by_key(|row| row.id);
            warnings.push(Warning::new("the rows aren't sorted, and the game may not find all of them"));
        } else if result.to_bytes().is_ok_and(|bytes| bytes != data) {
            warnings.push(Warning::new("the data is laid out in another way"));
        }
        Ok((result, warnings))
    }

    fn parse(data: &[u8]) -> Result<Self> {
        let cut_off = || Error::damaged("the car list is cut off");
        if data.len() < 4 {
            return Err(cut_off());
        }
        let version = u32_at(data, 0);
        if version == 1016 {
            return Err(Error::unsupported(
                "version 1016 of the car list, which this build doesn't read. Only version 1017 is supported",
            ));
        }
        if data.len() < HEADER_SIZE {
            return Err(cut_off());
        }
        if version != VERSION {
            return Err(Error::unsupported(format!("version {version} of the car list. Only {VERSION} is supported")));
        }
        let [_, vehicles, manufacturers, vehicles_at, manufacturers_at] = u32s_at(data, 0);
        let table = |at: u32, count: u32, size: usize| {
            let size = (count as usize).checked_mul(size)?;
            data.get(at as usize..)?.get(..size)
        };
        let rows = table(vehicles_at, vehicles, VEHICLE_SIZE).ok_or_else(cut_off)?.as_chunks().0;
        let makers = table(manufacturers_at, manufacturers, MANUFACTURER_SIZE).ok_or_else(cut_off)?.as_chunks().0;
        let layout = layout_of(rows)?;
        Ok(Self {
            layout,
            vehicles: rows.iter().map(|row| Vehicle::parse(row, layout)).collect(),
            manufacturers: makers.iter().map(Manufacturer::parse).collect(),
        })
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        for row in &self.vehicles {
            let number = row.number();
            match self.layout {
                Layout::First if row.livery_id != 0 => {
                    return Err(Error::invalid(format!(
                        "car {number} has a livery, which this version's list can't say"
                    )));
                }
                Layout::Later if row.price != 0 => {
                    return Err(Error::invalid(format!(
                        "car {number} has a price, which this version's list can't say"
                    )));
                }
                _ => {}
            }
        }
        let sorted = self.vehicles.is_sorted_by(|one, next| one.place() < next.place())
            && self.manufacturers.is_sorted_by(|one, next| one.id < next.id);
        if !sorted {
            return Err(Error::invalid("the rows of the car list have to be sorted by number, with each number once"));
        }
        let manufacturers_at = HEADER_SIZE + self.vehicles.len() * VEHICLE_SIZE;
        let (vehicles, manufacturers) = (self.vehicles.len() as u32, self.manufacturers.len() as u32);
        let header = [VERSION, vehicles, manufacturers, HEADER_SIZE as u32, manufacturers_at as u32, 0, 0, 0]
            .map(u32::to_le_bytes);
        let mut out = header.concat();
        self.vehicles.iter().for_each(|row| row.write(self.layout, &mut out));
        self.manufacturers.iter().for_each(|row| row.write(&mut out));
        out.resize(out.len().next_multiple_of(16), 0);
        Ok(out)
    }
}

fn taken(what: &str, number: u32) -> Error {
    Error::invalid(format!("the car list already has a {what} with the number {number}"))
}

/// The two layouts have the same version number and the same size. But where the first has a
/// car's top speed, the later one has the number of a paint pack, or 0. And where the later one
/// has the acceleration, the first has the price.
fn layout_of(rows: &[[u8; VEHICLE_SIZE]]) -> Result<Layout> {
    // As the bits of a fraction, the numbers of the database would be next to nothing.
    let is_fraction = |row: &[u8], at: usize| f32::from_bits(u32_at(row, at)) > 0.001;
    let (mut first, mut later) = (0, 0);
    for row in rows {
        match (is_fraction(row, 0x34), is_fraction(row, 0x40)) {
            (true, false) => first += 1,
            (false, true) => later += 1,
            _ => {}
        }
    }
    match (first, later) {
        (_, 0) => Ok(Layout::First),
        (0, _) => Ok(Layout::Later),
        _ => Err(Error::unsupported(format!(
            "{first} rows of the car list are laid out as in 1.0.0.0, and {later} as in later versions"
        ))),
    }
}
