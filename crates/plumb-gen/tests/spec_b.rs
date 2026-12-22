#![allow(clippy::needless_range_loop, clippy::field_reassign_with_default)]
//! Independent acceptance suite "B" for plumb-gen.
//!
//! Black-box: only plumb_gen's public API, plumb_ifc's GUID helpers and std.
//! Every expected value is derived from docs/ARCHITECTURE.md, section
//! "plumb-gen: synthetic IFC4 building" (and "Rules for every crate").
//! The STEP text is read by a small local reader defined below.
#![allow(dead_code)]

use plumb_gen::{generate, GenOptions, GenSummary};
use plumb_ifc::{global_id_to_u128, new_global_id, u128_to_global_id};
use std::collections::{BTreeMap, HashSet};

// ---------------------------------------------------------------------------
// Local STEP reader (plumb-step must not be used by plumb-gen tests).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Null,
    Derived,
    Ref(u64),
    Str(String),
    Enum(String),
    Num(f64),
    List(Vec<Arg>),
    Typed(String, Box<Arg>),
}

#[derive(Debug, Clone)]
struct Ent {
    id: u64,
    ty: String,
    args: Vec<Arg>,
}

struct File {
    header: Vec<(String, Vec<Arg>)>,
    ids: Vec<u64>,
    ents: BTreeMap<u64, Ent>,
}

struct Reader<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.s.get(self.i).copied()
    }

    fn fail(&self, what: &str) -> ! {
        let end = (self.i + 60).min(self.s.len());
        panic!(
            "STEP parse error at byte {}: {} near {:?}",
            self.i,
            what,
            String::from_utf8_lossy(&self.s[self.i..end])
        );
    }

    fn eat(&mut self, c: u8) {
        if self.peek() == Some(c) {
            self.i += 1;
        } else {
            self.fail(&format!("expected '{}'", c as char));
        }
    }

    fn eat_str(&mut self, lit: &str) {
        self.ws();
        if self.s[self.i..].starts_with(lit.as_bytes()) {
            self.i += lit.len();
        } else {
            self.fail(&format!("expected {lit}"));
        }
    }

    fn ident(&mut self) -> String {
        self.ws();
        let start = self.i;
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_alphanumeric()
                || self.s[self.i] == b'_'
                || self.s[self.i] == b'-')
        {
            self.i += 1;
        }
        if self.i == start {
            self.fail("expected identifier");
        }
        String::from_utf8_lossy(&self.s[start..self.i]).to_ascii_uppercase()
    }

    fn uint(&mut self) -> u64 {
        self.ws();
        let start = self.i;
        while self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
            self.i += 1;
        }
        if self.i == start {
            self.fail("expected digits");
        }
        String::from_utf8_lossy(&self.s[start..self.i])
            .parse()
            .unwrap_or_else(|_| self.fail("id out of range"))
    }

    fn number(&mut self) -> f64 {
        self.ws();
        let start = self.i;
        while self.i < self.s.len()
            && matches!(
                self.s[self.i],
                b'0'..=b'9' | b'.' | b'+' | b'-' | b'e' | b'E'
            )
        {
            self.i += 1;
        }
        let raw = String::from_utf8_lossy(&self.s[start..self.i]).to_string();
        let mut t = raw.replace(".E", ".0E").replace(".e", ".0e");
        if t.starts_with('.') || t.starts_with("-.") || t.starts_with("+.") {
            t = t.replacen('.', "0.", 1);
        }
        if t.ends_with('.') {
            t.push('0');
        }
        match t.parse::<f64>() {
            Ok(v) => v,
            Err(_) => self.fail("bad number"),
        }
    }

    fn string(&mut self) -> String {
        // at the opening quote
        self.i += 1;
        let mut out = Vec::new();
        loop {
            if self.i >= self.s.len() {
                self.fail("unterminated string");
            }
            let b = self.s[self.i];
            if b == b'\'' {
                if self.s.get(self.i + 1) == Some(&b'\'') {
                    out.push(b'\'');
                    self.i += 2;
                } else {
                    self.i += 1;
                    break;
                }
            } else {
                out.push(b);
                self.i += 1;
            }
        }
        String::from_utf8_lossy(&out).to_string()
    }

    fn arg(&mut self) -> Arg {
        let c = match self.peek() {
            Some(c) => c,
            None => self.fail("unexpected end of file"),
        };
        match c {
            b'$' => {
                self.i += 1;
                Arg::Null
            }
            b'*' => {
                self.i += 1;
                Arg::Derived
            }
            b'#' => {
                self.i += 1;
                Arg::Ref(self.uint())
            }
            b'\'' => Arg::Str(self.string()),
            b'.' if self
                .s
                .get(self.i + 1)
                .is_some_and(|b| b.is_ascii_alphabetic()) =>
            {
                self.i += 1;
                let start = self.i;
                while self.i < self.s.len() && self.s[self.i] != b'.' {
                    self.i += 1;
                }
                let name = String::from_utf8_lossy(&self.s[start..self.i]).to_string();
                self.eat(b'.');
                Arg::Enum(name)
            }
            b'(' => {
                self.i += 1;
                Arg::List(self.list_tail())
            }
            b'0'..=b'9' | b'-' | b'+' | b'.' => Arg::Num(self.number()),
            b'A'..=b'Z' | b'a'..=b'z' => {
                let name = self.ident();
                self.eat(b'(');
                let inner = self.arg();
                self.eat(b')');
                Arg::Typed(name, Box::new(inner))
            }
            _ => self.fail("unexpected token"),
        }
    }

    // called after '(' has been consumed
    fn list_tail(&mut self) -> Vec<Arg> {
        let mut v = Vec::new();
        if self.peek() == Some(b')') {
            self.i += 1;
            return v;
        }
        loop {
            v.push(self.arg());
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b')') => {
                    self.i += 1;
                    return v;
                }
                _ => self.fail("expected ',' or ')'"),
            }
        }
    }
}

fn parse_file(text: &str) -> File {
    let mut r = Reader {
        s: text.as_bytes(),
        i: 0,
    };
    r.eat_str("ISO-10303-21;");
    r.eat_str("HEADER;");
    let mut header = Vec::new();
    loop {
        r.ws();
        if r.s[r.i..].starts_with(b"ENDSEC;") {
            r.i += 7;
            break;
        }
        let name = r.ident();
        r.eat(b'(');
        let args = r.list_tail();
        r.eat(b';');
        header.push((name, args));
    }
    r.eat_str("DATA;");
    let mut ids = Vec::new();
    let mut ents = BTreeMap::new();
    loop {
        r.ws();
        if r.s[r.i..].starts_with(b"ENDSEC;") {
            r.i += 7;
            break;
        }
        r.eat(b'#');
        let id = r.uint();
        r.eat(b'=');
        let ty = r.ident();
        r.eat(b'(');
        let args = r.list_tail();
        r.eat(b';');
        ids.push(id);
        if ents.insert(id, Ent { id, ty, args }).is_some() {
            panic!("duplicate entity id #{id}");
        }
    }
    r.eat_str("END-ISO-10303-21;");
    File { header, ids, ents }
}

impl File {
    fn ent(&self, id: u64) -> &Ent {
        self.ents
            .get(&id)
            .unwrap_or_else(|| panic!("dangling reference #{id}"))
    }

    fn deref(&self, a: &Arg) -> &Ent {
        match a {
            Arg::Ref(id) => self.ent(*id),
            other => panic!("expected a reference, got {other:?}"),
        }
    }

    fn of(&self, ty: &str) -> Vec<&Ent> {
        self.ents.values().filter(|e| e.ty == ty).collect()
    }

    fn count(&self, ty: &str) -> usize {
        self.of(ty).len()
    }
}

fn num(a: &Arg) -> f64 {
    match a {
        Arg::Num(v) => *v,
        Arg::Typed(_, inner) => num(inner),
        other => panic!("expected a number, got {other:?}"),
    }
}

fn text(a: &Arg) -> String {
    match a {
        Arg::Str(s) => s.clone(),
        Arg::Typed(_, inner) => text(inner),
        other => panic!("expected a string, got {other:?}"),
    }
}

fn en(a: &Arg) -> String {
    match a {
        Arg::Enum(s) => s.clone(),
        other => panic!("expected an enumeration, got {other:?}"),
    }
}

fn list(a: &Arg) -> &[Arg] {
    match a {
        Arg::List(v) => v,
        other => panic!("expected a list, got {other:?}"),
    }
}

fn rid(a: &Arg) -> u64 {
    match a {
        Arg::Ref(id) => *id,
        other => panic!("expected a reference, got {other:?}"),
    }
}

fn refs(a: &Arg) -> Vec<u64> {
    list(a).iter().map(rid).collect()
}

fn nums(a: &Arg) -> Vec<f64> {
    list(a).iter().map(num).collect()
}

fn is_null(a: &Arg) -> bool {
    matches!(a, Arg::Null)
}

fn opt_enum(a: &Arg) -> Option<String> {
    match a {
        Arg::Enum(s) => Some(s.clone()),
        _ => None,
    }
}

fn opt_name(e: &Ent) -> String {
    match &e.args[2] {
        Arg::Str(s) => s.clone(),
        _ => String::new(),
    }
}

fn header<'a>(f: &'a File, name: &str) -> &'a [Arg] {
    f.header
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, a)| a.as_slice())
        .unwrap_or_else(|| panic!("header entry {name} missing"))
}

fn visit_refs(a: &Arg, out: &mut Vec<u64>) {
    match a {
        Arg::Ref(id) => out.push(*id),
        Arg::List(v) => v.iter().for_each(|x| visit_refs(x, out)),
        Arg::Typed(_, inner) => visit_refs(inner, out),
        _ => {}
    }
}

fn arity(f: &File, ty: &str, n: usize) {
    let es = f.of(ty);
    assert!(!es.is_empty(), "no {ty} instances in the file");
    for e in es {
        assert_eq!(e.args.len(), n, "{ty} #{} must have {n} attributes", e.id);
    }
}

// ---------------------------------------------------------------------------
// Geometry helpers (frames, placements, boxes), all in file units.
// ---------------------------------------------------------------------------

type V3 = [f64; 3];
type Bx = (V3, V3);

#[derive(Clone, Copy, Debug)]
struct Frame {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
}

const IDENT: Frame = Frame {
    o: [0.0; 3],
    x: [1.0, 0.0, 0.0],
    y: [0.0, 1.0, 0.0],
    z: [0.0, 0.0, 1.0],
};

fn vadd(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vsub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vscale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vdot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vcross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn vunit(a: V3) -> V3 {
    let l = vdot(a, a).sqrt();
    if l < 1e-15 {
        [0.0; 3]
    } else {
        vscale(a, 1.0 / l)
    }
}

fn apply(f: &Frame, p: V3) -> V3 {
    let mut r = f.o;
    for k in 0..3 {
        r[k] += f.x[k] * p[0] + f.y[k] * p[1] + f.z[k] * p[2];
    }
    r
}

fn apply_dir(f: &Frame, v: V3) -> V3 {
    let mut r = [0.0; 3];
    for k in 0..3 {
        r[k] = f.x[k] * v[0] + f.y[k] * v[1] + f.z[k] * v[2];
    }
    r
}

// child expressed in parent's coordinates -> child expressed in the world
fn compose(child: &Frame, parent: &Frame) -> Frame {
    Frame {
        o: apply(parent, child.o),
        x: apply_dir(parent, child.x),
        y: apply_dir(parent, child.y),
        z: apply_dir(parent, child.z),
    }
}

fn point3(f: &File, a: &Arg) -> V3 {
    let e = f.deref(a);
    assert_eq!(e.ty, "IFCCARTESIANPOINT");
    let v = nums(&e.args[0]);
    [v[0], v[1], v.get(2).copied().unwrap_or(0.0)]
}

fn point2(f: &File, a: &Arg) -> (f64, f64) {
    let e = f.deref(a);
    assert_eq!(e.ty, "IFCCARTESIANPOINT");
    let v = nums(&e.args[0]);
    assert_eq!(v.len(), 2, "2D point must have two coordinates");
    (v[0], v[1])
}

fn direction(f: &File, a: &Arg) -> V3 {
    let e = f.deref(a);
    assert_eq!(e.ty, "IFCDIRECTION");
    let v = nums(&e.args[0]);
    [v[0], v[1], v.get(2).copied().unwrap_or(0.0)]
}

fn placement3(f: &File, a: &Arg) -> Frame {
    let e = f.deref(a);
    assert_eq!(e.ty, "IFCAXIS2PLACEMENT3D");
    let o = point3(f, &e.args[0]);
    let z = if is_null(&e.args[1]) {
        [0.0, 0.0, 1.0]
    } else {
        vunit(direction(f, &e.args[1]))
    };
    let xr = if is_null(&e.args[2]) {
        [1.0, 0.0, 0.0]
    } else {
        direction(f, &e.args[2])
    };
    let x = vunit(vsub(xr, vscale(z, vdot(xr, z))));
    let y = vcross(z, x);
    Frame { o, x, y, z }
}

fn placement_world(f: &File, id: u64) -> Frame {
    let e = f.ent(id);
    assert_eq!(e.ty, "IFCLOCALPLACEMENT", "placement #{id}");
    let local = placement3(f, &e.args[1]);
    if is_null(&e.args[0]) {
        local
    } else {
        compose(&local, &placement_world(f, rid(&e.args[0])))
    }
}

fn rel_to(f: &File, placement: u64) -> Option<u64> {
    match &f.ent(placement).args[0] {
        Arg::Ref(id) => Some(*id),
        _ => None,
    }
}

fn body_solid<'a>(f: &'a File, e: &Ent) -> &'a Ent {
    let pds = f.deref(&e.args[6]);
    assert_eq!(pds.ty, "IFCPRODUCTDEFINITIONSHAPE");
    let body = refs(&pds.args[2])
        .into_iter()
        .map(|id| f.ent(id))
        .find(|r| matches!(&r.args[1], Arg::Str(s) if s == "Body"))
        .unwrap_or_else(|| panic!("#{} has no 'Body' representation", e.id));
    assert_eq!(body.ty, "IFCSHAPEREPRESENTATION");
    let items = refs(&body.args[3]);
    assert_eq!(items.len(), 1, "Body holds one item");
    let solid = f.ent(items[0]);
    assert_eq!(solid.ty, "IFCEXTRUDEDAREASOLID");
    solid
}

fn profile_centre(f: &File, prof: &Ent) -> (f64, f64) {
    let p2 = f.deref(&prof.args[2]);
    assert_eq!(p2.ty, "IFCAXIS2PLACEMENT2D");
    point2(f, &p2.args[0])
}

// World-space min and max corners of an element, computed by resolving
// its placement chain, its profile and its extrusion.
fn element_box(f: &File, e: &Ent) -> Bx {
    let base = placement_world(f, rid(&e.args[5]));
    let solid = body_solid(f, e);
    let solid_pos = if is_null(&solid.args[1]) {
        IDENT
    } else {
        placement3(f, &solid.args[1])
    };
    let ext = direction(f, &solid.args[2]);
    let depth = num(&solid.args[3]);
    let prof = f.deref(&solid.args[0]);
    assert_eq!(prof.ty, "IFCRECTANGLEPROFILEDEF");
    let (cx, cy) = profile_centre(f, prof);
    let dx = num(&prof.args[3]);
    let dy = num(&prof.args[4]);
    let m = compose(&solid_pos, &base);
    let mut mn = [f64::INFINITY; 3];
    let mut mx = [f64::NEG_INFINITY; 3];
    for sx in [-0.5, 0.5] {
        for sy in [-0.5, 0.5] {
            for t in [0.0, 1.0] {
                let lp = vadd([cx + sx * dx, cy + sy * dy, 0.0], vscale(ext, depth * t));
                let w = apply(&m, lp);
                for k in 0..3 {
                    mn[k] = mn[k].min(w[k]);
                    mx[k] = mx[k].max(w[k]);
                }
            }
        }
    }
    (mn, mx)
}

const PRODUCTS: &[&str] = &[
    "IFCSLAB",
    "IFCCOLUMN",
    "IFCBEAM",
    "IFCWALL",
    "IFCDOOR",
    "IFCDUCTSEGMENT",
    "IFCOPENINGELEMENT",
];

const ROOTED: &[&str] = &[
    "IFCPROJECT",
    "IFCSITE",
    "IFCBUILDING",
    "IFCBUILDINGSTOREY",
    "IFCCOLUMN",
    "IFCBEAM",
    "IFCSLAB",
    "IFCWALL",
    "IFCDOOR",
    "IFCDUCTSEGMENT",
    "IFCOPENINGELEMENT",
    "IFCRELAGGREGATES",
    "IFCRELCONTAINEDINSPATIALSTRUCTURE",
    "IFCRELVOIDSELEMENT",
    "IFCRELFILLSELEMENT",
    "IFCRELDEFINESBYPROPERTIES",
    "IFCPROPERTYSET",
];

// Key "TYPE|NAME" and the world box. Beams and openings are keyed by type only:
// their names and numbering are not part of the contract, so they are matched as a multiset.
fn boxes(f: &File) -> Vec<(String, Bx)> {
    f.ents
        .values()
        .filter(|e| PRODUCTS.contains(&e.ty.as_str()))
        .map(|e| {
            let name = match e.ty.as_str() {
                "IFCBEAM" | "IFCOPENINGELEMENT" => String::new(),
                _ => opt_name(e),
            };
            (format!("{}|{}", e.ty, name), element_box(f, e))
        })
        .collect()
}

fn box_of(f: &File, key: &str) -> Bx {
    let hits: Vec<Bx> = boxes(f)
        .into_iter()
        .filter(|(k, _)| k == key)
        .map(|(_, b)| b)
        .collect();
    assert_eq!(hits.len(), 1, "expected exactly one element {key}");
    hits[0]
}

// ---------------------------------------------------------------------------
// Oracle: the contract's model, in metres, scaled to file units.
// ---------------------------------------------------------------------------

struct Exp {
    key: String,
    mn: V3,
    mx: V3,
}

fn ex(ty: &str, name: String, mn: V3, mx: V3, sc: f64) -> Exp {
    Exp {
        key: format!("{ty}|{name}"),
        mn: mn.map(|v| v * sc),
        mx: mx.map(|v| v * sc),
    }
}

fn scale_of(o: &GenOptions) -> f64 {
    if o.millimetres {
        1000.0
    } else {
        1.0
    }
}

fn expected(o: &GenOptions) -> Vec<Exp> {
    let sc = scale_of(o);
    let bs = o.bay_size;
    let h = o.storey_height;
    let bx = o.bays_x as usize;
    let by = o.bays_y as usize;
    let xx = bx as f64 * bs; // X
    let yy = by as f64 * bs; // Y
    let mut out = Vec::new();
    for k in 0..o.storeys as usize {
        let zk = k as f64 * h;
        let zt = zk + h;
        let l = k + 1;
        out.push(ex(
            "IFCSLAB",
            format!("Slab L{l}"),
            [-0.4, -0.4, zk - 0.25],
            [xx + 0.4, yy + 0.4, zk],
            sc,
        ));
        for i in 0..=bx {
            for j in 0..=by {
                let (x, y) = (i as f64 * bs, j as f64 * bs);
                out.push(ex(
                    "IFCCOLUMN",
                    format!("C-L{l}-{i}-{j}"),
                    [x - 0.2, y - 0.2, zk],
                    [x + 0.2, y + 0.2, zt - 0.75],
                    sc,
                ));
            }
        }
        // beams along x on line y_j
        for j in 0..=by {
            for i in 0..bx {
                let (x0, x1, y) = (i as f64 * bs, (i + 1) as f64 * bs, j as f64 * bs);
                out.push(ex(
                    "IFCBEAM",
                    String::new(),
                    [x0 + 0.2, y - 0.15, zt - 0.75],
                    [x1 - 0.2, y + 0.15, zt - 0.25],
                    sc,
                ));
            }
        }
        // beams along y on line x_i
        for i in 0..=bx {
            for j in 0..by {
                let (x, y0, y1) = (i as f64 * bs, j as f64 * bs, (j + 1) as f64 * bs);
                out.push(ex(
                    "IFCBEAM",
                    String::new(),
                    [x - 0.15, y0 + 0.2, zt - 0.75],
                    [x + 0.15, y1 - 0.2, zt - 0.25],
                    sc,
                ));
            }
        }
        out.push(ex(
            "IFCWALL",
            format!("W-L{l}-S"),
            [-0.4, -0.4, zk],
            [xx + 0.4, -0.2, zt - 0.25],
            sc,
        ));
        out.push(ex(
            "IFCWALL",
            format!("W-L{l}-N"),
            [-0.4, yy + 0.2, zk],
            [xx + 0.4, yy + 0.4, zt - 0.25],
            sc,
        ));
        out.push(ex(
            "IFCWALL",
            format!("W-L{l}-W"),
            [-0.4, -0.2, zk],
            [-0.2, yy + 0.2, zt - 0.25],
            sc,
        ));
        out.push(ex(
            "IFCWALL",
            format!("W-L{l}-E"),
            [xx + 0.2, -0.2, zk],
            [xx + 0.4, yy + 0.2, zt - 0.25],
            sc,
        ));
        let door_mn = [bs / 2.0 - 0.45, -0.4, zk];
        let door_mx = [bs / 2.0 + 0.45, -0.2, zk + 2.1];
        out.push(ex("IFCDOOR", format!("D-L{l}"), door_mn, door_mx, sc));
        out.push(ex("IFCOPENINGELEMENT", String::new(), door_mn, door_mx, sc));
        for d in 0..o.ducts_per_storey as usize {
            let j = d % by;
            let yd = (j as f64 + 0.5) * bs + 0.6 * ((d / by) as f64);
            let (z0, z1) = if o.clash_ducts && d % 2 == 0 {
                (zt - 0.65, zt - 0.35)
            } else {
                (zt - 1.15, zt - 0.85)
            };
            out.push(ex(
                "IFCDUCTSEGMENT",
                format!("Duct L{l}-{}", d + 1),
                [0.5, yd - 0.2, z0],
                [xx - 0.5, yd + 0.2, z1],
                sc,
            ));
        }
    }
    out
}

fn f64_close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn v_close(a: V3, b: V3) -> bool {
    (0..3).all(|k| f64_close(a[k], b[k]))
}

// Every expected element must match exactly one actual element with the same
// key and box, and nothing may be left over. Order is not compared.
fn match_all(label: &str, want: Vec<(String, Bx)>, got: Vec<(String, Bx)>) {
    let mut rest = got;
    for (k, b) in &want {
        let pos = rest
            .iter()
            .position(|(gk, gb)| gk == k && v_close(gb.0, b.0) && v_close(gb.1, b.1));
        match pos {
            Some(i) => {
                rest.swap_remove(i);
            }
            None => panic!(
                "{label}: no element {k} with box {:?}..{:?}; {} actual elements unmatched",
                b.0,
                b.1,
                rest.len()
            ),
        }
    }
    assert!(
        rest.is_empty(),
        "{label}: {} unexpected elements, first {:?}",
        rest.len(),
        rest.first()
    );
}

fn want_boxes(o: &GenOptions) -> Vec<(String, Bx)> {
    expected(o)
        .into_iter()
        .map(|e| (e.key, (e.mn, e.mx)))
        .collect()
}

fn assert_geometry(o: &GenOptions) {
    let (_, _, f) = gen(o);
    match_all(&format!("{o:?}"), want_boxes(o), boxes(&f));
}

// ---------------------------------------------------------------------------
// Generation helpers
// ---------------------------------------------------------------------------

fn gen(o: &GenOptions) -> (String, GenSummary, File) {
    let (text, s) = generate(o);
    let f = parse_file(&text);
    (text, s, f)
}

fn opts(storeys: u32, bays_x: u32, bays_y: u32, ducts: u32, clash: bool, mm: bool) -> GenOptions {
    GenOptions {
        storeys,
        bays_x,
        bays_y,
        bay_size: 6.0,
        storey_height: 3.5,
        ducts_per_storey: ducts,
        clash_ducts: clash,
        millimetres: mm,
        seed: 1,
    }
}

fn sets() -> Vec<GenOptions> {
    vec![
        GenOptions::default(),
        opts(1, 1, 1, 0, true, true),
        opts(1, 1, 1, 2, true, false),
        opts(2, 2, 1, 3, true, true),
        opts(3, 4, 3, 5, false, false),
        opts(2, 5, 2, 4, true, true),
        opts(1, 3, 1, 1, true, false),
        opts(2, 1, 3, 2, true, true),
        opts(4, 3, 2, 0, false, true),
    ]
}

// Entity types that carry a GlobalId (IfcRoot descendants written by plumb-gen).
fn with_global_id(f: &File) -> Vec<&Ent> {
    f.ents
        .values()
        .filter(|e| ROOTED.contains(&e.ty.as_str()))
        .collect()
}

fn containment(f: &File) -> Vec<(u64, Vec<u64>)> {
    f.of("IFCRELCONTAINEDINSPATIALSTRUCTURE")
        .iter()
        .map(|r| (rid(&r.args[5]), refs(&r.args[4])))
        .collect()
}

fn storey_of(f: &File, elem: u64) -> u64 {
    let hits: Vec<u64> = containment(f)
        .into_iter()
        .filter(|(_, els)| els.contains(&elem))
        .map(|(st, _)| st)
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "element #{elem} must be in exactly one storey"
    );
    hits[0]
}

fn pset_of(f: &File, elem: u64) -> (String, BTreeMap<String, Arg>) {
    let rels: Vec<&Ent> = f
        .of("IFCRELDEFINESBYPROPERTIES")
        .into_iter()
        .filter(|r| refs(&r.args[4]).contains(&elem))
        .collect();
    assert_eq!(
        rels.len(),
        1,
        "#{elem} must have exactly one property-set relation"
    );
    let ps = f.deref(&rels[0].args[5]);
    assert_eq!(ps.ty, "IFCPROPERTYSET");
    let mut m = BTreeMap::new();
    for p in refs(&ps.args[4]) {
        let pe = f.ent(p);
        assert_eq!(pe.ty, "IFCPROPERTYSINGLEVALUE");
        m.insert(text(&pe.args[0]), pe.args[2].clone());
    }
    (text(&ps.args[2]), m)
}

fn named_ids(f: &File, ty: &str, name: &str) -> u64 {
    let hits: Vec<u64> = f
        .of(ty)
        .into_iter()
        .filter(|e| opt_name(e) == name)
        .map(|e| e.id)
        .collect();
    assert_eq!(hits.len(), 1, "exactly one {ty} named {name}");
    hits[0]
}

fn overlaps(a: &Bx, b: &Bx) -> bool {
    (0..3).all(|k| a.0[k] < b.1[k] && b.0[k] < a.1[k])
}

fn geometric_duct_beam_overlaps(f: &File) -> usize {
    let all = boxes(f);
    let ducts: Vec<Bx> = all
        .iter()
        .filter(|(k, _)| k.starts_with("IFCDUCTSEGMENT"))
        .map(|(_, b)| *b)
        .collect();
    let beams: Vec<Bx> = all
        .iter()
        .filter(|(k, _)| k.starts_with("IFCBEAM"))
        .map(|(_, b)| *b)
        .collect();
    ducts
        .iter()
        .map(|d| beams.iter().filter(|b| overlaps(d, b)).count())
        .sum()
}

// ---------------------------------------------------------------------------
// Header and options
// ---------------------------------------------------------------------------

#[test]
fn header_has_iso_framing_and_end_marker() {
    let (text, _) = generate(&GenOptions::default());
    assert!(
        text.starts_with("ISO-10303-21;"),
        "file must start with the Part 21 marker"
    );
    assert!(text.contains("HEADER;") && text.contains("DATA;"));
    assert!(text.trim_end().ends_with("END-ISO-10303-21;"));
}

#[test]
fn header_file_description_is_design_transfer_view() {
    let (_, _, f) = gen(&GenOptions::default());
    let fd = header(&f, "FILE_DESCRIPTION");
    let descs = list(&fd[0]);
    assert!(
        descs.contains(&Arg::Str("ViewDefinition [DesignTransferView]".into())),
        "FILE_DESCRIPTION must name the DesignTransferView"
    );
    assert_eq!(text(&fd[1]), "2;1");
}

#[test]
fn header_file_name_is_plumb_gen_ifc() {
    let (_, _, f) = gen(&GenOptions::default());
    let fname = header(&f, "FILE_NAME");
    assert_eq!(fname[0], Arg::Str("plumb-gen.ifc".into()));
}

#[test]
fn header_originating_system_is_plumb_gen() {
    // FILE_NAME(name, time stamp, author, organization, preprocessor, originating system, authorization)
    let (_, _, f) = gen(&GenOptions::default());
    let fname = header(&f, "FILE_NAME");
    assert_eq!(fname[5], Arg::Str("plumb-gen".into()));
}

#[test]
fn header_file_schema_is_ifc4() {
    let (_, _, f) = gen(&GenOptions::default());
    let schema = header(&f, "FILE_SCHEMA");
    assert!(list(&schema[0]).contains(&Arg::Str("IFC4".into())));
}

#[test]
fn header_identical_for_metres_and_millimetres() {
    let (_, _, a) = gen(&opts(1, 2, 2, 1, true, true));
    let (_, _, b) = gen(&opts(1, 2, 2, 1, true, false));
    assert_eq!(a.header.len(), b.header.len());
    for (x, y) in a.header.iter().zip(b.header.iter()) {
        assert_eq!(x, y, "header entries must not depend on the unit option");
    }
}

#[test]
fn default_options_match_contract() {
    assert_eq!(
        GenOptions::default(),
        GenOptions {
            storeys: 3,
            bays_x: 4,
            bays_y: 3,
            bay_size: 6.0,
            storey_height: 3.5,
            ducts_per_storey: 2,
            clash_ducts: true,
            millimetres: true,
            seed: 1,
        }
    );
}

// ---------------------------------------------------------------------------
// Summary and per-type counts
// ---------------------------------------------------------------------------

#[test]
fn one_storey_one_by_one_no_ducts_summary_values() {
    // columns (1+1)(1+1)=4; beams 1*(1+1)+1*(1+1)=4; slab 1; walls 4; door 1; ducts 0.
    let (_, s, f) = gen(&opts(1, 1, 1, 0, true, true));
    assert_eq!(
        s,
        GenSummary {
            storeys: 1,
            columns: 4,
            beams: 4,
            slabs: 1,
            walls: 4,
            doors: 1,
            ducts: 0,
            expected_duct_beam_clashes: 0,
            entities: f.ids.len(),
        }
    );
}

#[test]
fn one_storey_one_by_one_no_ducts_text_counts() {
    let (_, _, f) = gen(&opts(1, 1, 1, 0, true, false));
    assert_eq!(f.count("IFCBUILDINGSTOREY"), 1);
    assert_eq!(f.count("IFCCOLUMN"), 4);
    assert_eq!(f.count("IFCBEAM"), 4);
    assert_eq!(f.count("IFCSLAB"), 1);
    assert_eq!(f.count("IFCWALL"), 4);
    assert_eq!(f.count("IFCDOOR"), 1);
    assert_eq!(f.count("IFCOPENINGELEMENT"), 1);
    assert_eq!(f.count("IFCDUCTSEGMENT"), 0);
}

#[test]
fn default_summary_values() {
    // per storey: columns 5*4=20, beams 4*4+3*5=31, ducts 2.
    // Clashes: 3 storeys x ceil(2/2)=1 x (4-1) = 9.
    let (_, s, f) = gen(&GenOptions::default());
    assert_eq!(
        s,
        GenSummary {
            storeys: 3,
            columns: 60,
            beams: 93,
            slabs: 3,
            walls: 12,
            doors: 3,
            ducts: 6,
            expected_duct_beam_clashes: 9,
            entities: f.ids.len(),
        }
    );
}

#[test]
fn summary_counts_match_text_for_every_option_set() {
    for o in sets() {
        let (_, s, f) = gen(&o);
        assert_eq!(f.count("IFCBUILDINGSTOREY"), s.storeys, "{o:?}");
        assert_eq!(f.count("IFCCOLUMN"), s.columns, "{o:?}");
        assert_eq!(f.count("IFCBEAM"), s.beams, "{o:?}");
        assert_eq!(f.count("IFCSLAB"), s.slabs, "{o:?}");
        assert_eq!(f.count("IFCWALL"), s.walls, "{o:?}");
        assert_eq!(f.count("IFCDOOR"), s.doors, "{o:?}");
        assert_eq!(f.count("IFCDUCTSEGMENT"), s.ducts, "{o:?}");
        assert_eq!(
            f.count("IFCOPENINGELEMENT"),
            s.doors,
            "one opening per door: {o:?}"
        );
    }
}

#[test]
fn summary_column_and_beam_formulas_for_non_square_grid() {
    // 2 storeys, 5 x 2 bays: columns 2*(6*3)=36; beams 2*(5*3 + 2*6)=2*27=54.
    let (_, s, _) = gen(&opts(2, 5, 2, 0, true, true));
    assert_eq!(s.columns, 36);
    assert_eq!(s.beams, 54);
}

#[test]
fn summary_clash_formula_three_ducts_per_storey() {
    // ceil(3/2)=2 even ducts (d=0,2); 2 storeys x 2 x (4-1) = 12.
    let (_, s, _) = gen(&opts(2, 4, 3, 3, true, true));
    assert_eq!(s.expected_duct_beam_clashes, 12);
}

#[test]
fn summary_clash_formula_one_duct_per_storey() {
    // ceil(1/2)=1 even duct; 3 storeys x 1 x (2-1) = 3.
    let (_, s, _) = gen(&opts(3, 2, 2, 1, true, true));
    assert_eq!(s.expected_duct_beam_clashes, 3);
}

#[test]
fn summary_clash_zero_when_clash_ducts_off() {
    let (_, s, _) = gen(&opts(3, 4, 3, 4, false, true));
    assert_eq!(s.expected_duct_beam_clashes, 0);
}

#[test]
fn summary_clash_zero_for_single_bay_across() {
    // bays_x - 1 = 0 inner grid lines.
    let (_, s, _) = gen(&opts(2, 1, 3, 4, true, true));
    assert_eq!(s.expected_duct_beam_clashes, 0);
}

#[test]
fn summary_zero_ducts_gives_no_ducts_or_clashes() {
    let (_, s, f) = gen(&opts(2, 3, 3, 0, true, true));
    assert_eq!(s.ducts, 0);
    assert_eq!(s.expected_duct_beam_clashes, 0);
    assert_eq!(f.count("IFCDUCTSEGMENT"), 0);
}

#[test]
fn summary_scales_with_storeys() {
    // 5 storeys, 2x1 bays: columns 5*(3*2)=30; beams 5*(2*2+1*3)=35; ducts 5*4=20.
    let (_, s, _) = gen(&opts(5, 2, 1, 4, true, true));
    assert_eq!(s.storeys, 5);
    assert_eq!(s.columns, 30);
    assert_eq!(s.beams, 35);
    assert_eq!(s.ducts, 20);
    assert_eq!(s.slabs, 5);
    assert_eq!(s.walls, 20);
    assert_eq!(s.doors, 5);
}

#[test]
fn summary_identical_for_metres_and_millimetres() {
    for base in sets() {
        let mut m = base.clone();
        m.millimetres = false;
        let (_, sa) = generate(&base);
        let (_, sb) = generate(&m);
        assert_eq!(sa, sb, "unit option must not change counts: {base:?}");
    }
}

#[test]
fn summary_independent_of_seed() {
    let mut a = GenOptions::default();
    let mut b = GenOptions::default();
    a.seed = 3;
    b.seed = 99;
    let (_, sa) = generate(&a);
    let (_, sb) = generate(&b);
    assert_eq!(sa, sb);
}

#[test]
fn summary_entities_equals_number_of_data_lines() {
    for o in sets() {
        let (text, s) = generate(&o);
        let lines = text
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                t.starts_with('#') && t.contains('=')
            })
            .count();
        assert_eq!(s.entities, lines, "{o:?}");
    }
}

#[test]
fn entity_ids_are_sequential_from_one() {
    for o in sets() {
        let (_, _, f) = gen(&o);
        let mut ids = f.ids.clone();
        ids.sort_unstable();
        let want: Vec<u64> = (1..=ids.len() as u64).collect();
        assert_eq!(ids, want, "ids must be 1..=N with no gaps: {o:?}");
    }
}

#[test]
fn every_reference_points_at_an_existing_entity() {
    for o in sets() {
        let (_, _, f) = gen(&o);
        for e in f.ents.values() {
            let mut out = Vec::new();
            e.args.iter().for_each(|a| visit_refs(a, &mut out));
            for r in out {
                assert!(f.ents.contains_key(&r), "#{} refers to missing #{r}", e.id);
            }
        }
    }
}

#[test]
fn storey_count_and_names_level_one_to_n() {
    let (_, _, f) = gen(&opts(4, 2, 2, 1, true, true));
    let mut names: Vec<String> = f
        .of("IFCBUILDINGSTOREY")
        .iter()
        .map(|e| text(&e.args[2]))
        .collect();
    names.sort();
    let mut want: Vec<String> = (1..=4).map(|k| format!("Level {k}")).collect();
    want.sort();
    assert_eq!(names, want);
}

#[test]
fn spatial_singletons_project_site_building() {
    let (_, _, f) = gen(&GenOptions::default());
    assert_eq!(f.count("IFCPROJECT"), 1);
    assert_eq!(f.count("IFCSITE"), 1);
    assert_eq!(f.count("IFCBUILDING"), 1);
    assert_eq!(f.count("IFCUNITASSIGNMENT"), 1);
}

// ---------------------------------------------------------------------------
// Attribute counts
// ---------------------------------------------------------------------------

#[test]
fn arity_spatial_types() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCPROJECT", 9);
    arity(&f, "IFCSITE", 14);
    arity(&f, "IFCBUILDING", 12);
    arity(&f, "IFCBUILDINGSTOREY", 10);
}

#[test]
fn arity_building_element_types() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCWALL", 9);
    arity(&f, "IFCSLAB", 9);
    arity(&f, "IFCCOLUMN", 9);
    arity(&f, "IFCBEAM", 9);
    arity(&f, "IFCDUCTSEGMENT", 9);
    arity(&f, "IFCOPENINGELEMENT", 9);
}

#[test]
fn arity_door() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCDOOR", 13);
}

#[test]
fn arity_relationships() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCRELAGGREGATES", 6);
    arity(&f, "IFCRELCONTAINEDINSPATIALSTRUCTURE", 6);
    arity(&f, "IFCRELVOIDSELEMENT", 6);
    arity(&f, "IFCRELFILLSELEMENT", 6);
    arity(&f, "IFCRELDEFINESBYPROPERTIES", 6);
}

#[test]
fn arity_property_sets_and_values() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCPROPERTYSET", 5);
    arity(&f, "IFCPROPERTYSINGLEVALUE", 4);
}

#[test]
fn arity_units() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCUNITASSIGNMENT", 1);
    arity(&f, "IFCSIUNIT", 4);
}

#[test]
fn arity_geometry_contexts() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCGEOMETRICREPRESENTATIONCONTEXT", 6);
    arity(&f, "IFCGEOMETRICREPRESENTATIONSUBCONTEXT", 10);
}

#[test]
fn arity_placements_and_points() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCLOCALPLACEMENT", 2);
    arity(&f, "IFCAXIS2PLACEMENT3D", 3);
    arity(&f, "IFCAXIS2PLACEMENT2D", 2);
    arity(&f, "IFCCARTESIANPOINT", 1);
    arity(&f, "IFCDIRECTION", 1);
}

#[test]
fn arity_shape_types() {
    let (_, _, f) = gen(&GenOptions::default());
    arity(&f, "IFCPRODUCTDEFINITIONSHAPE", 3);
    arity(&f, "IFCSHAPEREPRESENTATION", 4);
    arity(&f, "IFCEXTRUDEDAREASOLID", 4);
    arity(&f, "IFCRECTANGLEPROFILEDEF", 5);
}

// ---------------------------------------------------------------------------
// Units, contexts, header-adjacent project data
// ---------------------------------------------------------------------------

fn length_units(f: &File) -> Vec<&Ent> {
    f.of("IFCSIUNIT")
        .into_iter()
        .filter(|e| en(&e.args[1]) == "LENGTHUNIT")
        .collect()
}

#[test]
fn length_unit_is_milli_metre_when_millimetres() {
    let (_, _, f) = gen(&opts(1, 1, 1, 0, true, true));
    let lens = length_units(&f);
    assert_eq!(lens.len(), 1, "exactly one length unit");
    assert_eq!(en(&lens[0].args[3]), "METRE");
    assert_eq!(opt_enum(&lens[0].args[2]).as_deref(), Some("MILLI"));
}

#[test]
fn length_unit_is_plain_metre_when_metres() {
    let (_, _, f) = gen(&opts(1, 1, 1, 0, true, false));
    let lens = length_units(&f);
    assert_eq!(lens.len(), 1);
    assert_eq!(en(&lens[0].args[3]), "METRE");
    assert_eq!(
        opt_enum(&lens[0].args[2]),
        None,
        "no prefix when writing metres"
    );
}

#[test]
fn area_and_volume_units_present_in_both_modes() {
    for mm in [true, false] {
        let (_, _, f) = gen(&opts(1, 1, 1, 1, true, mm));
        let names: Vec<(String, String)> = f
            .of("IFCSIUNIT")
            .iter()
            .map(|e| (en(&e.args[1]), en(&e.args[3])))
            .collect();
        assert!(
            names.contains(&("AREAUNIT".into(), "SQUARE_METRE".into())),
            "area unit, mm={mm}"
        );
        assert!(
            names.contains(&("VOLUMEUNIT".into(), "CUBIC_METRE".into())),
            "volume unit, mm={mm}"
        );
    }
}

#[test]
fn project_units_in_context_include_length_unit() {
    let (_, _, f) = gen(&GenOptions::default());
    let proj = f.of("IFCPROJECT")[0];
    let ua = f.deref(&proj.args[8]);
    assert_eq!(ua.ty, "IFCUNITASSIGNMENT");
    let unit_ids = refs(&ua.args[0]);
    let lens = length_units(&f);
    assert!(
        unit_ids.contains(&lens[0].id),
        "project must use the length unit"
    );
}

#[test]
fn project_references_three_dimensional_model_context() {
    let (_, _, f) = gen(&GenOptions::default());
    let proj = f.of("IFCPROJECT")[0];
    let ctxs: Vec<&Ent> = refs(&proj.args[7])
        .into_iter()
        .map(|id| f.ent(id))
        .filter(|c| c.ty == "IFCGEOMETRICREPRESENTATIONCONTEXT")
        .collect();
    assert!(!ctxs.is_empty(), "project must list a geometric context");
    let model = ctxs
        .iter()
        .find(|c| c.args[0] == Arg::Str("Model".into()) || c.args[1] == Arg::Str("Model".into()))
        .expect("a 'Model' context");
    assert_eq!(num(&model.args[2]), 3.0, "3D context");
}

#[test]
fn context_precision_is_one_e_minus_five() {
    let (_, _, f) = gen(&GenOptions::default());
    let c = f.of("IFCGEOMETRICREPRESENTATIONCONTEXT")[0];
    assert!(f64_close(num(&c.args[3]), 1e-5), "precision must be 1.E-5");
}

#[test]
fn body_subcontext_identifier_is_body() {
    let (_, _, f) = gen(&GenOptions::default());
    let subs = f.of("IFCGEOMETRICREPRESENTATIONSUBCONTEXT");
    assert_eq!(subs.len(), 1, "one 'Body' subcontext");
    assert_eq!(subs[0].args[0], Arg::Str("Body".into()));
}

// ---------------------------------------------------------------------------
// Spatial structure, storeys, relationships
// ---------------------------------------------------------------------------

#[test]
fn storey_elevations_millimetres() {
    // Elevation z_k = k * 3.5 m, written x1000.
    let (_, _, f) = gen(&GenOptions::default());
    let mut got: Vec<(String, f64)> = f
        .of("IFCBUILDINGSTOREY")
        .iter()
        .map(|e| (text(&e.args[2]), num(&e.args[9])))
        .collect();
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(got[0], ("Level 1".to_string(), 0.0));
    assert!(f64_close(got[1].1, 3500.0), "Level 2 at 3500 mm");
    assert!(f64_close(got[2].1, 7000.0), "Level 3 at 7000 mm");
}

#[test]
fn storey_elevations_metres() {
    let (_, _, f) = gen(&opts(3, 1, 1, 0, true, false));
    let mut got: Vec<(String, f64)> = f
        .of("IFCBUILDINGSTOREY")
        .iter()
        .map(|e| (text(&e.args[2]), num(&e.args[9])))
        .collect();
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(f64_close(got[0].1, 0.0));
    assert!(f64_close(got[1].1, 3.5));
    assert!(f64_close(got[2].1, 7.0));
}

#[test]
fn storey_placement_sits_at_its_elevation() {
    let (_, _, f) = gen(&GenOptions::default());
    for st in f.of("IFCBUILDINGSTOREY") {
        let w = placement_world(&f, rid(&st.args[5]));
        assert!(
            f64_close(w.o[2], num(&st.args[9])),
            "storey {} placement z",
            text(&st.args[2])
        );
    }
}

#[test]
fn aggregates_link_project_site_building_and_storeys_only() {
    let (_, _, f) = gen(&opts(3, 2, 2, 1, true, true));
    let proj = f.of("IFCPROJECT")[0].id;
    let site = f.of("IFCSITE")[0].id;
    let bld = f.of("IFCBUILDING")[0].id;
    let mut want: HashSet<(u64, u64)> = HashSet::new();
    want.insert((proj, site));
    want.insert((site, bld));
    for st in f.of("IFCBUILDINGSTOREY") {
        want.insert((bld, st.id));
    }
    let mut got: HashSet<(u64, u64)> = HashSet::new();
    let mut total = 0usize;
    for r in f.of("IFCRELAGGREGATES") {
        let p = rid(&r.args[4]);
        for c in refs(&r.args[5]) {
            got.insert((p, c));
            total += 1;
        }
    }
    assert_eq!(got, want, "aggregation pairs");
    assert_eq!(total, want.len(), "no pair may be stated twice");
}

#[test]
fn storey_placement_chain_storey_building_site() {
    let (_, _, f) = gen(&GenOptions::default());
    let bld = f.of("IFCBUILDING")[0];
    let site = f.of("IFCSITE")[0];
    let bld_pl = rid(&bld.args[5]);
    assert_eq!(
        rel_to(&f, bld_pl),
        Some(rid(&site.args[5])),
        "building placed relative to site"
    );
    for st in f.of("IFCBUILDINGSTOREY") {
        assert_eq!(
            rel_to(&f, rid(&st.args[5])),
            Some(bld_pl),
            "storey placed relative to building"
        );
    }
}

#[test]
fn containment_one_relation_per_storey_lists_every_element() {
    // per storey: columns 20 + beams 31 + slab 1 + walls 4 + door 1 + ducts 2 = 59.
    let (_, _, f) = gen(&GenOptions::default());
    let rels = containment(&f);
    assert_eq!(rels.len(), 3, "one containment relation per storey");
    let storeys: HashSet<u64> = f.of("IFCBUILDINGSTOREY").iter().map(|e| e.id).collect();
    let related: HashSet<u64> = rels.iter().map(|(s, _)| *s).collect();
    assert_eq!(
        related, storeys,
        "each storey is the relating structure once"
    );
    for (_, els) in &rels {
        assert_eq!(els.len(), 59);
    }
}

#[test]
fn containment_lists_each_element_exactly_once_and_no_openings() {
    let (_, _, f) = gen(&opts(2, 3, 2, 3, true, true));
    let mut listed: Vec<u64> = containment(&f).into_iter().flat_map(|(_, v)| v).collect();
    let mut unique: Vec<u64> = listed.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), listed.len(), "no element in two storeys");
    listed.sort_unstable();
    let mut expect: Vec<u64> = f
        .ents
        .values()
        .filter(|e| {
            matches!(
                e.ty.as_str(),
                "IFCSLAB" | "IFCCOLUMN" | "IFCBEAM" | "IFCWALL" | "IFCDOOR" | "IFCDUCTSEGMENT"
            )
        })
        .map(|e| e.id)
        .collect();
    expect.sort_unstable();
    assert_eq!(
        listed, expect,
        "every building element and no opening is contained"
    );
}

#[test]
fn element_placements_are_relative_to_their_storey() {
    let (_, _, f) = gen(&opts(2, 2, 2, 2, true, true));
    for e in f
        .ents
        .values()
        .filter(|e| PRODUCTS.contains(&e.ty.as_str()) && e.ty != "IFCOPENINGELEMENT")
    {
        let st = f.ent(storey_of(&f, e.id));
        assert_eq!(
            rel_to(&f, rid(&e.args[5])),
            Some(rid(&st.args[5])),
            "#{} placement must be relative to its storey",
            e.id
        );
    }
}

#[test]
fn opening_placement_is_relative_to_storey() {
    let (_, _, f) = gen(&opts(2, 2, 2, 2, true, true));
    for fill in f.of("IFCRELFILLSELEMENT") {
        let opening = f.deref(&fill.args[4]);
        let door = rid(&fill.args[5]);
        let st = f.ent(storey_of(&f, door));
        assert_eq!(rel_to(&f, rid(&opening.args[5])), Some(rid(&st.args[5])));
    }
}

// ---------------------------------------------------------------------------
// Element names, types, property sets, openings
// ---------------------------------------------------------------------------

#[test]
fn slab_names_and_predefined_type_floor() {
    let (_, _, f) = gen(&opts(2, 1, 1, 0, true, true));
    let mut names: Vec<String> = f.of("IFCSLAB").iter().map(|e| opt_name(e)).collect();
    names.sort();
    assert_eq!(names, vec!["Slab L1".to_string(), "Slab L2".to_string()]);
    for s in f.of("IFCSLAB") {
        assert_eq!(en(&s.args[8]), "FLOOR");
    }
}

#[test]
fn column_names_cover_every_grid_intersection() {
    let (_, _, f) = gen(&opts(1, 2, 1, 0, true, true));
    let mut names: Vec<String> = f.of("IFCCOLUMN").iter().map(|e| opt_name(e)).collect();
    names.sort();
    let mut want = Vec::new();
    for i in 0..=2 {
        for j in 0..=1 {
            want.push(format!("C-L1-{i}-{j}"));
        }
    }
    want.sort();
    assert_eq!(names, want);
}

#[test]
fn beam_names_numbered_one_to_n_per_storey() {
    // 2 storeys, 2x2 bays: beams per storey 2*3+2*3=12, numbered 1..=12 in each storey.
    let (_, _, f) = gen(&opts(2, 2, 2, 0, true, true));
    for l in 1..=2 {
        let mut nums: Vec<usize> = f
            .of("IFCBEAM")
            .iter()
            .map(|e| opt_name(e))
            .filter(|n| n.starts_with(&format!("B-L{l}-")))
            .map(|n| n.rsplit('-').next().unwrap().parse().unwrap())
            .collect();
        nums.sort_unstable();
        assert_eq!(
            nums,
            (1..=12).collect::<Vec<usize>>(),
            "storey {l} beam numbers"
        );
    }
}

#[test]
fn wall_names_and_standard_type() {
    let (_, _, f) = gen(&opts(2, 2, 2, 0, true, true));
    let mut names: Vec<String> = f.of("IFCWALL").iter().map(|e| opt_name(e)).collect();
    names.sort();
    let mut want: Vec<String> = Vec::new();
    for l in 1..=2 {
        for side in ["S", "N", "W", "E"] {
            want.push(format!("W-L{l}-{side}"));
        }
    }
    want.sort();
    assert_eq!(names, want);
    for w in f.of("IFCWALL") {
        assert_eq!(en(&w.args[8]), "STANDARD");
    }
}

#[test]
fn wall_pset_is_external_true_and_fire_rating_60() {
    let (_, _, f) = gen(&GenOptions::default());
    for w in f.of("IFCWALL") {
        let (name, props) = pset_of(&f, w.id);
        assert_eq!(name, "Pset_WallCommon");
        assert_eq!(
            props.get("IsExternal"),
            Some(&Arg::Typed(
                "IFCBOOLEAN".into(),
                Box::new(Arg::Enum("T".into()))
            ))
        );
        assert_eq!(
            props.get("FireRating"),
            Some(&Arg::Typed(
                "IFCLABEL".into(),
                Box::new(Arg::Str("60".into()))
            ))
        );
    }
}

#[test]
fn column_pset_load_bearing_true() {
    let (_, _, f) = gen(&GenOptions::default());
    let c = f.of("IFCCOLUMN")[0];
    let (name, props) = pset_of(&f, c.id);
    assert_eq!(name, "Pset_ColumnCommon");
    assert_eq!(
        props.get("LoadBearing"),
        Some(&Arg::Typed(
            "IFCBOOLEAN".into(),
            Box::new(Arg::Enum("T".into()))
        ))
    );
}

#[test]
fn duct_names_per_storey_are_one_based() {
    let (_, _, f) = gen(&opts(2, 3, 2, 3, true, true));
    let mut names: Vec<String> = f.of("IFCDUCTSEGMENT").iter().map(|e| opt_name(e)).collect();
    names.sort();
    let mut want: Vec<String> = Vec::new();
    for l in 1..=2 {
        for d in 1..=3 {
            want.push(format!("Duct L{l}-{d}"));
        }
    }
    want.sort();
    assert_eq!(names, want);
}

#[test]
fn duct_reference_pset_is_identifier() {
    let (_, _, f) = gen(&GenOptions::default());
    let d = named_ids(&f, "IFCDUCTSEGMENT", "Duct L2-2");
    let (name, props) = pset_of(&f, d);
    assert_eq!(name, "Pset_DuctSegmentCommon");
    assert_eq!(
        props.get("Reference"),
        Some(&Arg::Typed(
            "IFCIDENTIFIER".into(),
            Box::new(Arg::Str("DUCT-L2-2".into()))
        ))
    );
}

#[test]
fn duct_predefined_type_rigid_segment() {
    let (_, _, f) = gen(&GenOptions::default());
    for d in f.of("IFCDUCTSEGMENT") {
        assert_eq!(en(&d.args[8]), "RIGIDSEGMENT");
    }
}

#[test]
fn door_attributes_height_width_and_operation() {
    // OverallHeight 2.1 m, OverallWidth 0.9 m; written x1000 in millimetres.
    let (_, _, f) = gen(&GenOptions::default());
    let d = named_ids(&f, "IFCDOOR", "D-L1");
    let door = f.ent(d);
    assert!(f64_close(num(&door.args[8]), 2100.0), "OverallHeight in mm");
    assert!(f64_close(num(&door.args[9]), 900.0), "OverallWidth in mm");
    assert_eq!(en(&door.args[10]), "DOOR");
    assert_eq!(en(&door.args[11]), "SINGLE_SWING_LEFT");
}

#[test]
fn door_attributes_in_metres() {
    let (_, _, f) = gen(&opts(1, 4, 3, 2, true, false));
    let d = named_ids(&f, "IFCDOOR", "D-L1");
    let door = f.ent(d);
    assert!(f64_close(num(&door.args[8]), 2.1));
    assert!(f64_close(num(&door.args[9]), 0.9));
}

#[test]
fn opening_voids_south_wall_and_fills_door() {
    let (_, _, f) = gen(&opts(2, 3, 2, 1, true, true));
    let voids = f.of("IFCRELVOIDSELEMENT");
    let fills = f.of("IFCRELFILLSELEMENT");
    assert_eq!(voids.len(), 2, "one void per door");
    assert_eq!(fills.len(), 2, "one fill per door");
    for v in voids {
        let wall = f.deref(&v.args[4]);
        let opening = f.deref(&v.args[5]);
        assert_eq!(wall.ty, "IFCWALL");
        assert!(
            opt_name(wall).ends_with("-S"),
            "opening is in the south wall"
        );
        assert_eq!(opening.ty, "IFCOPENINGELEMENT");
    }
    for fl in fills {
        assert_eq!(f.deref(&fl.args[4]).ty, "IFCOPENINGELEMENT");
        assert_eq!(f.deref(&fl.args[5]).ty, "IFCDOOR");
    }
}

#[test]
fn opening_predefined_type_is_opening() {
    let (_, _, f) = gen(&GenOptions::default());
    for o in f.of("IFCOPENINGELEMENT") {
        assert_eq!(en(&o.args[8]), "OPENING");
    }
}

#[test]
fn property_relations_one_per_wall_column_and_duct() {
    // default: walls 12 + columns 60 + ducts 6 = 78.
    let (_, _, f) = gen(&GenOptions::default());
    assert_eq!(f.count("IFCRELDEFINESBYPROPERTIES"), 78);
}

#[test]
fn property_relations_count_for_small_grid() {
    // 1 storey, 1x1 bays, no ducts: walls 4 + columns 4 = 8.
    let (_, _, f) = gen(&opts(1, 1, 1, 0, true, true));
    assert_eq!(f.count("IFCRELDEFINESBYPROPERTIES"), 8);
}

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

#[test]
fn placement_location_is_min_corner_relative_to_storey() {
    // Column C-L2-1-0 of the default model: box min corner (5.8, -0.2, 3.5) m in the world.
    // Storey 2 sits at z = 3.5 m, so the location relative to the storey is (5.8, -0.2, 0) m.
    // Written x1000 in millimetres.
    let (_, _, f) = gen(&GenOptions::default());
    let c = named_ids(&f, "IFCCOLUMN", "C-L2-1-0");
    let e = f.ent(c);
    let local = placement3(&f, &f.deref(&e.args[5]).args[1]);
    assert!(
        v_close(local.o, [5800.0, -200.0, 0.0]),
        "location {:?}",
        local.o
    );
}

#[test]
fn placement_location_relative_in_metres() {
    let (_, _, f) = gen(&opts(2, 2, 2, 0, true, false));
    let w = named_ids(&f, "IFCWALL", "W-L2-E");
    let e = f.ent(w);
    let local = placement3(&f, &f.deref(&e.args[5]).args[1]);
    // X = 2*6 = 12; E wall min x = X+0.2 = 12.2; min y = -0.2; z relative to storey = 0.
    assert!(
        v_close(local.o, [12.2, -0.2, 0.0]),
        "location {:?}",
        local.o
    );
}

#[test]
fn profile_centred_at_half_size_and_extruded_up_z() {
    // For every element: profile Position at (dx/2, dy/2); extrusion along (0,0,1).
    let (_, _, f) = gen(&GenOptions::default());
    for e in f
        .ents
        .values()
        .filter(|e| PRODUCTS.contains(&e.ty.as_str()))
    {
        let solid = body_solid(&f, e);
        assert!(
            v_close(direction(&f, &solid.args[2]), [0.0, 0.0, 1.0]),
            "#{} extrusion",
            e.id
        );
        let prof = f.deref(&solid.args[0]);
        let (cx, cy) = profile_centre(&f, prof);
        let dx = num(&prof.args[3]);
        let dy = num(&prof.args[4]);
        assert!(
            f64_close(cx, dx / 2.0) && f64_close(cy, dy / 2.0),
            "#{} centre",
            e.id
        );
    }
}

#[test]
fn shape_representation_is_body_swept_solid_with_one_solid() {
    let (_, _, f) = gen(&GenOptions::default());
    for r in f.of("IFCSHAPEREPRESENTATION") {
        assert_eq!(r.args[1], Arg::Str("Body".into()));
        assert_eq!(r.args[2], Arg::Str("SweptSolid".into()));
        assert_eq!(refs(&r.args[3]).len(), 1);
    }
}

#[test]
fn profile_type_is_area() {
    let (_, _, f) = gen(&GenOptions::default());
    for p in f.of("IFCRECTANGLEPROFILEDEF") {
        assert_eq!(en(&p.args[0]), "AREA");
    }
}

#[test]
fn element_boxes_match_contract_default_millimetres() {
    assert_geometry(&GenOptions::default());
}

#[test]
fn element_boxes_match_contract_default_metres() {
    let mut o = GenOptions::default();
    o.millimetres = false;
    assert_geometry(&o);
}

#[test]
fn element_boxes_one_storey_one_by_one_with_two_ducts() {
    assert_geometry(&opts(1, 1, 1, 2, true, true));
}

#[test]
fn element_boxes_non_square_grid_three_ducts() {
    assert_geometry(&opts(2, 5, 2, 3, true, false));
}

#[test]
fn element_boxes_single_row_of_bays_y() {
    // bays_y = 1: every duct is in row 0; the y offset is 0.6 * d.
    assert_geometry(&opts(2, 3, 1, 3, true, true));
}

#[test]
fn element_boxes_custom_bay_size_and_height() {
    let mut o = opts(2, 2, 3, 3, true, true);
    o.bay_size = 4.0;
    o.storey_height = 3.0;
    assert_geometry(&o);
    o.millimetres = false;
    assert_geometry(&o);
}

#[test]
fn element_boxes_match_contract_for_every_option_set() {
    for o in sets() {
        assert_geometry(&o);
    }
}

#[test]
fn default_column_box_explicit_millimetres() {
    // C-L1-1-0: x in [6-0.2, 6+0.2] = [5800, 6200]; y in [-200, 200]; z in [0, 3.5-0.75] = [0, 2750].
    let (_, _, f) = gen(&GenOptions::default());
    let (mn, mx) = box_of(&f, "IFCCOLUMN|C-L1-1-0");
    assert!(v_close(mn, [5800.0, -200.0, 0.0]), "min {mn:?}");
    assert!(v_close(mx, [6200.0, 200.0, 2750.0]), "max {mx:?}");
}

#[test]
fn default_east_wall_explicit_millimetres() {
    // X = 24 m, Y = 18 m: E wall x in [24.2, 24.4], y in [-0.2, 18.2], z in [3.5, 6.75] for L2.
    let (_, _, f) = gen(&GenOptions::default());
    let (mn, mx) = box_of(&f, "IFCWALL|W-L2-E");
    assert!(v_close(mn, [24200.0, -200.0, 3500.0]), "min {mn:?}");
    assert!(v_close(mx, [24400.0, 18200.0, 6750.0]), "max {mx:?}");
}

#[test]
fn door_box_is_centred_on_south_wall_explicit() {
    // door x in [3-0.45, 3+0.45] = [2550, 3450]; y in [-400, -200]; z in [0, 2100].
    let (_, _, f) = gen(&GenOptions::default());
    let (mn, mx) = box_of(&f, "IFCDOOR|D-L1");
    assert!(v_close(mn, [2550.0, -400.0, 0.0]), "min {mn:?}");
    assert!(v_close(mx, [3450.0, -200.0, 2100.0]), "max {mx:?}");
}

#[test]
fn opening_box_equals_door_box() {
    let (_, _, f) = gen(&GenOptions::default());
    let door = box_of(&f, "IFCDOOR|D-L3");
    let opens: Vec<Bx> = boxes(&f)
        .into_iter()
        .filter(|(k, _)| k == "IFCOPENINGELEMENT|")
        .map(|(_, b)| b)
        .filter(|b| v_close(b.0, door.0) && v_close(b.1, door.1))
        .collect();
    assert!(
        !opens.is_empty(),
        "an opening coincides with the L3 door box"
    );
}

#[test]
fn duct_plan_positions_default() {
    // Duct L1-1 (d=0): j=0, y centre 3.0 m -> [2800, 3200]; x in [500, 23500].
    // Duct L1-2 (d=1): j=1, y centre 9.0 m -> [8800, 9200].
    let (_, _, f) = gen(&GenOptions::default());
    let (mn, mx) = box_of(&f, "IFCDUCTSEGMENT|Duct L1-1");
    assert!(v_close(mn, [500.0, 2800.0, 2850.0]), "min {mn:?}");
    assert!(v_close(mx, [23500.0, 3200.0, 3150.0]), "max {mx:?}");
    let (mn2, mx2) = box_of(&f, "IFCDUCTSEGMENT|Duct L1-2");
    assert!(f64_close(mn2[1], 8800.0) && f64_close(mx2[1], 9200.0));
}

#[test]
fn duct_y_offset_uses_integer_division_of_index_by_bays_y() {
    // bays_y = 3, 4 ducts: d=3 -> j=0 and d/3 = 1, so y centre = 3.0 + 0.6 = 3.6 m -> [3400, 3800].
    let (_, _, f) = gen(&opts(1, 4, 3, 4, true, true));
    let (mn, mx) = box_of(&f, "IFCDUCTSEGMENT|Duct L1-4");
    assert!(
        f64_close(mn[1], 3400.0) && f64_close(mx[1], 3800.0),
        "y {mn:?} {mx:?}"
    );
}

#[test]
fn element_boxes_are_within_building_footprint_for_slab() {
    let (_, _, f) = gen(&GenOptions::default());
    let (mn, mx) = box_of(&f, "IFCSLAB|Slab L1");
    assert!(v_close(mn, [-400.0, -400.0, -250.0]));
    assert!(v_close(mx, [24400.0, 18400.0, 0.0]));
}

#[test]
fn millimetre_boxes_are_metre_boxes_times_1000() {
    for set in sets() {
        // The millimetre model must really be in millimetres: some sets are in metres.
        let mut base = set.clone();
        base.millimetres = true;
        let mut m = set.clone();
        m.millimetres = false;
        let (_, _, fmm) = gen(&base);
        let (_, _, fm) = gen(&m);
        let scaled: Vec<(String, Bx)> = boxes(&fm)
            .into_iter()
            .map(|(k, (a, b))| (k, (vscale(a, 1000.0), vscale(b, 1000.0))))
            .collect();
        match_all(&format!("scaling {base:?}"), scaled, boxes(&fmm));
    }
}

#[test]
fn storey_and_elevation_scale_with_units() {
    // Column placement in metres vs millimetres differs exactly by 1000.
    let (_, _, fmm) = gen(&opts(2, 2, 2, 0, true, true));
    let (_, _, fm) = gen(&opts(2, 2, 2, 0, true, false));
    let c_mm = placement3(
        &fmm,
        &fmm.deref(&fmm.ent(named_ids(&fmm, "IFCCOLUMN", "C-L2-2-2")).args[5])
            .args[1],
    );
    let c_m = placement3(
        &fm,
        &fm.deref(&fm.ent(named_ids(&fm, "IFCCOLUMN", "C-L2-2-2")).args[5])
            .args[1],
    );
    assert!(
        v_close(vscale(c_m.o, 1000.0), c_mm.o),
        "{:?} vs {:?}",
        c_m.o,
        c_mm.o
    );
}

// ---------------------------------------------------------------------------
// clash_ducts z ranges and duct/beam clashes
// ---------------------------------------------------------------------------

#[test]
fn clash_ducts_z_ranges_storey_one_millimetres() {
    // H = 3.5 m, zk = 0. Even duct (d=0): [H-0.65, H-0.35] = [2.85, 3.15] m.
    // Odd duct (d=1): [H-1.15, H-0.85] = [2.35, 2.65] m.
    let (_, _, f) = gen(&GenOptions::default());
    let (mn1, mx1) = box_of(&f, "IFCDUCTSEGMENT|Duct L1-1");
    assert!(
        f64_close(mn1[2], 2850.0) && f64_close(mx1[2], 3150.0),
        "even duct z {mn1:?} {mx1:?}"
    );
    let (mn2, mx2) = box_of(&f, "IFCDUCTSEGMENT|Duct L1-2");
    assert!(
        f64_close(mn2[2], 2350.0) && f64_close(mx2[2], 2650.0),
        "odd duct z {mn2:?} {mx2:?}"
    );
}

#[test]
fn clash_ducts_z_ranges_storey_two_millimetres() {
    // zk = 3.5 m. Even: [6.35, 6.65] m. Odd: [5.85, 6.15] m.
    let (_, _, f) = gen(&GenOptions::default());
    let (mn1, mx1) = box_of(&f, "IFCDUCTSEGMENT|Duct L2-1");
    assert!(f64_close(mn1[2], 6350.0) && f64_close(mx1[2], 6650.0));
    let (mn2, mx2) = box_of(&f, "IFCDUCTSEGMENT|Duct L2-2");
    assert!(f64_close(mn2[2], 5850.0) && f64_close(mx2[2], 6150.0));
}

#[test]
fn clash_ducts_even_ducts_sit_inside_beam_depth_for_all_storeys() {
    // beam z is [zk+H-0.75, zk+H-0.25]; even ducts must lie inside it.
    let o = opts(4, 3, 2, 5, true, true);
    let (_, _, f) = gen(&o);
    for l in 1..=4usize {
        let zk = (l - 1) as f64 * 3500.0;
        for d in (1..=5usize).filter(|d| d % 2 == 1) {
            let (mn, mx) = box_of(&f, &format!("IFCDUCTSEGMENT|Duct L{l}-{d}"));
            assert!(
                f64_close(mn[2], zk + 2850.0) && f64_close(mx[2], zk + 3150.0),
                "L{l} d{d}"
            );
        }
        for d in (1..=5usize).filter(|d| d % 2 == 0) {
            let (mn, mx) = box_of(&f, &format!("IFCDUCTSEGMENT|Duct L{l}-{d}"));
            assert!(
                f64_close(mn[2], zk + 2350.0) && f64_close(mx[2], zk + 2650.0),
                "L{l} d{d}"
            );
        }
    }
}

#[test]
fn clash_ducts_off_puts_every_duct_below_the_beams() {
    let (_, _, f) = gen(&opts(2, 3, 3, 4, false, true));
    for d in f.of("IFCDUCTSEGMENT") {
        let (mn, mx) = box_of(&f, &format!("IFCDUCTSEGMENT|{}", opt_name(d)));
        // z in [H-1.15, H-0.85] relative to the storey: [2350, 2650] mm on storey 1.
        let zk = if opt_name(d).contains("L1") {
            0.0
        } else {
            3500.0
        };
        assert!(
            f64_close(mn[2], zk + 2350.0) && f64_close(mx[2], zk + 2650.0),
            "{}",
            opt_name(d)
        );
    }
}

#[test]
fn clash_ducts_z_ranges_match_contract_for_every_option_set() {
    for o in sets() {
        assert_geometry(&o);
    }
}

#[test]
fn expected_clashes_equal_geometric_duct_beam_overlaps_default() {
    let (_, s, f) = gen(&GenOptions::default());
    assert_eq!(
        geometric_duct_beam_overlaps(&f),
        s.expected_duct_beam_clashes
    );
    assert_eq!(s.expected_duct_beam_clashes, 9);
}

#[test]
fn expected_clashes_equal_geometric_overlaps_for_option_sets() {
    for o in sets().into_iter().filter(|o| o.clash_ducts) {
        let (_, s, f) = gen(&o);
        assert_eq!(
            geometric_duct_beam_overlaps(&f),
            s.expected_duct_beam_clashes,
            "{o:?}"
        );
    }
}

#[test]
fn no_duct_beam_overlap_when_clash_ducts_off() {
    let (_, s, f) = gen(&opts(3, 4, 3, 4, false, true));
    assert_eq!(s.expected_duct_beam_clashes, 0);
    assert_eq!(geometric_duct_beam_overlaps(&f), 0);
}

#[test]
fn clash_expected_matches_overlaps_with_three_ducts_per_storey() {
    // 2 storeys, 4x3 bays, 3 ducts: 2 storeys x 2 even ducts x 3 inner lines = 12.
    let (_, s, f) = gen(&opts(2, 4, 3, 3, true, true));
    assert_eq!(s.expected_duct_beam_clashes, 12);
    assert_eq!(geometric_duct_beam_overlaps(&f), 12);
}

// ---------------------------------------------------------------------------
// GlobalIds, determinism
// ---------------------------------------------------------------------------

#[test]
fn global_ids_equal_seed_formula_for_every_rooted_entity() {
    for o in sets() {
        let (_, _, f) = gen(&o);
        for e in with_global_id(&f) {
            let want = new_global_id(o.seed * 1_000_003 + e.id);
            assert_eq!(
                e.args[0],
                Arg::Str(want),
                "{} #{} GlobalId under {o:?}",
                e.ty,
                e.id
            );
        }
    }
}

#[test]
fn global_ids_formula_with_seed_forty_two() {
    let mut o = GenOptions::default();
    o.seed = 42;
    let (_, _, f) = gen(&o);
    let proj = f.of("IFCPROJECT")[0];
    assert_eq!(
        proj.args[0],
        Arg::Str(new_global_id(42 * 1_000_003 + proj.id))
    );
}

#[test]
fn global_ids_are_twenty_two_characters_and_unique() {
    let (_, _, f) = gen(&GenOptions::default());
    let ids: Vec<String> = with_global_id(&f)
        .iter()
        .map(|e| text(&e.args[0]))
        .collect();
    assert!(!ids.is_empty());
    let mut seen = HashSet::new();
    for g in &ids {
        assert_eq!(
            g.chars().count(),
            22,
            "GlobalId {g:?} must be 22 characters"
        );
        assert!(seen.insert(g.clone()), "duplicate GlobalId {g}");
    }
    assert_eq!(seen.len(), ids.len());
}

#[test]
fn global_ids_decode_and_round_trip_through_plumb_ifc() {
    let (_, _, f) = gen(&opts(2, 2, 2, 2, true, true));
    for e in with_global_id(&f) {
        let g = text(&e.args[0]);
        let v = global_id_to_u128(&g).unwrap_or_else(|| panic!("{g} must decode"));
        assert_eq!(u128_to_global_id(v), g);
    }
}

#[test]
fn global_ids_differ_between_seeds() {
    let mut a = opts(1, 2, 2, 1, true, true);
    let mut b = a.clone();
    a.seed = 5;
    b.seed = 6;
    let (_, _, fa) = gen(&a);
    let (_, _, fb) = gen(&b);
    let pa = fa.of("IFCPROJECT")[0];
    let pb = fb.of("IFCPROJECT")[0];
    assert_ne!(
        pa.args[0], pb.args[0],
        "project GlobalId must depend on the seed"
    );
    assert_eq!(pa.args[0], Arg::Str(new_global_id(5 * 1_000_003 + pa.id)));
    assert_eq!(pb.args[0], Arg::Str(new_global_id(6 * 1_000_003 + pb.id)));
}

#[test]
fn owner_history_is_null_on_rooted_entities() {
    let (_, _, f) = gen(&GenOptions::default());
    for e in with_global_id(&f) {
        assert!(
            is_null(&e.args[1]),
            "{} #{} OwnerHistory must be $",
            e.ty,
            e.id
        );
    }
}

#[test]
fn generate_is_deterministic_default() {
    let (t1, s1) = generate(&GenOptions::default());
    let (t2, s2) = generate(&GenOptions::default());
    assert_eq!(t1, t2);
    assert_eq!(s1, s2);
}

#[test]
fn generate_is_deterministic_for_every_option_set() {
    for o in sets() {
        let (t1, s1) = generate(&o);
        let (t2, s2) = generate(&o);
        assert_eq!(t1, t2, "{o:?}");
        assert_eq!(s1, s2, "{o:?}");
    }
}

#[test]
fn different_seed_changes_text_only_through_guids() {
    // Same model, different seed: the set of non-GlobalId attributes is identical,
    // so the line count and the count per type stay the same.
    let mut b = GenOptions::default();
    b.seed = 2;
    let (ta, sa) = generate(&GenOptions::default());
    let (tb, sb) = generate(&b);
    assert_eq!(sa, sb);
    assert_eq!(ta.lines().count(), tb.lines().count());
    assert_ne!(ta, tb, "GlobalIds must change with the seed");
}
