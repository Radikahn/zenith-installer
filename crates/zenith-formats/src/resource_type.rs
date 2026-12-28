use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Error;

/// What sort of thing a resource is: a number, and for the ones that are known a name.
///
/// Text, and with it JSON, has the name, or else the number in hexadecimal. A bundle may hold
/// types that aren't known here, and they're read and written like all others.
///
/// ```
/// use zenith_formats::ResourceType;
///
/// assert_eq!(ResourceType::GENESYS_OBJECT, ResourceType(0x15));
/// assert_eq!(ResourceType(0x15).to_string(), "GenesysObject");
/// assert_eq!("texture".parse::<ResourceType>()?, ResourceType::TEXTURE);
/// assert_eq!("0x999".parse::<ResourceType>()?.name(), None);
/// # Ok::<(), zenith_formats::Error>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceType(pub u32);

macro_rules! resource_types {
    ($($constant:ident = $number:literal $name:literal,)*) => {
        impl ResourceType {
            $(#[doc = concat!("`", $name, "`, ", stringify!($number))]
            pub const $constant: Self = Self($number);)*

            /// Every type that has a name, by number.
            pub const KNOWN: &[(Self, &str)] = &[$((Self($number), $name),)*];
        }
    };
}

// The names are from DGIorio's bundle_packer_unpacker (MIT, see NOTICE.md), but for 0x219, which
// it calls ZoneAmbienceListDataType. Five of them aren't in version 1.0.0.0 of the game.
resource_types! {
    TEXTURE = 0x01 "Texture",
    MATERIAL = 0x02 "Material",
    VERTEX_DESCRIPTOR = 0x03 "VertexDescriptor",
    VERTEX_PROGRAM_STATE = 0x04 "VertexProgramState",
    RENDERABLE = 0x05 "Renderable",
    MATERIAL_STATE = 0x06 "MaterialState",
    SAMPLER_STATE = 0x07 "SamplerState",
    SHADER_PROGRAM_BUFFER = 0x08 "ShaderProgramBuffer",
    GENESYS_TYPE = 0x14 "GenesysType",
    GENESYS_OBJECT = 0x15 "GenesysObject",
    FONT = 0x30 "Font",
    INSTANCE_LIST = 0x50 "InstanceList",
    MODEL = 0x51 "Model",
    COLOUR_CUBE = 0x52 "ColourCube",
    SHADER = 0x53 "Shader",
    POLYGON_SOUP_LIST = 0x60 "PolygonSoupList",
    POLYGON_SOUP_TREE = 0x61 "PolygonSoupTree",
    NAVIGATION_MESH = 0x68 "NavigationMesh",
    TEXT_FILE = 0x70 "TextFile",
    LUA_DATA = 0x74 "LuaData",
    GINSU = 0x80 "Ginsu",
    WAVE = 0x81 "Wave",
    WAVE_CONTAINER_TABLE = 0x82 "WaveContainerTable",
    GAMEPLAY_LINK_DATA = 0x83 "GameplayLinkData",
    WAVE_DICTIONARY = 0x84 "WaveDictionary",
    REVERB = 0x86 "Reverb",
    ZONE_LIST = 0x90 "ZoneList",
    WORLD_PAINT_MAP = 0x91 "WorldPaintMap",
    ANIMATION_LIST = 0xB0 "AnimationList",
    PATH_ANIMATION = 0xB1 "PathAnimation",
    SKELETON = 0xB2 "Skeleton",
    ANIMATION = 0xB3 "Animation",
    DELTA_DELETED = 0xDE "DeltaDeleted",
    VEHICLE_LIST = 0x105 "VehicleList",
    GRAPHICS_SPEC = 0x106 "GraphicsSpec",
    AI_DATA = 0x200 "AIData",
    LANGUAGE = 0x201 "Language",
    TRIGGER_DATA = 0x202 "TriggerData",
    ROAD_DATA = 0x203 "RoadData",
    DYNAMIC_INSTANCE_LIST = 0x204 "DynamicInstanceList",
    WORLD_OBJECT = 0x205 "WorldObject",
    ZONE_HEADER = 0x206 "ZoneHeader",
    VEHICLE_SOUND = 0x207 "VehicleSound",
    ROAD_MAP_DATA = 0x208 "RoadMapData",
    CHARACTER_SPEC = 0x209 "CharacterSpec",
    REVERB_ROAD_DATA = 0x20C "ReverbRoadData",
    CAMERA_TAKE = 0x20D "CameraTake",
    CAMERA_TAKE_LIST = 0x20E "CameraTakeList",
    GROUNDCOVER_COLLECTION = 0x20F "GroundcoverCollection",
    LIGHT_INSTANCE_LIST = 0x213 "LightInstanceList",
    GROUNDCOVER_INSTANCES = 0x214 "GroundcoverInstances",
    COMPOUND_OBJECT = 0x215 "CompoundObject",
    COMPOUND_INSTANCE_LIST = 0x216 "CompoundInstanceList",
    PROP_OBJECT = 0x217 "PropObject",
    PROP_INSTANCE_LIST = 0x218 "PropInstanceList",
    ZONE_AMBIENCE_LIST = 0x219 "ZoneAmbienceList",
    BEAR_EFFECT = 0x301 "BearEffect",
    BEAR_GLOBAL_PARAMETERS = 0x302 "BearGlobalParameters",
    CONVEX_HULL = 0x303 "ConvexHull",
    HSM_DATA = 0x501 "HSMData",
    TRAFFIC_DATA = 0x701 "TrafficData",
}

impl ResourceType {
    pub fn name(self) -> Option<&'static str> {
        let found = Self::KNOWN.binary_search_by_key(&self, |(kind, _)| *kind).ok()?;
        Some(Self::KNOWN[found].1)
    }
}

impl fmt::Display for ResourceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(name) => f.pad(name),
            None => f.pad(&format!("{:#x}", self.0)),
        }
    }
}

impl fmt::Debug for ResourceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for ResourceType {
    type Err = Error;

    /// A name, in any capitals, or a number in hexadecimal that starts with `0x`.
    fn from_str(text: &str) -> Result<Self, Error> {
        let number = text.strip_prefix("0x").and_then(|digits| u32::from_str_radix(digits, 16).ok());
        let named = || Self::KNOWN.iter().find(|(_, name)| name.eq_ignore_ascii_case(text)).map(|(kind, _)| kind.0);
        number.or_else(named).map(Self).ok_or_else(|| {
            Error::invalid(format!(
                "{text:?} isn't a type of resource. Give a name such as Texture or GenesysObject, or a number such as 0x15"
            ))
        })
    }
}

impl Serialize for ResourceType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ResourceType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Cow::<str>::deserialize(deserializer)?.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for ResourceType {
    fn schema_name() -> Cow<'static, str> {
        "ResourceType".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "A type of resource: its name, such as Texture, Material, Model or GenesysObject, or its number, such as 0x15",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_sorted_and_says_each_thing_once() {
        assert!(ResourceType::KNOWN.is_sorted_by(|one, next| one.0 < next.0));
        for (kind, name) in ResourceType::KNOWN {
            assert_eq!(name.parse::<ResourceType>().unwrap(), *kind);
            assert_eq!(kind.name(), Some(*name));
        }
    }

    #[test]
    fn a_type_without_a_name_is_its_number() {
        let unknown = ResourceType(0x999);
        assert_eq!(unknown.to_string(), "0x999");
        assert_eq!("0x999".parse::<ResourceType>().unwrap(), unknown);
        assert_eq!(serde_json::to_string(&ResourceType::AI_DATA).unwrap(), "\"AIData\"");
        assert!("Textur".parse::<ResourceType>().is_err());
        assert!("15".parse::<ResourceType>().is_err(), "fifteen or 0x15?");
    }
}
