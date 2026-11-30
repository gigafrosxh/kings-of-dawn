//! F-06 symbols through the C ABI.

use std::ptr;

use kod_ffi::symbol::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

type Query = unsafe extern "C" fn(*mut KodSymbol, u32, u8, *mut u8, usize, *mut usize) -> KodStatus;

fn read(h: *mut KodSymbol, owner: u32, slot: u8, f: Query) -> Result<Vec<u8>, KodStatus> {
    let mut len = 0;
    let first = unsafe { f(h, owner, slot, ptr::null_mut(), 0, &mut len) };
    if first != KodStatus::BufferTooSmall {
        return Err(first);
    }
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { f(h, owner, slot, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    Ok(buf)
}

const FLAG: &str = "aspect 3 2\nstripes h #aa1122,#ffffff,#aa1122\nstar #ffd700 500 500 200\n";

#[test]
fn set_render_export_import_and_save() {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_symbol_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    let mut code = u32::MAX;
    unsafe { kod_symbol_set(h, 5, 0, FLAG.as_ptr(), FLAG.len(), &mut code) };
    assert_eq!(code, 0);
    let mut rev = 0;
    unsafe { kod_symbol_revision(h, 5, &mut rev) };
    assert_eq!(rev, 1);
    assert_eq!(
        String::from_utf8(read(h, 5, 0, kod_symbol_get_text).unwrap()).unwrap(),
        FLAG
    );

    // Stored preview equals the draft preview of the same text.
    let mut len = 0;
    let mut stored = vec![0u8; 30 * 20 * 4];
    let mut draft = stored.clone();
    assert_eq!(
        unsafe { kod_symbol_render(h, 5, 0, 30, 20, stored.as_mut_ptr(), stored.len(), &mut len) },
        KodStatus::Ok
    );
    assert_eq!(
        unsafe {
            kod_symbol_render_text(
                FLAG.as_ptr(),
                FLAG.len(),
                30,
                20,
                draft.as_mut_ptr(),
                draft.len(),
                &mut len,
            )
        },
        KodStatus::Ok
    );
    assert_eq!(stored, draft);
    assert_eq!(&stored[0..4], &[0xAA, 0x11, 0x22, 0xFF]);

    // Export, then import as coat of arms of owner 6 with licence.
    let svg = read(h, 5, 0, kod_symbol_export_svg).unwrap();
    let (lic, author, source) = ("own-work", "Test", "eigene Arbeit");
    unsafe {
        kod_symbol_import_svg(
            h,
            6,
            1,
            svg.as_ptr(),
            svg.len(),
            lic.as_ptr(),
            lic.len(),
            author.as_ptr(),
            author.len(),
            source.as_ptr(),
            source.len(),
            &mut code,
        )
    };
    assert_eq!(code, 0);
    assert!(
        String::from_utf8(read(h, 6, 1, kod_symbol_get_text).unwrap())
            .unwrap()
            .contains("shield heater")
    );

    // Invalid draft and missing symbol.
    let bad = "field red";
    unsafe { kod_symbol_set(h, 5, 0, bad.as_ptr(), bad.len(), &mut code) };
    assert_eq!(code, 3);
    assert_eq!(
        unsafe {
            kod_symbol_render_text(bad.as_ptr(), bad.len(), 4, 4, ptr::null_mut(), 0, &mut len)
        },
        KodStatus::InvalidArgument
    );
    assert_eq!(read(h, 9, 0, kod_symbol_get_text), Err(KodStatus::NotFound));

    // Anthem: path traversal rejected, plain file accepted.
    let (title, cc) = ("Morgenrot", "CC0-1.0");
    for (file, expected) in [("../x.ogg", 3), ("hymne.ogg", 0)] {
        unsafe {
            kod_symbol_set_anthem(
                h,
                5,
                title.as_ptr(),
                title.len(),
                file.as_ptr(),
                file.len(),
                cc.as_ptr(),
                cc.len(),
                author.as_ptr(),
                author.len(),
                &mut code,
            )
        };
        assert_eq!(code, expected, "{file}");
    }

    let mut len = 0;
    unsafe { kod_symbol_save(h, ptr::null_mut(), 0, &mut len) };
    let mut saved = vec![0u8; len];
    assert_eq!(
        unsafe { kod_symbol_save(h, saved.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut loaded = ptr::null_mut();
    assert_eq!(
        unsafe { kod_symbol_load(KOD_ABI_VERSION, saved.as_ptr(), saved.len(), &mut loaded) },
        KodStatus::Ok
    );
    assert_eq!(
        String::from_utf8(read(loaded, 5, 0, kod_symbol_get_text).unwrap()).unwrap(),
        FLAG
    );
    unsafe {
        kod_symbol_destroy(loaded);
        kod_symbol_destroy(h);
    }
}
