//! Boss suite for the bug-hunt finding in plumb-core (contract v0.3.3): `resolve` uses digits
//! only when they name an entry, since a GlobalId may be all digits.

use plumb_core::Session;

/// Two walls: #5 with GlobalId `gid5`, and #7 (present only when `with_seven`).
fn session(gid5: &str, with_seven: bool) -> Session {
    let seven = if with_seven {
        "#7=IFCWALL('1Wyq9wrXtIsOESw3KqQMXn',$,'Seven',$,$,#4,$,$,.STANDARD.);\n"
    } else {
        ""
    };
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);\n\
         #2=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #3=IFCAXIS2PLACEMENT3D(#2,$,$);\n\
         #4=IFCLOCALPLACEMENT($,#3);\n\
         #5=IFCWALL('{gid5}',$,'Five',$,$,#4,$,$,.STANDARD.);\n{seven}\
         ENDSEC;\nEND-ISO-10303-21;\n"
    );
    Session::from_bytes(text.as_bytes()).expect("fixture opens")
}

#[test]
fn all_digit_global_id_too_large_for_an_id_resolves_by_global_id() {
    let gid = "0999999999999999999999";
    let s = session(gid, false);
    assert_eq!(s.resolve(gid), Some(5));
    assert_eq!(s.resolve(&format!(" {gid}\n")), Some(5));
}

#[test]
fn all_digit_global_id_naming_no_element_resolves_by_global_id() {
    let gid = "0000000000000000000007";
    let s = session(gid, false);
    assert_eq!(s.resolve(gid), Some(5));
}

#[test]
fn digits_naming_an_element_win_over_an_equal_global_id() {
    let gid = "0000000000000000000007";
    let s = session(gid, true);
    assert_eq!(s.resolve(gid), Some(7));
    assert_eq!(s.resolve("#7"), Some(7));
    assert_eq!(s.resolve("5"), Some(5));
}

#[test]
fn digits_naming_nothing_and_no_global_id_resolve_to_none() {
    let s = session("2O2Fr$t4X7Zf8NOew3FNtn", false);
    assert_eq!(s.resolve("#99"), None);
    assert_eq!(s.resolve("99"), None);
    assert_eq!(s.resolve("99999999999999999999999"), None);
    assert_eq!(s.resolve(""), None);
}
