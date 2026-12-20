//! Resolve semantics for references that are all digits: an all-digit GlobalId must resolve
//! by GlobalId whenever the digits do not name an element (v0.3.3 contract, Session::resolve).

use plumb_core::Session;

/// Minimal IFC4 file: one project, one wall (#5) with an empty Body representation.
/// The wall's GlobalId is replaced per test.
const WALL_TEMPLATE: &str = "ISO-10303-21;
HEADER;
FILE_SCHEMA(('IFC4'));
ENDSEC;
DATA;
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);
#2=IFCCARTESIANPOINT((0.,0.,0.));
#3=IFCAXIS2PLACEMENT3D(#2,$,$);
#4=IFCLOCALPLACEMENT($,#3);
#5=IFCWALL('WALLGID',$,'Empty',$,$,#4,#6,$,.STANDARD.);
#6=IFCPRODUCTDEFINITIONSHAPE($,$,(#7));
#7=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',());
ENDSEC;
END-ISO-10303-21;
";

fn session_with_wall_gid(gid: &str) -> Session {
    let text = WALL_TEMPLATE.replace("WALLGID", gid);
    Session::from_bytes(text.as_bytes()).expect("file parses")
}

/// The GlobalId "0999999999999999999999" is a valid 22-character IFC GlobalId made of digits.
/// As digits it cannot name any element id (it overflows u64), so resolve must fall back to
/// the GlobalId lookup and return the wall (#5).
#[test]
fn resolve_finds_all_digit_global_id() {
    let gid = "0999999999999999999999";
    let session = session_with_wall_gid(gid);
    assert_eq!(
        session.index().by_global_id(gid).map(|info| info.id),
        Some(5),
        "precondition: the index knows the GlobalId"
    );
    assert_eq!(
        session.resolve(gid),
        Some(5),
        "resolve must look an all-digit GlobalId up by GlobalId"
    );
}

/// Overflowing all-digit GlobalId: the largest 22-digit value, far beyond u64.
#[test]
fn resolve_finds_overflowing_all_digit_global_id() {
    let gid = "9999999999999999999999";
    let session = session_with_wall_gid(gid);
    assert_eq!(session.resolve(gid), Some(5));
    assert_eq!(session.resolve(&format!("  {gid}\t")), Some(5));
}

/// The GlobalId "0000000000000000000099" parses as u64 99, which names no element. It must
/// still resolve by GlobalId to the wall.
#[test]
fn resolve_finds_all_digit_global_id_that_parses_but_names_no_element() {
    let gid = "0000000000000000000099";
    let session = session_with_wall_gid(gid);
    assert!(
        session.index().element(99).is_none(),
        "precondition: 99 is no element"
    );
    assert_eq!(session.resolve(gid), Some(5));
    assert_eq!(
        session.resolve(&format!("#{gid}")),
        None,
        "'#' is not part of a GlobalId"
    );
    assert_eq!(session.resolve("99"), None);
    assert_eq!(session.resolve("#99"), None);
}

/// When the digits do name an element, the element id wins over a GlobalId spelled the same.
#[test]
fn resolve_prefers_element_id_over_matching_global_id() {
    let gid = "0000000000000000000007";
    let text = WALL_TEMPLATE
        .replace("WALLGID", gid)
        .replace("#6=IFCPRODUCTDEFINITIONSHAPE", "#7=IFCWALL('OTHERGID',$,'Second',$,$,#4,#6,$,.STANDARD.);\n#6=IFCPRODUCTDEFINITIONSHAPE")
        .replace("#7=IFCSHAPEREPRESENTATION", "#8=IFCSHAPEREPRESENTATION");
    let session = Session::from_bytes(text.as_bytes()).expect("file parses");
    assert_eq!(session.index().element(7).map(|info| info.id), Some(7));
    assert_eq!(
        session.index().by_global_id(gid).map(|info| info.id),
        Some(5)
    );
    assert_eq!(
        session.resolve(gid),
        Some(7),
        "digits naming element 7 resolve to element 7"
    );
    assert_eq!(session.resolve("#5"), Some(5));
}

/// "#<digits>" that names nothing is None, including when the digits overflow u64.
#[test]
fn hash_digits_naming_nothing_resolve_to_none() {
    let session = session_with_wall_gid("0YvctVUKr0kugbFTf53O9L");
    assert_eq!(session.resolve("#999999999"), None);
    assert_eq!(session.resolve("#1"), None);
    assert_eq!(session.resolve("#99999999999999999999999999"), None);
    assert_eq!(session.resolve("99999999999999999999999999"), None);
}

/// Whitespace around an all-digit GlobalId is trimmed before the lookup.
#[test]
fn resolve_trims_whitespace_around_all_digit_global_id() {
    let gid = "0999999999999999999999";
    let session = session_with_wall_gid(gid);
    assert_eq!(session.resolve(&format!("\n{gid} ")), Some(5));
    assert_eq!(session.resolve(&format!(" \t{gid}\r\n")), Some(5));
    assert_eq!(session.resolve("  #5\t"), Some(5));
    assert_eq!(session.resolve("   "), None);
}
