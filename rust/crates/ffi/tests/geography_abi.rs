//! F-04 geography editor through the C ABI.

use std::ptr;

use kod_ffi::geography::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

fn create(sandbox: u8) -> *mut KodGeo {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_geo_create_seed(KOD_ABI_VERSION, sandbox, &mut h) },
        KodStatus::Ok
    );
    h
}

fn read(
    h: *mut KodGeo,
    f: unsafe extern "C" fn(*mut KodGeo, *mut u8, usize, *mut usize) -> KodStatus,
) -> Vec<u8> {
    let mut len = 0;
    let first = unsafe { f(h, ptr::null_mut(), 0, &mut len) };
    if len == 0 {
        assert_eq!(first, KodStatus::Ok);
        return Vec::new();
    }
    assert_eq!(first, KodStatus::BufferTooSmall);
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { f(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    buf
}

fn u32s(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect()
}

fn create_unit(h: *mut KodGeo, level: u8, name: &str, parent: u32) -> u32 {
    let (mut code, mut unit) = (u32::MAX, 0);
    assert_eq!(
        unsafe {
            kod_geo_create_unit(
                h,
                level,
                name.as_ptr(),
                name.len(),
                parent,
                &mut code,
                &mut unit,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(code, 0, "create {name}");
    unit
}

#[test]
fn edit_preview_delta_undo_and_save() {
    let h = create(0);
    let p = create_unit(h, 1, "Nordmark", 0);
    let a = create_unit(h, 2, "Westtal", p);
    let cells = [0u32, 1, 8, 9];
    let mut code = u32::MAX;
    unsafe {
        assert_eq!(
            kod_geo_assign_cells(h, a, cells.as_ptr(), cells.len(), &mut code),
            KodStatus::Ok
        );
    }
    assert_eq!(code, 0);
    assert_eq!(u32s(&read(h, kod_geo_changed_cells)), cells);
    let owners = u32s(&read(h, kod_geo_owners));
    assert_eq!(owners.len(), 32);
    let land = read(h, kod_geo_land);
    assert_eq!((land.len(), land[0], land[2]), (32, 1, 0));
    assert_eq!((owners[0], owners[2]), (a, 0));
    let view = String::from_utf8(read(h, kod_geo_view_json)).unwrap();
    assert!(view.contains("\"name\":\"Westtal\""), "{view}");
    assert!(view.contains("\"errors\":0"), "{view}");

    // Preview of a split before running it.
    let part = [8u32, 9];
    let mut len = 0;
    let mut buf = vec![0u8; 256];
    unsafe {
        assert_eq!(
            kod_geo_preview_json(
                h,
                part.as_ptr(),
                part.len(),
                buf.as_mut_ptr(),
                buf.len(),
                &mut len
            ),
            KodStatus::Ok
        )
    };
    let preview = std::str::from_utf8(&buf[..len]).unwrap();
    assert!(
        preview.contains("\"cells\":2") && preview.contains(&format!("\"owners\":[{a}]")),
        "{preview}"
    );

    let name = "Südtal";
    let mut new = 0;
    unsafe {
        kod_geo_split_unit(
            h,
            a,
            part.as_ptr(),
            part.len(),
            name.as_ptr(),
            name.len(),
            &mut code,
            &mut new,
        )
    };
    assert_eq!(code, 0);
    assert!(new > a);
    let saved = read(h, kod_geo_save);
    unsafe { kod_geo_undo(h, &mut code) };
    assert_eq!(code, 0);
    assert_eq!(u32s(&read(h, kod_geo_changed_cells)), part);
    assert_eq!(u32s(&read(h, kod_geo_owners))[8], a);

    // Rejections report CommandError codes.
    unsafe { kod_geo_assign_cells(h, a, [2u32].as_ptr(), 1, &mut code) };
    assert_eq!(code, 3, "sea cell is an invalid argument");
    unsafe { kod_geo_set_terrain(h, [0u32].as_ptr(), 1, 5, &mut code) };
    assert_eq!(code, 1, "terrain needs sandbox");

    let mut loaded = ptr::null_mut();
    assert_eq!(
        unsafe { kod_geo_load(KOD_ABI_VERSION, saved.as_ptr(), saved.len(), &mut loaded) },
        KodStatus::Ok
    );
    assert_eq!(u32s(&read(loaded, kod_geo_owners))[8], new);
    unsafe {
        kod_geo_destroy(loaded);
        kod_geo_destroy(h);
    }
}

#[test]
fn land_mask_grid_and_sandbox() {
    let mask = [1u8, 1, 0, 1];
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_geo_create(KOD_ABI_VERSION, 2, 2, mask.as_ptr(), 1, &mut h) },
        KodStatus::Ok
    );
    let mut code = u32::MAX;
    unsafe { kod_geo_set_terrain(h, [0u32, 1].as_ptr(), 2, 3, &mut code) };
    assert_eq!(code, 0);
    let kind = "iron";
    unsafe { kod_geo_add_deposit(h, 3, kind.as_ptr(), kind.len(), 500, &mut code) };
    assert_eq!(code, 0);
    let view = String::from_utf8(read(h, kod_geo_view_json)).unwrap();
    assert!(
        view.contains("\"unknown_land_cells\":3") && view.contains("\"undo_depth\":2"),
        "{view}"
    );
    assert_eq!(
        unsafe { kod_geo_create(KOD_ABI_VERSION, 0, 2, mask.as_ptr(), 0, &mut h) },
        KodStatus::InvalidArgument
    );
    assert_eq!(
        unsafe { kod_geo_load(KOD_ABI_VERSION, [1u8, 2, 3].as_ptr(), 3, &mut h) },
        KodStatus::InvalidSave
    );
    assert_eq!(
        unsafe { kod_geo_undo(ptr::null_mut(), &mut code) },
        KodStatus::NullPointer
    );
}
