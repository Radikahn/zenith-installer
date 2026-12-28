//! The car list and texts, with made-up content. Needs no game files.

use zenith_formats::texts::{Language, Texts};
use zenith_formats::vehicles::{Layout, Manufacturer, Vehicle, VehicleFlags, VehicleList};
use zenith_formats::{ErrorKind, Result};

fn put(data: &mut [u8], at: usize, value: u32) {
    data[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

// ---- cars -----------------------------------------------------------------------------------

/// Every field has a value of its own, so that a mixed-up order shows.
fn car(id: u32) -> Vehicle {
    Vehicle {
        id,
        livery_id: 0,
        name_id: 2,
        description_id: 3,
        short_name_id: 4,
        manufacturer_id: 5,
        category_id: 6,
        selection_image_id: 7,
        online_selection_image_id: 8,
        name_image_id: 9,
        select_sound_id: 10,
        game_pack_id: 11,
        performance_upgrades_id: 12,
        paint_pack_group_id: 13,
        real_top_speed_mph: 14.5,
        handling_top_speed_mph: 15.5,
        acceleration: 16.5,
        price: 17,
        power: 18,
        rating_acceleration: 19.5,
        rating_top_speed: 20.5,
        rating_control: 21.5,
        rating_strength: 22.5,
        rating_offroad: 23.5,
        rating_drift: 24.5,
        rating_nitrous: 25.5,
        flags: VehicleFlags::COP | VehicleFlags::CONVERTIBLE | VehicleFlags::from_bits_retain(0x40),
        tier: -27,
        power_rpm: 40_028,
        year: 29,
    }
}

fn livery(id: u32, livery_id: u32) -> Vehicle {
    Vehicle { livery_id, price: 0, ..car(id) }
}

fn cars(layout: Layout, rows: &[Vehicle]) -> VehicleList {
    let mut list = VehicleList::new(layout);
    rows.iter().for_each(|row| list.add(row.clone()).unwrap());
    let maker = Manufacturer { id: 7, name_id: 1, country_id: 2, selection_image_id: 3, movie_id: 4 };
    list.add_manufacturer(maker).unwrap();
    list
}

#[test]
fn a_car_list_is_read_as_it_was_written() -> Result<()> {
    let list = cars(Layout::First, &[car(10), Vehicle { price: 5, ..car(30) }]);
    let data = list.to_bytes()?;
    assert_eq!(data.len(), (0x20 + 2 * 0x70 + 0x14usize).next_multiple_of(16));
    let again = VehicleList::from_bytes(&data)?;
    assert_eq!(again, list);
    assert_eq!((again.require(30)?.price, again.manufacturer(7).unwrap().name_id), (5, 1));
    // The last fields share words, and only here is a mix-up of upper and lower halves seen.
    assert_eq!(
        data[0x20 + 0x68..0x20 + 0x70],
        [(-27i16).to_le_bytes(), 40_028u16.to_le_bytes(), [29, 0], [0, 0]].concat()
    );
    Ok(())
}

#[test]
fn cars_are_put_in_order_and_only_once() -> Result<()> {
    let mut list = cars(Layout::First, &[car(10), car(30)]);
    for id in [20, 40, 5] {
        list.add(car(id))?;
    }
    list.add_manufacturer(Manufacturer { id: 6, ..Manufacturer::default() })?;
    let numbers: Vec<_> = VehicleList::from_bytes(&list.to_bytes()?)?.vehicles().iter().map(Vehicle::number).collect();
    assert_eq!(numbers, [5, 10, 20, 30, 40]);
    assert_eq!(list.manufacturers().iter().map(|row| row.id).collect::<Vec<_>>(), [6, 7]);
    assert!(list.add(car(10)).unwrap_err().to_string().contains("already has a car with the number 10"));
    assert_eq!(list.require(21).unwrap_err().kind(), ErrorKind::Missing);
    list.get_mut(30).unwrap().id = 10;
    assert!(list.to_bytes().unwrap_err().to_string().contains("sorted by number"));
    Ok(())
}

#[test]
fn the_later_car_list_has_liveries() -> Result<()> {
    let list = cars(Layout::Later, &[livery(20, 25), livery(20, 20), livery(20, 11), livery(10, 0)]);
    let data = list.to_bytes()?;
    assert_eq!(VehicleList::from_bytes(&data)?, list);
    let (again, warnings) = VehicleList::tolerant_from_bytes(&data)?;
    assert_eq!((again.layout(), warnings.len()), (Layout::Later, 1));
    // The car's number may be there several times, but not that of the livery.
    let numbers: Vec<_> = again.vehicles().iter().map(Vehicle::number).collect();
    assert_eq!(numbers, [10, 11, 20, 25]);
    assert_eq!(again.require(25)?.id, 20);

    let with_price = cars(Layout::Later, &[car(10)]).to_bytes().unwrap_err();
    assert!(with_price.to_string().contains("car 10 has a price"));
    let with_livery = cars(Layout::First, &[livery(10, 11)]).to_bytes().unwrap_err();
    assert!(with_livery.to_string().contains("car 11 has a livery"));

    // A row of each: nobody knows what that would be.
    let mut mixed = cars(Layout::First, &[car(10), car(20)]).to_bytes()?;
    mixed[0x20..0x20 + 0x70].copy_from_slice(&data[0x20..0x20 + 0x70]);
    assert_eq!(VehicleList::tolerant_from_bytes(&mixed).unwrap_err().kind(), ErrorKind::Unsupported);
    Ok(())
}

#[test]
fn unusual_car_lists() -> Result<()> {
    let good = cars(Layout::First, &[car(10), car(30)]).to_bytes()?;
    for bad in [&good[..100], &good[..0], &[&[1], &good[1..]].concat()] {
        assert!(VehicleList::tolerant_from_bytes(bad).is_err());
    }
    let longer = [&good[..], b"more"].concat();
    assert_eq!(VehicleList::from_bytes(&longer).unwrap_err().kind(), ErrorKind::Unsupported);
    assert_eq!(VehicleList::tolerant_from_bytes(&longer)?.1.len(), 1);
    let mut unsorted = good.clone();
    put(&mut unsorted, 0x20, 50);
    assert!(VehicleList::from_bytes(&unsorted).is_err());
    let (list, warnings) = VehicleList::tolerant_from_bytes(&unsorted)?;
    assert_eq!((list.vehicles()[0].id, warnings.len()), (30, 1));
    Ok(())
}

#[test]
fn a_car_as_json() {
    let json = serde_json::to_value(Vehicle { acceleration: 4.6, ..car(10) }).unwrap();
    assert_eq!(json["flags"], serde_json::json!(["cop", "convertible", "0x40"]));
    assert_eq!(json["acceleration"], 4.6);
}

// ---- texts ----------------------------------------------------------------------------------

fn texts(entries: &[(u32, &str)]) -> Texts {
    let mut texts = Texts::new(1);
    entries.iter().for_each(|(number, text)| texts.add(*number, text).unwrap());
    texts
}

#[test]
fn texts_are_read_as_they_were_written() -> Result<()> {
    let list = texts(&[(30, ""), (10, "Grüße \u{E069}"), (20, "日本 😀")]);
    let data = list.to_bytes()?;
    assert_eq!(data.len() % 16, 0);
    let again = Texts::from_bytes(&data)?;
    assert_eq!(again.iter().collect::<Vec<_>>(), [(10, "Grüße \u{E069}"), (20, "日本 😀"), (30, "")]);
    assert_eq!((again.language(), again.len()), (1, 3));
    Ok(())
}

#[test]
fn texts_are_added_and_changed() -> Result<()> {
    let mut list = texts(&[(10, "a"), (30, "c")]);
    list.add(20, "b")?;
    list.set(30, "longer than before")?;
    let again = Texts::from_bytes(&list.to_bytes()?)?;
    assert_eq!(again.iter().collect::<Vec<_>>(), [(10, "a"), (20, "b"), (30, "longer than before")]);
    assert_eq!(list.get(40), None);
    assert!(list.add(20, "again").unwrap_err().to_string().contains("taken by the text \"b\""));
    assert_eq!(list.set(40, "not there").unwrap_err().kind(), ErrorKind::Missing);
    list.set(10, "a\0b")?;
    assert!(list.to_bytes().unwrap_err().to_string().contains("text 10 has a zero character"));
    Ok(())
}

#[test]
fn a_number_that_is_there_twice_stays_so() -> Result<()> {
    let mut data = texts(&[(9, "a"), (10, "a"), (20, "b")]).to_bytes()?;
    put(&mut data, 0x10, 10);
    let mut list = Texts::from_bytes(&data)?;
    list.set(10, "new")?;
    assert_eq!(list.iter().collect::<Vec<_>>(), [(10, "new"), (10, "new"), (20, "b")]);
    assert_eq!(Texts::from_bytes(&list.to_bytes()?)?, list);
    Ok(())
}

#[test]
fn unusual_texts() -> Result<()> {
    let good = texts(&[(1, "abcd"), (2, "e")]).to_bytes()?;
    for bad in [&good[..0], &good[..20], &good[..good.len() - 16]] {
        assert_eq!(Texts::tolerant_from_bytes(bad).unwrap_err().kind(), ErrorKind::Damaged);
    }
    let read = |data: &[u8]| {
        let (texts, warnings) = Texts::tolerant_from_bytes(data).unwrap();
        assert!(Texts::from_bytes(data).is_err());
        assert_eq!(Texts::from_bytes(&texts.to_bytes().unwrap()).unwrap(), texts);
        let entries: Vec<_> = texts.iter().map(|(number, text)| (number, text.to_owned())).collect();
        (entries, warnings.into_iter().map(|warning| warning.message).collect::<Vec<_>>().join("; "))
    };
    // Shorter texts written over longer ones, with zeros behind.
    let at = good.windows(2).position(|each| each == b"a\0").unwrap();
    let mut with_zeros = good.clone();
    with_zeros[at + 4..at + 8].fill(0);
    let (entries, warnings) = read(&with_zeros);
    assert_eq!(entries, [(1, "ab".to_owned()), (2, "e".to_owned())]);
    assert!(warnings.contains("1 texts have zero characters inside"));

    let mut half = good.clone();
    half[at..at + 2].copy_from_slice(&0xD800u16.to_le_bytes());
    assert_eq!(read(&half).0[0].1, "\u{FFFD}bcd");
    let mut unsorted = good.clone();
    put(&mut unsorted, 0x10, 3);
    assert_eq!(read(&unsorted).0[1], (3, "abcd".to_owned()));
    assert!(read(&[&good[..], b"more"].concat()).1.contains("laid out in another way"));
    Ok(())
}

/// Each number gets a copy of its text, so a small file could fill the memory.
#[test]
fn one_long_text_with_many_numbers_is_refused() -> Result<()> {
    let long = "a".repeat(1000);
    let entries: Vec<_> = (1..=100).map(|number| (number, if number == 1 { long.as_str() } else { "b" })).collect();
    let good = texts(&entries).to_bytes()?;
    let table = 0x10 + 4 * entries.len();
    let shared = |many: usize| {
        let mut data = good.clone();
        for n in 1..many {
            data.copy_within(table..table + 8, table + 8 * n);
        }
        Texts::tolerant_from_bytes(&data).map(|(texts, _)| texts)
    };
    assert_eq!(shared(1)?.get(1), Some(long.as_str()));
    let error = shared(100).unwrap_err();
    assert!(error.to_string().contains("longer than their file, all together"), "{error}");
    Ok(())
}

#[test]
fn languages_have_their_files() {
    assert_eq!(Language::German.path(), "UI/LANGUAGE/0006.BNDL");
    let numbers: Vec<_> = Language::ALL.iter().map(|language| language.number()).collect();
    assert_eq!(numbers, (1..=14).collect::<Vec<_>>());
}
#[test]
fn alternate_layouts_are_refused() {
    let mut wide = vec![0u8; 0x20];
    put(&mut wide, 0, 1);
    put(&mut wide, 8, 0x18);
    let err = Texts::from_bytes(&wide).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Unsupported);
    assert!(err.to_string().contains("this build doesn't read"), "{err}");

    let mut v1016 = vec![0u8; 0x30];
    put(&mut v1016, 0, 1016);
    let err = VehicleList::from_bytes(&v1016).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Unsupported);
    assert!(err.to_string().contains("this build doesn't read"), "{err}");
}
