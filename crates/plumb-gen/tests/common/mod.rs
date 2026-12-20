//! Test helper: a small STEP reader for the text written by `plumb_gen::generate`.
//! It parses `#id=TYPE(args);` lines and resolves placements into world boxes.

use std::collections::HashMap;

pub struct Entity {
    pub id: u64,
    pub ty: String,
    pub args: Vec<String>,
}

/// Splits an argument list at top-level commas, respecting parentheses and quoted strings.
pub fn split_top(s: &str) -> Vec<String> {
    if s.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut cur = String::new();
    for c in s.chars() {
        match c {
            '\'' => {
                in_str = !in_str;
                cur.push(c);
            }
            '(' if !in_str => {
                depth += 1;
                cur.push(c);
            }
            ')' if !in_str => {
                depth -= 1;
                cur.push(c);
            }
            ',' if !in_str && depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn parse_line(line: &str) -> Entity {
    let eq = line.find('=').expect("'=' in entity line");
    let id: u64 = line[1..eq].parse().expect("numeric entity id");
    let body = line[eq + 1..]
        .strip_suffix(';')
        .expect("entity line ends with ';'");
    let open = body.find('(').expect("'(' after entity type");
    assert!(body.ends_with(')'), "entity body ends with ')': {line}");
    let ty = body[..open].to_string();
    let inner = &body[open + 1..body.len() - 1];
    Entity {
        id,
        ty,
        args: split_top(inner),
    }
}

/// All DATA entity lines of a STEP text, in file order.
pub fn entities(text: &str) -> Vec<Entity> {
    text.lines()
        .filter(|l| l.starts_with('#'))
        .map(parse_line)
        .collect()
}

pub struct Model {
    pub ents: Vec<Entity>,
    by_id: HashMap<u64, usize>,
}

impl Model {
    pub fn new(text: &str) -> Model {
        let ents = entities(text);
        let by_id = ents.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        Model { ents, by_id }
    }

    pub fn get(&self, id: u64) -> &Entity {
        &self.ents[*self.by_id.get(&id).expect("referenced entity exists")]
    }

    pub fn of(&self, ty: &str) -> Vec<&Entity> {
        self.ents.iter().filter(|e| e.ty == ty).collect()
    }

    pub fn count(&self, ty: &str) -> usize {
        self.of(ty).len()
    }
}

/// `#12` -> 12.
pub fn r(s: &str) -> u64 {
    s.strip_prefix('#')
        .expect("reference starts with '#'")
        .parse()
        .expect("numeric reference")
}

/// `(#1,#2)` -> [1, 2].
pub fn refs(s: &str) -> Vec<u64> {
    let inner = s
        .strip_prefix('(')
        .and_then(|x| x.strip_suffix(')'))
        .expect("list in parentheses");
    split_top(inner).iter().map(|x| r(x)).collect()
}

/// A STEP real such as `1500.`, `-0.25` or `2.5E-5`.
pub fn num(s: &str) -> f64 {
    assert!(s.contains('.'), "real token must contain '.': {s}");
    s.parse().expect("parsable real")
}

/// Strips the quotes of a STEP string.
pub fn unquote(s: &str) -> String {
    s.strip_prefix('\'')
        .and_then(|x| x.strip_suffix('\''))
        .expect("quoted string")
        .to_string()
}

/// The coordinates of an IFCCARTESIANPOINT.
pub fn point(m: &Model, id: u64) -> Vec<f64> {
    let e = m.get(id);
    assert_eq!(e.ty, "IFCCARTESIANPOINT");
    let inner = e.args[0]
        .strip_prefix('(')
        .and_then(|x| x.strip_suffix(')'))
        .expect("point coordinate list");
    split_top(inner).iter().map(|x| num(x)).collect()
}

/// World origin of a local placement, summed through its parent placements.
pub fn placement_origin(m: &Model, pl: u64) -> [f64; 3] {
    let e = m.get(pl);
    assert_eq!(e.ty, "IFCLOCALPLACEMENT");
    let axis = m.get(r(&e.args[1]));
    assert_eq!(axis.ty, "IFCAXIS2PLACEMENT3D");
    let p = point(m, r(&axis.args[0]));
    let base = if e.args[0] == "$" {
        [0.0; 3]
    } else {
        placement_origin(m, r(&e.args[0]))
    };
    [base[0] + p[0], base[1] + p[1], base[2] + p[2]]
}

/// World box `(min, max)` of a generated element, in model units (millimetres when the file
/// says so). Reads the placement and the extruded rectangle.
pub fn element_box(m: &Model, elem: u64) -> ([f64; 3], [f64; 3]) {
    let e = m.get(elem);
    let origin = placement_origin(m, r(&e.args[5]));
    let pds = m.get(r(&e.args[6]));
    assert_eq!(pds.ty, "IFCPRODUCTDEFINITIONSHAPE");
    let rep = m.get(refs(&pds.args[2])[0]);
    assert_eq!(rep.ty, "IFCSHAPEREPRESENTATION");
    let solid = m.get(refs(&rep.args[3])[0]);
    assert_eq!(solid.ty, "IFCEXTRUDEDAREASOLID");
    let profile = m.get(r(&solid.args[0]));
    assert_eq!(profile.ty, "IFCRECTANGLEPROFILEDEF");
    let depth = num(&solid.args[3]);
    let xdim = num(&profile.args[3]);
    let ydim = num(&profile.args[4]);
    (
        origin,
        [origin[0] + xdim, origin[1] + ydim, origin[2] + depth],
    )
}

/// Name attribute (index 2) of a rooted entity.
pub fn name_of(e: &Entity) -> String {
    unquote(&e.args[2])
}

/// Model units per metre for the file: 1000 when the length unit carries MILLI.
pub fn unit_factor(m: &Model) -> f64 {
    let unit = m
        .of("IFCSIUNIT")
        .into_iter()
        .find(|e| e.args[1] == ".LENGTHUNIT.")
        .expect("length unit");
    if unit.args[2] == ".MILLI." {
        1000.0
    } else {
        1.0
    }
}

/// True if the two boxes overlap with positive volume on every axis.
pub fn overlaps(a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])) -> bool {
    (0..3).all(|i| a.0[i] < b.1[i] - 1e-9 && b.0[i] < a.1[i] - 1e-9)
}

/// Asserts `actual` is within `eps` of `expected`.
pub fn assert_close(actual: f64, expected: f64, eps: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= eps,
        "{what}: expected {expected}, got {actual}"
    );
}

/// Asserts each coordinate of a box matches `expected` (min then max), in model units.
pub fn assert_box(actual: ([f64; 3], [f64; 3]), expected: [[f64; 3]; 2], what: &str) {
    let got = actual.0.iter().chain(actual.1.iter());
    let want = expected[0].iter().chain(expected[1].iter());
    for (i, (g, w)) in got.zip(want).enumerate() {
        assert_close(*g, *w, 1e-6, &format!("{what} coordinate {i}"));
    }
}

/// True for IfcRoot subtypes written by the generator (they carry a GlobalId first).
pub fn is_rooted(ty: &str) -> bool {
    ty.starts_with("IFCREL")
        || [
            "IFCPROJECT",
            "IFCSITE",
            "IFCBUILDING",
            "IFCBUILDINGSTOREY",
            "IFCSLAB",
            "IFCCOLUMN",
            "IFCBEAM",
            "IFCWALL",
            "IFCDOOR",
            "IFCOPENINGELEMENT",
            "IFCDUCTSEGMENT",
            "IFCPROPERTYSET",
        ]
        .contains(&ty)
}

/// Every rooted GlobalId of the file, in file order.
pub fn global_ids(m: &Model) -> Vec<String> {
    m.ents
        .iter()
        .filter(|e| is_rooted(&e.ty))
        .map(|e| unquote(&e.args[0]))
        .collect()
}
