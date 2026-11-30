//! F-08 persons and offices through the C ABI.

use std::ptr;

use kod_ffi::person::*;
use kod_ffi::{KOD_ABI_VERSION, KodStatus};

fn view(h: *mut KodPerson) -> String {
    let mut len = 0;
    assert_eq!(
        unsafe { kod_person_view_json(h, ptr::null_mut(), 0, &mut len) },
        KodStatus::BufferTooSmall
    );
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_person_view_json(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    String::from_utf8(buf).unwrap()
}

fn draft<'a>(name: &'a str, birth: i32, source: &'a str, record: &'a str) -> KodPersonDraft {
    KodPersonDraft {
        name: name.as_ptr(),
        name_len: name.len(),
        birth,
        origin: 1,
        portrait: 11,
        education: 3,
        profession: 1,
        skills: [60, 50, 20, 40, 30],
        charisma: 64,
        loyalty: 78,
        traits: 1 << 2 | 1 << 1,
        beliefs: 1 << 5,
        source: source.as_ptr(),
        source_len: source.len(),
        record: record.as_ptr(),
        record_len: record.len(),
    }
}

fn add(h: *mut KodPerson, d: &KodPersonDraft) -> (u32, u32) {
    let (mut code, mut id) = (u32::MAX, 0);
    assert_eq!(
        unsafe { kod_person_add(h, d, &mut code, &mut id) },
        KodStatus::Ok
    );
    (code, id)
}

fn office(h: *mut KodPerson, polity: u32, kind: u8, title: &str, seats: u8) -> (u32, u32) {
    let (mut code, mut id) = (u32::MAX, 0);
    unsafe {
        kod_person_create_office(
            h,
            polity,
            kind,
            title.as_ptr(),
            title.len(),
            seats,
            &mut code,
            &mut id,
        )
    };
    (code, id)
}

fn appoint(h: *mut KodPerson, office: u32, person: u32, year: i32) -> u32 {
    let mut code = u32::MAX;
    assert_eq!(
        unsafe { kod_person_appoint(h, office, person, year, &mut code) },
        KodStatus::Ok
    );
    code
}

#[test]
fn appointments_follow_the_rules_over_the_abi() {
    let mut h = ptr::null_mut();
    assert_eq!(
        unsafe { kod_person_create(KOD_ABI_VERSION, &mut h) },
        KodStatus::Ok
    );
    let (code, p) = add(h, &draft("Alma Steiner", 1872, "", ""));
    assert_eq!((code, p), (0, 1));
    let (_, q) = add(h, &draft("Bern Holzer", 1880, "", ""));
    let (code, ruler) = office(h, 1, 0, "Bundespräsident", 1);
    assert_eq!(code, 0);
    let (_, court) = office(h, 1, 2, "Verfassungsgericht", 3);
    assert_eq!(
        office(h, 1, 0, "Zweiter", 1).0,
        4,
        "second ruler office: conflict"
    );
    assert_eq!(
        office(h, 1, 9, "x", 1).0,
        u32::MAX,
        "unknown kind rejected before running"
    );

    assert_eq!(appoint(h, ruler, p, 1928), 0);
    assert_eq!(appoint(h, ruler, q, 1928), 4, "no free seat");
    assert_eq!(appoint(h, court, p, 1929), 4, "ruler may not be judge");
    let mut code = u32::MAX;
    unsafe { kod_person_die(h, p, 1956, &mut code) };
    assert_eq!(code, 0);
    assert_eq!(appoint(h, court, p, 1960), 4, "dead person");
    assert_eq!(appoint(h, ruler, q, 1957), 0);

    let v = view(h);
    assert!(
        v.contains("\"name\":\"Alma Steiner\",\"birth\":1872,\"death\":1956"),
        "{v}"
    );
    assert!(
        v.contains(
            "\"title\":\"Bundespräsident\",\"polity\":1,\"kind\":0,\"from\":1928,\"to\":1956"
        ),
        "{v}"
    );
    assert!(v.contains("\"holders\":[2]"), "{v}");
    assert!(v.contains("\"source\":{\"status\":\"fictional\"}"), "{v}");
    assert!(v.ends_with("\"errors\":0}"), "{v}");
    unsafe { kod_person_destroy(h) };
}

#[test]
fn historical_source_required_and_draft_round_trips() {
    let mut h = ptr::null_mut();
    unsafe { kod_person_create(KOD_ABI_VERSION, &mut h) };
    assert_eq!(add(h, &draft("Ohne Datensatz", 1900, "Quelle", "")).0, 3);
    let (code, id) = add(h, &draft("Mit Quelle", 1900, "Beispielquelle", "S. 12"));
    assert_eq!(code, 0);
    let mut bad = draft("Bits", 1900, "", "");
    bad.traits = 1 << 20;
    let mut c = 0;
    assert_eq!(
        unsafe { kod_person_add(h, &bad, &mut c, ptr::null_mut()) },
        KodStatus::InvalidArgument
    );

    let mut out = draft("", 0, "", "");
    assert_eq!(unsafe { kod_person_get(h, id, &mut out) }, KodStatus::Ok);
    let name = unsafe { std::slice::from_raw_parts(out.name, out.name_len) };
    let record = unsafe { std::slice::from_raw_parts(out.record, out.record_len) };
    assert_eq!((name, record), (&b"Mit Quelle"[..], &b"S. 12"[..]));
    assert_eq!(
        (out.traits, out.beliefs, out.skills),
        (0b110, 1 << 5, [60, 50, 20, 40, 30])
    );
    assert_eq!(
        unsafe { kod_person_get(h, 99, &mut out) },
        KodStatus::NotFound
    );
    assert!(
        view(h).contains(
            "\"status\":\"historical\",\"source\":\"Beispielquelle\",\"record\":\"S. 12\""
        )
    );
    unsafe { kod_person_destroy(h) };
}

#[test]
fn generate_save_and_load() {
    let mut h = ptr::null_mut();
    unsafe { kod_person_create(KOD_ABI_VERSION, &mut h) };
    let (mut code, mut first) = (u32::MAX, 0);
    unsafe { kod_person_generate(h, 42, 1, 1936, 12, &mut code, &mut first) };
    assert_eq!((code, first), (0, 1));
    unsafe { kod_person_relate(h, 2, 1, 3, &mut code) };
    assert_eq!(code, 0);
    let before = view(h);
    assert!(
        before.contains("\"relations\":[{\"a\":1,\"b\":2,\"kind\":3}]"),
        "{before}"
    );

    let mut len = 0;
    unsafe { kod_person_save(h, ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_person_save(h, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    let mut g = ptr::null_mut();
    assert_eq!(
        unsafe { kod_person_load(KOD_ABI_VERSION, buf.as_ptr(), len, &mut g) },
        KodStatus::Ok
    );
    assert_eq!(view(g), before);
    buf[len / 2] ^= 0xFF;
    let mut bad = ptr::null_mut();
    assert_eq!(
        unsafe { kod_person_load(KOD_ABI_VERSION, buf.as_ptr(), len, &mut bad) },
        KodStatus::InvalidSave
    );
    unsafe {
        kod_person_destroy(h);
        kod_person_destroy(g);
    }
}

#[test]
fn portrait_renders_over_the_abi() {
    let mut len = 0;
    assert_eq!(
        unsafe { kod_person_render_portrait(7, 64, 80, ptr::null_mut(), 0, &mut len) },
        KodStatus::BufferTooSmall
    );
    assert_eq!(len, 64 * 80 * 4);
    let mut buf = vec![0u8; len];
    assert_eq!(
        unsafe { kod_person_render_portrait(7, 64, 80, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::Ok
    );
    assert_eq!(buf, kod_person::render_portrait(7, 64, 80).unwrap());
    assert_eq!(
        unsafe { kod_person_render_portrait(7, 0, 80, buf.as_mut_ptr(), len, &mut len) },
        KodStatus::InvalidArgument
    );
}
