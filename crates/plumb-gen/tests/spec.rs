//! Independent acceptance suite for plumb-gen (black-box).
//!
//! Only `plumb_gen` and `plumb_ifc::new_global_id` are used from the workspace.
//! The generated STEP text is parsed by a small helper written in this file.
//! Every expected value is derived from the "plumb-gen: synthetic IFC4 building"
//! section of docs/ARCHITECTURE.md; derivations are given in comments.

use plumb_gen::{generate, GenOptions, GenSummary};
use std::collections::{HashMap, HashSet};

type V3 = [f64; 3];
/// Axis-aligned box as (min corner, max corner).
type Bx = (V3, V3);

// ---------------------------------------------------------------------------
// STEP text helper (independent of plumb-step)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Null,
    Derived,
    Int(i64),
    Real(f64),
    Str(String),
    Enum(String),
    Ref(u64),
    Typed(String, Box<Arg>),
    List(Vec<Arg>),
}

impl Arg {
    /// Looks through a typed wrapper such as IFCLABEL('x').
    fn inner(&self) -> &Arg {
        match self {
            Arg::Typed(_, b) => b.inner(),
            a => a,
        }
    }
    fn num(&self) -> Option<f64> {
        match self.inner() {
            Arg::Int(i) => Some(*i as f64),
            Arg::Real(r) => Some(*r),
            _ => None,
        }
    }
    fn reference(&self) -> Option<u64> {
        match self {
            Arg::Ref(r) => Some(*r),
            _ => None,
        }
    }
    fn string(&self) -> Option<&str> {
        match self.inner() {
            Arg::Str(s) => Some(s),
            _ => None,
        }
    }
    fn enum_name(&self) -> Option<&str> {
        match self.inner() {
            Arg::Enum(s) => Some(s),
            _ => None,
        }
    }
    fn typed_name(&self) -> Option<&str> {
        match self {
            Arg::Typed(n, _) => Some(n),
            _ => None,
        }
    }
    fn list(&self) -> Option<&[Arg]> {
        match self {
            Arg::List(v) => Some(v),
            _ => None,
        }
    }
    fn is_null(&self) -> bool {
        matches!(self, Arg::Null)
    }
    fn collect_refs(&self, out: &mut Vec<u64>) {
        match self {
            Arg::Ref(r) => out.push(*r),
            Arg::Typed(_, b) => b.collect_refs(out),
            Arg::List(v) => v.iter().for_each(|a| a.collect_refs(out)),
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
struct Ent {
    id: u64,
    ty: String,
    args: Vec<Arg>,
}

impl Ent {
    fn arg(&self, i: usize) -> &Arg {
        self.args
            .get(i)
            .unwrap_or_else(|| panic!("#{} {} has no argument {}", self.id, self.ty, i))
    }
    fn r(&self, i: usize) -> u64 {
        self.arg(i)
            .reference()
            .unwrap_or_else(|| panic!("#{} {} argument {} is not a reference", self.id, self.ty, i))
    }
    fn s(&self, i: usize) -> &str {
        self.arg(i)
            .string()
            .unwrap_or_else(|| panic!("#{} {} argument {} is not a string", self.id, self.ty, i))
    }
    fn refs_at(&self, i: usize) -> Vec<u64> {
        self.arg(i)
            .list()
            .unwrap_or_else(|| panic!("#{} {} argument {} is not a list", self.id, self.ty, i))
            .iter()
            .map(|a| a.reference().expect("list item is not a reference"))
            .collect()
    }
}

/// Splits `s` at `sep` where `sep` is outside quotes and parentheses.
fn split_top(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if in_str {
            if c == '\'' {
                in_str = false;
            }
            continue;
        }
        match c {
            '\'' => in_str = true,
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if c == sep && depth == 0 => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn parse_args(body: &str) -> Vec<Arg> {
    if body.trim().is_empty() {
        return Vec::new();
    }
    split_top(body, ',').into_iter().map(parse_arg).collect()
}

fn parse_arg(raw: &str) -> Arg {
    let s = raw.trim();
    match s.chars().next() {
        None => panic!("empty argument"),
        Some('$') => Arg::Null,
        Some('*') => Arg::Derived,
        Some('\'') => Arg::Str(s[1..s.len() - 1].replace("''", "'")),
        Some('(') => Arg::List(parse_args(&s[1..s.len() - 1])),
        Some('#') => Arg::Ref(s[1..].parse().expect("bad reference")),
        Some('.')
            if s.len() > 2
                && s.ends_with('.')
                && s[1..s.len() - 1]
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || c == '_') =>
        {
            Arg::Enum(s[1..s.len() - 1].to_string())
        }
        Some(c) if c.is_ascii_alphabetic() => {
            let open = s.find('(').expect("typed value without '('");
            Arg::Typed(
                s[..open].trim().to_string(),
                Box::new(parse_arg(&s[open + 1..s.len() - 1])),
            )
        }
        Some(_) => {
            if s.chars().any(|c| matches!(c, '.' | 'e' | 'E')) {
                Arg::Real(s.parse().expect("bad real"))
            } else {
                Arg::Int(s.parse().expect("bad integer"))
            }
        }
    }
}

fn parse_call(s: &str) -> (String, Vec<Arg>) {
    let open = s.find('(').expect("missing '('");
    let close = s.rfind(')').expect("missing ')'");
    (
        s[..open].trim().to_ascii_uppercase(),
        parse_args(&s[open + 1..close]),
    )
}

#[derive(Debug)]
struct Doc {
    header: Vec<Ent>,
    data: Vec<Ent>,
    index: HashMap<u64, usize>,
}

/// Frame of a placement: origin and three axis vectors in the parent frame.
#[derive(Debug, Clone, Copy)]
struct Frame {
    o: V3,
    x: V3,
    y: V3,
    z: V3,
}

impl Frame {
    fn identity() -> Frame {
        Frame {
            o: [0.0; 3],
            x: [1.0, 0.0, 0.0],
            y: [0.0, 1.0, 0.0],
            z: [0.0, 0.0, 1.0],
        }
    }
    /// Point in this frame's local coordinates to parent coordinates.
    fn apply(&self, p: V3) -> V3 {
        vadd(
            self.o,
            vadd(
                vmul(self.x, p[0]),
                vadd(vmul(self.y, p[1]), vmul(self.z, p[2])),
            ),
        )
    }
    fn dirx(&self, v: V3) -> V3 {
        vadd(
            vmul(self.x, v[0]),
            vadd(vmul(self.y, v[1]), vmul(self.z, v[2])),
        )
    }
    /// `self` is the parent frame, `r` is expressed in it.
    fn compose(&self, r: &Frame) -> Frame {
        Frame {
            o: self.apply(r.o),
            x: self.dirx(r.x),
            y: self.dirx(r.y),
            z: self.dirx(r.z),
        }
    }
}

fn vadd(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vsub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vmul(a: V3, s: f64) -> V3 {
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
fn vnorm(a: V3) -> V3 {
    let l = vdot(a, a).sqrt();
    if l < 1e-15 {
        a
    } else {
        vmul(a, 1.0 / l)
    }
}

fn pad3(nums: Vec<f64>) -> V3 {
    assert!(
        nums.len() == 2 || nums.len() == 3,
        "coordinate count {}",
        nums.len()
    );
    [
        nums[0],
        nums[1],
        if nums.len() == 3 { nums[2] } else { 0.0 },
    ]
}

impl Doc {
    fn parse(text: &str) -> Doc {
        let mut header = Vec::new();
        let mut data = Vec::new();
        for stmt in split_top(text, ';') {
            let s = stmt.trim();
            if s.is_empty() {
                continue;
            }
            if let Some(rest) = s.strip_prefix('#') {
                let eq = rest.find('=').expect("data instance without '='");
                let id: u64 = rest[..eq].trim().parse().expect("bad instance id");
                let (ty, args) = parse_call(rest[eq + 1..].trim());
                data.push(Ent { id, ty, args });
            } else if s.contains('(') {
                let (ty, args) = parse_call(s);
                header.push(Ent { id: 0, ty, args });
            }
        }
        let index = data.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        Doc {
            header,
            data,
            index,
        }
    }

    fn get(&self, id: u64) -> &Ent {
        let i = *self
            .index
            .get(&id)
            .unwrap_or_else(|| panic!("entity #{id} missing"));
        &self.data[i]
    }

    fn of(&self, ty: &str) -> Vec<&Ent> {
        self.data.iter().filter(|e| e.ty == ty).collect()
    }

    fn named(&self, ty: &str, name: &str) -> &Ent {
        let found: Vec<&Ent> = self
            .data
            .iter()
            .filter(|e| e.ty == ty && e.args.get(2).and_then(|a| a.string()) == Some(name))
            .collect();
        assert_eq!(found.len(), 1, "expected exactly one {ty} named {name:?}");
        found[0]
    }

    fn point(&self, id: u64) -> V3 {
        let e = self.get(id);
        assert_eq!(e.ty, "IFCCARTESIANPOINT");
        pad3(
            e.arg(0)
                .list()
                .expect("coordinate list")
                .iter()
                .map(|a| a.num().expect("number"))
                .collect(),
        )
    }

    fn direction(&self, id: u64) -> V3 {
        let e = self.get(id);
        assert_eq!(e.ty, "IFCDIRECTION");
        pad3(
            e.arg(0)
                .list()
                .expect("ratio list")
                .iter()
                .map(|a| a.num().expect("number"))
                .collect(),
        )
    }

    fn axis3(&self, id: u64) -> Frame {
        let e = self.get(id);
        assert_eq!(e.ty, "IFCAXIS2PLACEMENT3D");
        let o = self.point(e.r(0));
        let z = match e.arg(1).reference() {
            Some(d) => vnorm(self.direction(d)),
            None => [0.0, 0.0, 1.0],
        };
        let x0 = match e.arg(2).reference() {
            Some(d) => self.direction(d),
            None => [1.0, 0.0, 0.0],
        };
        let x = vnorm(vsub(x0, vmul(z, vdot(x0, z))));
        let y = vcross(z, x);
        Frame { o, x, y, z }
    }

    fn axis2(&self, id: u64) -> Frame {
        let e = self.get(id);
        assert_eq!(e.ty, "IFCAXIS2PLACEMENT2D");
        let o = self.point(e.r(0));
        let x = match e.arg(1).reference() {
            Some(d) => vnorm(self.direction(d)),
            None => [1.0, 0.0, 0.0],
        };
        let z = [0.0, 0.0, 1.0];
        Frame {
            o,
            x,
            y: vcross(z, x),
            z,
        }
    }

    fn local(&self, id: u64) -> Frame {
        let e = self.get(id);
        assert_eq!(e.ty, "IFCLOCALPLACEMENT");
        let parent = match e.arg(0).reference() {
            Some(p) => self.local(p),
            None => Frame::identity(),
        };
        parent.compose(&self.axis3(e.r(1)))
    }
}

fn build(o: &GenOptions) -> (String, GenSummary, Doc) {
    let (text, summary) = generate(o);
    let doc = Doc::parse(&text);
    (text, summary, doc)
}

fn default_opts() -> GenOptions {
    GenOptions::default()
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

fn unit_scale(o: &GenOptions) -> f64 {
    if o.millimetres {
        1000.0
    } else {
        1.0
    }
}

/// Model-unit file coordinates to metres.
fn metres(b: Bx, s: f64) -> Bx {
    (vmul(b.0, 1.0 / s), vmul(b.1, 1.0 / s))
}

fn aabb(pts: &[V3]) -> Bx {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pts {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo, hi)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn same_box(a: Bx, b: Bx) -> bool {
    (0..3).all(|i| close(a.0[i], b.0[i]) && close(a.1[i], b.1[i]))
}

fn assert_box(actual: Bx, expected: Bx, what: &str) {
    assert!(
        same_box(actual, expected),
        "{what}: actual {actual:?}, expected {expected:?}"
    );
}

fn assert_same_boxes(actual: &[Bx], expected: &[Bx], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: number of boxes");
    let mut used = vec![false; actual.len()];
    for e in expected {
        let hit = actual
            .iter()
            .enumerate()
            .position(|(i, a)| !used[i] && same_box(*a, *e));
        match hit {
            Some(i) => used[i] = true,
            None => panic!("{what}: no actual box equal to {e:?}"),
        }
    }
}

/// Solid of a product: its single IfcExtrudedAreaSolid in the Body representation.
fn solid_of<'a>(doc: &'a Doc, product: &Ent) -> &'a Ent {
    let pds = doc.get(product.r(6));
    assert_eq!(pds.ty, "IFCPRODUCTDEFINITIONSHAPE");
    let reps = pds.refs_at(2);
    assert_eq!(reps.len(), 1, "one representation");
    let shape = doc.get(reps[0]);
    let items = shape.refs_at(3);
    assert_eq!(items.len(), 1, "one representation item");
    let solid = doc.get(items[0]);
    assert_eq!(solid.ty, "IFCEXTRUDEDAREASOLID");
    solid
}

fn profile_of<'a>(doc: &'a Doc, solid: &Ent) -> &'a Ent {
    let p = doc.get(solid.r(0));
    assert_eq!(p.ty, "IFCRECTANGLEPROFILEDEF");
    p
}

/// World-space box of a product in model units, from its placement chain and
/// its rectangle profile extruded along its extrusion direction.
fn product_box(doc: &Doc, e: &Ent) -> Bx {
    let place = doc.local(e.r(5));
    let solid = solid_of(doc, e);
    let prof = profile_of(doc, solid);
    let xd = prof.arg(3).num().expect("XDim");
    let yd = prof.arg(4).num().expect("YDim");
    let prof_frame = doc.axis2(prof.r(2));
    let solid_frame = match solid.arg(1).reference() {
        Some(p) => doc.axis3(p),
        None => Frame::identity(),
    };
    let dir = vnorm(doc.direction(solid.r(2)));
    let depth = solid.arg(3).num().expect("Depth");
    let mut pts = Vec::new();
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for t in [0.0, 1.0] {
                let p = prof_frame.apply([sx * xd / 2.0, sy * yd / 2.0, 0.0]);
                let p = vadd(p, vmul(dir, t * depth));
                pts.push(place.apply(solid_frame.apply(p)));
            }
        }
    }
    aabb(&pts)
}

fn box_m(doc: &Doc, e: &Ent, o: &GenOptions) -> Bx {
    metres(product_box(doc, e), unit_scale(o))
}

fn named_m(doc: &Doc, ty: &str, name: &str, o: &GenOptions) -> Bx {
    box_m(doc, doc.named(ty, name), o)
}

const PRODUCTS: &[&str] = &[
    "IFCWALL",
    "IFCSLAB",
    "IFCCOLUMN",
    "IFCBEAM",
    "IFCDOOR",
    "IFCDUCTSEGMENT",
    "IFCOPENINGELEMENT",
];

const ROOTED: &[&str] = &[
    "IFCPROJECT",
    "IFCSITE",
    "IFCBUILDING",
    "IFCBUILDINGSTOREY",
    "IFCWALL",
    "IFCSLAB",
    "IFCCOLUMN",
    "IFCBEAM",
    "IFCDOOR",
    "IFCDUCTSEGMENT",
    "IFCOPENINGELEMENT",
    "IFCPROPERTYSET",
    "IFCRELAGGREGATES",
    "IFCRELCONTAINEDINSPATIALSTRUCTURE",
    "IFCRELVOIDSELEMENT",
    "IFCRELFILLSELEMENT",
    "IFCRELDEFINESBYPROPERTIES",
];

fn elements(doc: &Doc) -> Vec<&Ent> {
    doc.data
        .iter()
        .filter(|e| PRODUCTS.contains(&e.ty.as_str()))
        .collect()
}

/// Storey entity that contains element `id` through IfcRelContainedInSpatialStructure.
fn storey_of(doc: &Doc, id: u64) -> &Ent {
    let rel = doc
        .of("IFCRELCONTAINEDINSPATIALSTRUCTURE")
        .into_iter()
        .find(|r| r.refs_at(4).contains(&id))
        .unwrap_or_else(|| panic!("#{id} is not contained in any storey"));
    doc.get(rel.r(5))
}

fn counts_of(s: &GenSummary) -> [usize; 8] {
    [
        s.storeys,
        s.columns,
        s.beams,
        s.slabs,
        s.walls,
        s.doors,
        s.ducts,
        s.expected_duct_beam_clashes,
    ]
}

/// Per-type instance counts written to the file, in the same order as `counts_of`
/// (the clash count is not an entity type, so it is reported as 0 here).
fn file_counts(doc: &Doc) -> [usize; 8] {
    [
        doc.of("IFCBUILDINGSTOREY").len(),
        doc.of("IFCCOLUMN").len(),
        doc.of("IFCBEAM").len(),
        doc.of("IFCSLAB").len(),
        doc.of("IFCWALL").len(),
        doc.of("IFCDOOR").len(),
        doc.of("IFCDUCTSEGMENT").len(),
        0,
    ]
}

// ---------------------------------------------------------------------------
// Expected geometry, metres. Storey k (0-based) at z = k * H, grid x_i = i * bay,
// y_j = j * bay. X = bays_x * bay, Y = bays_y * bay.
// ---------------------------------------------------------------------------

fn z_of(o: &GenOptions, k: u32) -> f64 {
    k as f64 * o.storey_height
}

fn xy_extent(o: &GenOptions) -> (f64, f64) {
    (o.bays_x as f64 * o.bay_size, o.bays_y as f64 * o.bay_size)
}

fn exp_slab(o: &GenOptions, k: u32) -> Bx {
    let (x, y) = xy_extent(o);
    let z = z_of(o, k);
    ([-0.4, -0.4, z - 0.25], [x + 0.4, y + 0.4, z])
}

fn exp_column(o: &GenOptions, k: u32, i: u32, j: u32) -> Bx {
    let (xi, yj) = (i as f64 * o.bay_size, j as f64 * o.bay_size);
    let z = z_of(o, k);
    (
        [xi - 0.2, yj - 0.2, z],
        [xi + 0.2, yj + 0.2, z + o.storey_height - 0.75],
    )
}

/// Beam along x on grid line y_j, spanning bay i.
fn exp_xbeam(o: &GenOptions, k: u32, i: u32, j: u32) -> Bx {
    let (x0, x1) = (i as f64 * o.bay_size, (i + 1) as f64 * o.bay_size);
    let yj = j as f64 * o.bay_size;
    let z = z_of(o, k);
    let h = o.storey_height;
    (
        [x0 + 0.2, yj - 0.15, z + h - 0.75],
        [x1 - 0.2, yj + 0.15, z + h - 0.25],
    )
}

/// Beam along y on grid line x_i, spanning bay j.
fn exp_ybeam(o: &GenOptions, k: u32, i: u32, j: u32) -> Bx {
    let xi = i as f64 * o.bay_size;
    let (y0, y1) = (j as f64 * o.bay_size, (j + 1) as f64 * o.bay_size);
    let z = z_of(o, k);
    let h = o.storey_height;
    (
        [xi - 0.15, y0 + 0.2, z + h - 0.75],
        [xi + 0.15, y1 - 0.2, z + h - 0.25],
    )
}

fn exp_wall(o: &GenOptions, k: u32, side: char) -> Bx {
    let (x, y) = xy_extent(o);
    let z = z_of(o, k);
    let zt = z + o.storey_height - 0.25;
    match side {
        'S' => ([-0.4, -0.4, z], [x + 0.4, -0.2, zt]),
        'N' => ([-0.4, y + 0.2, z], [x + 0.4, y + 0.4, zt]),
        'W' => ([-0.4, -0.2, z], [-0.2, y + 0.2, zt]),
        'E' => ([x + 0.2, -0.2, z], [x + 0.4, y + 0.2, zt]),
        _ => panic!("bad side"),
    }
}

fn exp_door(o: &GenOptions, k: u32) -> Bx {
    let c = o.bay_size / 2.0;
    let z = z_of(o, k);
    ([c - 0.45, -0.4, z], [c + 0.45, -0.2, z + 2.1])
}

/// Duct d on storey k. y centre = (j + 0.5) * bay + 0.6 * (d / bays_y) with integer division.
fn exp_duct(o: &GenOptions, k: u32, d: u32) -> Bx {
    let (x, _) = xy_extent(o);
    let h = o.storey_height;
    let z = z_of(o, k);
    let j = d % o.bays_y;
    let yc = (j as f64 + 0.5) * o.bay_size + 0.6 * ((d / o.bays_y) as f64);
    let (zl, zh) = if o.clash_ducts && d.is_multiple_of(2) {
        (z + h - 0.65, z + h - 0.35)
    } else {
        (z + h - 1.15, z + h - 0.85)
    };
    ([0.5, yc - 0.2, zl], [x - 0.5, yc + 0.2, zh])
}

fn beam_boxes_storey(doc: &Doc, o: &GenOptions, k: u32) -> Vec<Bx> {
    let prefix = format!("B-L{}-", k + 1);
    doc.of("IFCBEAM")
        .into_iter()
        .filter(|b| b.s(2).starts_with(&prefix))
        .map(|b| box_m(doc, b, o))
        .collect()
}

fn expected_beams_storey(o: &GenOptions, k: u32) -> Vec<Bx> {
    let mut v = Vec::new();
    for j in 0..=o.bays_y {
        for i in 0..o.bays_x {
            v.push(exp_xbeam(o, k, i, j));
        }
    }
    for i in 0..=o.bays_x {
        for j in 0..o.bays_y {
            v.push(exp_ybeam(o, k, i, j));
        }
    }
    v
}

/// Number of pairs (duct, beam) whose boxes overlap with positive volume.
fn duct_beam_overlaps(doc: &Doc, o: &GenOptions) -> usize {
    let ducts: Vec<Bx> = doc
        .of("IFCDUCTSEGMENT")
        .into_iter()
        .map(|d| box_m(doc, d, o))
        .collect();
    let beams: Vec<Bx> = doc
        .of("IFCBEAM")
        .into_iter()
        .map(|b| box_m(doc, b, o))
        .collect();
    let mut n = 0;
    for a in &ducts {
        for b in &beams {
            if (0..3).all(|i| a.0[i] < b.1[i] - 1e-9 && b.0[i] < a.1[i] - 1e-9) {
                n += 1;
            }
        }
    }
    n
}

fn check_global_ids(o: &GenOptions) {
    let (_, _, doc) = build(o);
    let mut seen = HashSet::new();
    let mut n = 0;
    for e in doc.data.iter().filter(|e| ROOTED.contains(&e.ty.as_str())) {
        let expected = plumb_ifc::new_global_id(o.seed * 1_000_003 + e.id);
        assert_eq!(e.s(0), expected.as_str(), "GlobalId of #{} {}", e.id, e.ty);
        assert_eq!(e.s(0).chars().count(), 22, "GlobalId length of #{}", e.id);
        seen.insert(e.s(0).to_string());
        n += 1;
    }
    assert!(n > 0, "no rooted entities found");
    assert_eq!(seen.len(), n, "GlobalIds must be unique");
}

// ---------------------------------------------------------------------------
// Harness self-checks
// ---------------------------------------------------------------------------

#[test]
fn harness_parses_quotes_nested_lists_typed_and_null_values() {
    let text = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
                #7=IFCWALL('a,(b);c',$,#3,(1.5E-5,-2),IFCLABEL('it''s'),.F.);\n\
                #8=IFCX(*,1.);\nENDSEC;\nEND-ISO-10303-21;\n";
    let doc = Doc::parse(text);
    let e = doc.get(7);
    assert_eq!(e.args.len(), 6);
    assert_eq!(e.s(0), "a,(b);c");
    assert!(e.arg(1).is_null());
    assert_eq!(e.r(2), 3);
    let list = e.arg(3).list().expect("list");
    assert_eq!(list[0].num(), Some(1.5e-5));
    assert_eq!(list[1].num(), Some(-2.0));
    assert_eq!(e.arg(4).string(), Some("it's"));
    assert_eq!(e.arg(4).typed_name(), Some("IFCLABEL"));
    assert_eq!(e.arg(5).enum_name(), Some("F"));
    assert_eq!(doc.get(8).arg(0), &Arg::Derived);
    assert_eq!(doc.header.len(), 1);
    assert_eq!(doc.header[0].ty, "FILE_SCHEMA");
}

#[test]
fn harness_parses_every_data_line_of_generated_default_file() {
    let (text, _, doc) = build(&default_opts());
    let lines = text
        .lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .count();
    assert_eq!(doc.data.len(), lines);
    assert_eq!(doc.index.len(), lines, "no duplicate instance ids");
}

// ---------------------------------------------------------------------------
// Header
// ---------------------------------------------------------------------------

#[test]
fn header_opens_with_iso_marker_and_ends_with_end_marker() {
    let (text, _, _) = build(&default_opts());
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(lines.first().copied(), Some("ISO-10303-21;"));
    assert_eq!(lines.get(1).copied(), Some("HEADER;"));
    assert_eq!(lines.last().copied(), Some("END-ISO-10303-21;"));
}

#[test]
fn header_section_precedes_data_section() {
    let (text, _, _) = build(&default_opts());
    let h = text.find("HEADER;").expect("HEADER;");
    let d = text.find("DATA;").expect("DATA;");
    assert!(h < d, "HEADER must come before DATA");
}

#[test]
fn header_file_description_is_view_definition_with_2_1() {
    let (_, _, doc) = build(&default_opts());
    let fd = doc
        .header
        .iter()
        .find(|e| e.ty == "FILE_DESCRIPTION")
        .expect("FILE_DESCRIPTION");
    let descs: Vec<&str> = fd
        .arg(0)
        .list()
        .expect("list")
        .iter()
        .filter_map(|a| a.string())
        .collect();
    assert_eq!(descs, vec!["ViewDefinition [DesignTransferView]"]);
    assert_eq!(fd.arg(1).string(), Some("2;1"));
}

#[test]
fn header_file_name_has_name_and_originating_system() {
    let (_, _, doc) = build(&default_opts());
    let fname = doc
        .header
        .iter()
        .find(|e| e.ty == "FILE_NAME")
        .expect("FILE_NAME");
    // IFC FILE_NAME order: 0 Name, 1 TimeStamp, 2 Author, 3 Organization,
    // 4 PreprocessorVersion, 5 OriginatingSystem, 6 Authorization.
    assert_eq!(fname.s(0), "plumb-gen.ifc");
    assert_eq!(fname.s(5), "plumb-gen");
}

#[test]
fn header_file_schema_is_ifc4() {
    let (_, _, doc) = build(&default_opts());
    let fs = doc
        .header
        .iter()
        .find(|e| e.ty == "FILE_SCHEMA")
        .expect("FILE_SCHEMA");
    let names: Vec<&str> = fs
        .arg(0)
        .list()
        .expect("list")
        .iter()
        .filter_map(|a| a.string())
        .collect();
    assert_eq!(names, vec!["IFC4"]);
}

#[test]
fn header_has_exactly_three_header_entities() {
    let (_, _, doc) = build(&default_opts());
    assert_eq!(doc.header.len(), 3);
}

// ---------------------------------------------------------------------------
// Summary counts
// ---------------------------------------------------------------------------

#[test]
fn default_options_summary_matches_hand_counts() {
    // 3 storeys; columns 3*5*4 = 60; beams 3*(4*4 + 3*5) = 93; slabs 3; walls 12;
    // doors 3; ducts 3*2 = 6; clashes 3 * ceil(2/2) * (4-1) = 9.
    let (_, s, _) = build(&default_opts());
    assert_eq!(counts_of(&s), [3, 60, 93, 3, 12, 3, 6, 9]);
}

#[test]
fn default_options_match_documented_defaults() {
    let d = GenOptions::default();
    assert_eq!(d.storeys, 3);
    assert_eq!(d.bays_x, 4);
    assert_eq!(d.bays_y, 3);
    assert_eq!(d.bay_size, 6.0);
    assert_eq!(d.storey_height, 3.5);
    assert_eq!(d.ducts_per_storey, 2);
    assert!(d.clash_ducts);
    assert!(d.millimetres);
    assert_eq!(d.seed, 1);
}

#[test]
fn single_storey_single_bay_no_ducts_summary() {
    // columns 1*2*2 = 4; beams 1*(1*2 + 1*2) = 4; slab 1; walls 4; door 1; ducts 0; clashes 0.
    let (_, s, _) = build(&opts(1, 1, 1, 0, true, true));
    assert_eq!(counts_of(&s), [1, 4, 4, 1, 4, 1, 0, 0]);
}

#[test]
fn two_storeys_2x3_bays_three_ducts_summary() {
    // columns 2*3*4 = 24; beams 2*(2*4 + 3*3) = 34; ducts 6; clashes 2 * ceil(3/2)=2 * (2-1) = 4.
    let (_, s, _) = build(&opts(2, 2, 3, 3, true, true));
    assert_eq!(counts_of(&s), [2, 24, 34, 2, 8, 2, 6, 4]);
}

#[test]
fn clash_ducts_off_reports_zero_expected_clashes() {
    let (_, s, _) = build(&opts(3, 4, 3, 2, false, true));
    assert_eq!(s.expected_duct_beam_clashes, 0);
    assert_eq!(s.ducts, 6);
}

#[test]
fn odd_duct_count_rounds_up_number_of_clashing_ducts() {
    // one storey, 4 bays in x, 3 ducts: even d = 0 and 2 clash -> ceil(3/2)=2 per storey, * 3 inner lines.
    let (_, s, _) = build(&opts(1, 4, 3, 3, true, true));
    assert_eq!(s.expected_duct_beam_clashes, 6);
}

#[test]
fn single_bay_in_x_gives_no_clashes() {
    // Inner lines x_1..x_{bays_x-1} do not exist when bays_x = 1.
    let (_, s, _) = build(&opts(2, 1, 3, 4, true, true));
    assert_eq!(s.expected_duct_beam_clashes, 0);
}

#[test]
fn single_duct_clashes_once_per_inner_line() {
    // ceil(1/2) = 1 clashing duct per storey, times (bays_x - 1) = 2, times 2 storeys.
    let (_, s, _) = build(&opts(2, 3, 2, 1, true, true));
    assert_eq!(s.expected_duct_beam_clashes, 4);
}

#[test]
fn summary_counts_scale_with_number_of_storeys() {
    let (_, s, _) = build(&opts(5, 4, 3, 2, true, true));
    // per storey: columns 20, beams 31, slab 1, walls 4, door 1, ducts 2, clashes 3
    assert_eq!(counts_of(&s), [5, 100, 155, 5, 20, 5, 10, 15]);
}

#[test]
fn non_square_grid_column_and_beam_counts() {
    // 2 storeys, bays 5 x 2: columns 2*(6*3)=36; beams 2*(5*3 + 2*6)=54.
    let (_, s, _) = build(&opts(2, 5, 2, 0, false, true));
    assert_eq!(s.columns, 36);
    assert_eq!(s.beams, 54);
}

#[test]
fn zero_storeys_gives_all_zero_counts() {
    let (text, s, _) = build(&opts(0, 4, 3, 2, true, true));
    assert_eq!(counts_of(&s), [0; 8]);
    let lines = text
        .lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .count();
    assert_eq!(s.entities, lines);
}

#[test]
fn zero_ducts_writes_no_duct_entities() {
    let (_, s, doc) = build(&opts(2, 4, 3, 0, true, true));
    assert_eq!(s.ducts, 0);
    assert!(doc.of("IFCDUCTSEGMENT").is_empty());
}

#[test]
fn millimetre_flag_does_not_change_counts() {
    let (_, a, _) = build(&opts(3, 4, 3, 2, true, true));
    let (_, b, _) = build(&opts(3, 4, 3, 2, true, false));
    assert_eq!(a, b);
}

// ---------------------------------------------------------------------------
// File counts against the summary
// ---------------------------------------------------------------------------

#[test]
fn file_counts_match_summary_default() {
    let (text, s, doc) = build(&default_opts());
    let f = file_counts(&doc);
    assert_eq!(f[..7], counts_of(&s)[..7]);
    assert_eq!(text.matches("=IFCCOLUMN(").count(), s.columns);
    assert_eq!(text.matches("=IFCBEAM(").count(), s.beams);
    assert_eq!(text.matches("=IFCWALL(").count(), s.walls);
    assert_eq!(text.matches("=IFCDUCTSEGMENT(").count(), s.ducts);
}

#[test]
fn file_counts_match_summary_single_bay_no_ducts() {
    let (_, s, doc) = build(&opts(1, 1, 1, 0, true, true));
    assert_eq!(file_counts(&doc)[..7], counts_of(&s)[..7]);
}

#[test]
fn file_counts_match_summary_two_storeys_odd_ducts() {
    let (_, s, doc) = build(&opts(2, 2, 3, 3, true, true));
    assert_eq!(file_counts(&doc)[..7], counts_of(&s)[..7]);
}

#[test]
fn file_counts_match_summary_clash_off_wide_grid() {
    let (_, s, doc) = build(&opts(2, 6, 1, 5, false, false));
    assert_eq!(file_counts(&doc)[..7], counts_of(&s)[..7]);
}

#[test]
fn summary_entities_equals_number_of_instance_lines() {
    for o in [
        default_opts(),
        opts(1, 1, 1, 0, true, true),
        opts(2, 2, 3, 3, false, false),
    ] {
        let (text, s, _) = build(&o);
        let lines = text
            .lines()
            .filter(|l| l.trim_start().starts_with('#'))
            .count();
        assert_eq!(s.entities, lines);
    }
}

#[test]
fn entity_ids_are_sequential_from_one() {
    let (_, s, doc) = build(&default_opts());
    let mut ids: Vec<u64> = doc.data.iter().map(|e| e.id).collect();
    ids.sort_unstable();
    let expected: Vec<u64> = (1..=ids.len() as u64).collect();
    assert_eq!(ids, expected);
    assert_eq!(ids.len(), s.entities);
}

#[test]
fn entity_ids_are_unique() {
    let (_, _, doc) = build(&opts(2, 3, 3, 4, true, true));
    assert_eq!(doc.index.len(), doc.data.len());
}

// ---------------------------------------------------------------------------
// Attribute counts per IFC4 type
// ---------------------------------------------------------------------------

fn assert_arity(doc: &Doc, ty: &str, n: usize) {
    let v = doc.of(ty);
    assert!(!v.is_empty(), "no {ty} written");
    for e in v {
        assert_eq!(e.args.len(), n, "#{} {} attribute count", e.id, ty);
    }
}

#[test]
fn attr_count_project_is_9() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCPROJECT", 9);
}

#[test]
fn attr_count_site_is_14() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCSITE", 14);
}

#[test]
fn attr_count_building_is_12() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCBUILDING", 12);
}

#[test]
fn attr_count_building_storey_is_10() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCBUILDINGSTOREY", 10);
}

#[test]
fn attr_count_wall_is_9() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCWALL", 9);
}

#[test]
fn attr_count_slab_is_9() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCSLAB", 9);
}

#[test]
fn attr_count_column_is_9() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCCOLUMN", 9);
}

#[test]
fn attr_count_beam_is_9() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCBEAM", 9);
}

#[test]
fn attr_count_duct_segment_is_9() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCDUCTSEGMENT", 9);
}

#[test]
fn attr_count_opening_element_is_9() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCOPENINGELEMENT", 9);
}

#[test]
fn attr_count_door_is_13() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCDOOR", 13);
}

#[test]
fn attr_count_rel_aggregates_is_6() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCRELAGGREGATES", 6);
}

#[test]
fn attr_count_rel_contained_in_spatial_structure_is_6() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCRELCONTAINEDINSPATIALSTRUCTURE", 6);
}

#[test]
fn attr_count_rel_voids_element_is_6() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCRELVOIDSELEMENT", 6);
}

#[test]
fn attr_count_rel_fills_element_is_6() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCRELFILLSELEMENT", 6);
}

#[test]
fn attr_count_rel_defines_by_properties_is_6() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCRELDEFINESBYPROPERTIES", 6);
}

#[test]
fn attr_count_property_set_is_5() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCPROPERTYSET", 5);
}

#[test]
fn attr_count_property_single_value_is_4() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCPROPERTYSINGLEVALUE", 4);
}

#[test]
fn attr_count_unit_assignment_is_1() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCUNITASSIGNMENT", 1);
}

#[test]
fn attr_count_si_unit_is_4() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCSIUNIT", 4);
}

#[test]
fn attr_count_geometric_context_is_6() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCGEOMETRICREPRESENTATIONCONTEXT", 6);
}

#[test]
fn attr_count_geometric_subcontext_is_10() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCGEOMETRICREPRESENTATIONSUBCONTEXT", 10);
}

#[test]
fn attr_count_local_placement_is_2() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCLOCALPLACEMENT", 2);
}

#[test]
fn attr_count_axis2_placement_3d_is_3() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCAXIS2PLACEMENT3D", 3);
}

#[test]
fn attr_count_axis2_placement_2d_is_2() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCAXIS2PLACEMENT2D", 2);
}

#[test]
fn attr_count_cartesian_point_and_direction_are_1() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCCARTESIANPOINT", 1);
    assert_arity(&doc, "IFCDIRECTION", 1);
}

#[test]
fn attr_count_product_definition_shape_is_3() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCPRODUCTDEFINITIONSHAPE", 3);
}

#[test]
fn attr_count_shape_representation_is_4() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCSHAPEREPRESENTATION", 4);
}

#[test]
fn attr_count_extruded_area_solid_is_4() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCEXTRUDEDAREASOLID", 4);
}

#[test]
fn attr_count_rectangle_profile_is_5() {
    let (_, _, doc) = build(&default_opts());
    assert_arity(&doc, "IFCRECTANGLEPROFILEDEF", 5);
}

#[test]
fn door_attributes_by_position() {
    // IFC4 IfcDoor: 8 OverallHeight, 9 OverallWidth, 10 PredefinedType, 11 OperationType.
    let (_, _, doc) = build(&default_opts());
    let door = doc.named("IFCDOOR", "D-L1");
    assert_eq!(door.arg(10).enum_name(), Some("DOOR"));
    assert_eq!(door.arg(11).enum_name(), Some("SINGLE_SWING_LEFT"));
}

#[test]
fn element_predefined_types_are_standard_floor_rigid_opening() {
    // Position 8 is PredefinedType for walls, slabs, ducts and openings.
    let (_, _, doc) = build(&default_opts());
    assert_eq!(doc.of("IFCWALL")[0].arg(8).enum_name(), Some("STANDARD"));
    assert_eq!(doc.of("IFCSLAB")[0].arg(8).enum_name(), Some("FLOOR"));
    assert_eq!(
        doc.of("IFCDUCTSEGMENT")[0].arg(8).enum_name(),
        Some("RIGIDSEGMENT")
    );
    assert_eq!(
        doc.of("IFCOPENINGELEMENT")[0].arg(8).enum_name(),
        Some("OPENING")
    );
}

// ---------------------------------------------------------------------------
// Units and spatial structure
// ---------------------------------------------------------------------------

fn length_units(doc: &Doc) -> Vec<&Ent> {
    doc.of("IFCSIUNIT")
        .into_iter()
        .filter(|u| u.arg(1).enum_name() == Some("LENGTHUNIT"))
        .collect()
}

#[test]
fn length_unit_is_milli_metre_when_millimetres() {
    let (_, _, doc) = build(&opts(1, 1, 1, 0, true, true));
    let units = length_units(&doc);
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].arg(3).enum_name(), Some("METRE"));
    assert_eq!(units[0].arg(2).enum_name(), Some("MILLI"));
}

#[test]
fn length_unit_is_plain_metre_when_metres() {
    let (_, _, doc) = build(&opts(1, 1, 1, 0, true, false));
    let units = length_units(&doc);
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].arg(3).enum_name(), Some("METRE"));
    assert!(
        units[0].arg(2).is_null(),
        "no prefix expected in metre mode"
    );
}

#[test]
fn project_units_in_context_reference_the_length_unit() {
    let (_, _, doc) = build(&default_opts());
    let project = doc.of("IFCPROJECT");
    assert_eq!(project.len(), 1);
    let ua = doc.get(project[0].r(8));
    assert_eq!(ua.ty, "IFCUNITASSIGNMENT");
    let units = ua.refs_at(0);
    let length = length_units(&doc)[0].id;
    assert!(units.contains(&length));
}

#[test]
fn area_and_volume_units_are_present() {
    let (_, _, doc) = build(&default_opts());
    let names: Vec<&str> = doc
        .of("IFCSIUNIT")
        .into_iter()
        .map(|u| u.arg(3).enum_name().unwrap_or(""))
        .collect();
    assert!(names.contains(&"SQUARE_METRE"));
    assert!(names.contains(&"CUBIC_METRE"));
}

#[test]
fn storey_elevations_in_millimetres() {
    // Storey 2 sits at 1 * 3.5 m = 3.5 model metres written x1000 = 3500.
    let o = opts(3, 4, 3, 2, true, true);
    let (_, _, doc) = build(&o);
    let s2 = doc.named("IFCBUILDINGSTOREY", "Level 2");
    assert!(close(s2.arg(9).num().unwrap(), 3500.0));
    let s3 = doc.named("IFCBUILDINGSTOREY", "Level 3");
    assert!(close(s3.arg(9).num().unwrap(), 7000.0));
}

#[test]
fn storey_elevations_in_metres() {
    let (_, _, doc) = build(&opts(3, 4, 3, 2, true, false));
    assert!(close(
        doc.named("IFCBUILDINGSTOREY", "Level 1")
            .arg(9)
            .num()
            .unwrap(),
        0.0
    ));
    assert!(close(
        doc.named("IFCBUILDINGSTOREY", "Level 2")
            .arg(9)
            .num()
            .unwrap(),
        3.5
    ));
    assert!(close(
        doc.named("IFCBUILDINGSTOREY", "Level 3")
            .arg(9)
            .num()
            .unwrap(),
        7.0
    ));
}

#[test]
fn storeys_are_named_level_one_to_n() {
    let (_, s, doc) = build(&opts(4, 2, 2, 1, true, true));
    let mut names: Vec<&str> = doc
        .of("IFCBUILDINGSTOREY")
        .into_iter()
        .map(|e| e.s(2))
        .collect();
    names.sort_unstable();
    assert_eq!(names, vec!["Level 1", "Level 2", "Level 3", "Level 4"]);
    assert_eq!(s.storeys, 4);
}

#[test]
fn aggregates_link_project_site_building_and_storeys() {
    let (_, _, doc) = build(&default_opts());
    let project = doc.of("IFCPROJECT")[0].id;
    let site = doc.of("IFCSITE")[0].id;
    let building = doc.of("IFCBUILDING")[0].id;
    let storeys: HashSet<u64> = doc.of("IFCBUILDINGSTOREY").iter().map(|e| e.id).collect();
    let aggs = doc.of("IFCRELAGGREGATES");
    let find = |parent: u64| -> Vec<u64> {
        let rels: Vec<&&Ent> = aggs.iter().filter(|r| r.r(4) == parent).collect();
        assert_eq!(rels.len(), 1, "one aggregate relation for #{parent}");
        rels[0].refs_at(5)
    };
    assert_eq!(find(project), vec![site]);
    assert_eq!(find(site), vec![building]);
    let below: HashSet<u64> = find(building).into_iter().collect();
    assert_eq!(below, storeys);
}

// ---------------------------------------------------------------------------
// Geometry: sample boxes, scaling, placements
// ---------------------------------------------------------------------------

#[test]
fn slab_level_one_box_default() {
    // x [-0.4, 24.4], y [-0.4, 18.4], z [-0.25, 0].
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCSLAB", "Slab L1", &o),
        ([-0.4, -0.4, -0.25], [24.4, 18.4, 0.0]),
        "Slab L1",
    );
}

#[test]
fn slab_level_two_box_default_uses_storey_elevation() {
    // z in [3.5 - 0.25, 3.5] = [3.25, 3.5].
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCSLAB", "Slab L2", &o),
        ([-0.4, -0.4, 3.25], [24.4, 18.4, 3.5]),
        "Slab L2",
    );
}

#[test]
fn slab_boxes_match_expected_for_every_storey() {
    let o = opts(3, 2, 2, 0, false, true);
    let (_, _, doc) = build(&o);
    for k in 0..o.storeys {
        let name = format!("Slab L{}", k + 1);
        assert_box(named_m(&doc, "IFCSLAB", &name, &o), exp_slab(&o, k), &name);
    }
}

#[test]
fn column_corner_box_level_one() {
    // C-L1-0-0 at grid (0, 0): x [-0.2, 0.2], y [-0.2, 0.2], z [0, 3.5 - 0.75 = 2.75].
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCCOLUMN", "C-L1-0-0", &o),
        ([-0.2, -0.2, 0.0], [0.2, 0.2, 2.75]),
        "C-L1-0-0",
    );
}

#[test]
fn column_interior_box_level_two_far_corner() {
    // C-L2-4-3 at (24, 18), storey at 3.5: x [23.8, 24.2], y [17.8, 18.2], z [3.5, 6.25].
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCCOLUMN", "C-L2-4-3", &o),
        ([23.8, 17.8, 3.5], [24.2, 18.2, 6.25]),
        "C-L2-4-3",
    );
}

#[test]
fn column_names_follow_grid_pattern_per_storey() {
    let o = default_opts();
    let (_, _, doc) = build(&o);
    let mut got: Vec<&str> = doc
        .of("IFCCOLUMN")
        .into_iter()
        .map(|c| c.s(2))
        .filter(|n| n.starts_with("C-L1-"))
        .collect();
    got.sort_unstable();
    let mut want: Vec<String> = Vec::new();
    for i in 0..=o.bays_x {
        for j in 0..=o.bays_y {
            want.push(format!("C-L1-{i}-{j}"));
        }
    }
    want.sort_unstable();
    assert_eq!(got, want.iter().map(|s| s.as_str()).collect::<Vec<_>>());
}

#[test]
fn beam_names_numbered_from_one_per_storey() {
    let o = opts(2, 2, 2, 0, false, true);
    let (_, _, doc) = build(&o);
    let mut got: Vec<String> = doc
        .of("IFCBEAM")
        .iter()
        .map(|b| b.s(2).to_string())
        .filter(|n| n.starts_with("B-L2-"))
        .collect();
    got.sort();
    let n = o.bays_x * (o.bays_y + 1) + o.bays_y * (o.bays_x + 1);
    let mut want: Vec<String> = (1..=n).map(|k| format!("B-L2-{k}")).collect();
    want.sort();
    assert_eq!(got, want);
}

#[test]
fn beam_boxes_level_one_match_grid_segments() {
    // Along x: [x_i+0.2, x_{i+1}-0.2] x [y_j-0.15, y_j+0.15]; along y: [x_i-0.15, x_i+0.15] x [y_j+0.2, y_{j+1}-0.2];
    // z in [2.75, 3.25]. Compared as a multiset because beam numbering is not specified.
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_same_boxes(
        &beam_boxes_storey(&doc, &o, 0),
        &expected_beams_storey(&o, 0),
        "beams L1",
    );
}

#[test]
fn beam_boxes_level_two_in_metres_mode() {
    let o = opts(3, 4, 3, 2, true, false);
    let (_, _, doc) = build(&o);
    assert_same_boxes(
        &beam_boxes_storey(&doc, &o, 1),
        &expected_beams_storey(&o, 1),
        "beams L2 metres",
    );
}

#[test]
fn beam_boxes_in_grid_with_custom_bay_size() {
    let mut o = opts(1, 3, 2, 0, false, true);
    o.bay_size = 4.5;
    let (_, _, doc) = build(&o);
    assert_same_boxes(
        &beam_boxes_storey(&doc, &o, 0),
        &expected_beams_storey(&o, 0),
        "beams 4.5 m",
    );
}

#[test]
fn wall_boxes_level_one_all_four_sides() {
    // S: x [-0.4, 24.4] y [-0.4, -0.2]; N: y [18.2, 18.4]; W: x [-0.4, -0.2] y [-0.2, 18.2]; E: x [24.2, 24.4].
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCWALL", "W-L1-S", &o),
        exp_wall(&o, 0, 'S'),
        "W-L1-S",
    );
    assert_box(
        named_m(&doc, "IFCWALL", "W-L1-N", &o),
        exp_wall(&o, 0, 'N'),
        "W-L1-N",
    );
    assert_box(
        named_m(&doc, "IFCWALL", "W-L1-W", &o),
        exp_wall(&o, 0, 'W'),
        "W-L1-W",
    );
    assert_box(
        named_m(&doc, "IFCWALL", "W-L1-E", &o),
        exp_wall(&o, 0, 'E'),
        "W-L1-E",
    );
}

#[test]
fn wall_boxes_top_of_storey_three() {
    // z in [7.0, 10.25] for storey 3 (k = 2, H = 3.5, top = z + 3.5 - 0.25).
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCWALL", "W-L3-E", &o),
        ([24.2, -0.2, 7.0], [24.4, 18.2, 10.25]),
        "W-L3-E",
    );
}

#[test]
fn door_box_in_south_wall_default() {
    // centre x = 6/2 = 3: x [2.55, 3.45], y [-0.4, -0.2], z [0, 2.1].
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCDOOR", "D-L1", &o),
        ([2.55, -0.4, 0.0], [3.45, -0.2, 2.1]),
        "D-L1",
    );
}

#[test]
fn door_overall_dimensions_written_in_millimetres() {
    // Lengths are written x1000 in millimetre mode: 2.1 m -> 2100, 0.9 m -> 900.
    let (_, _, doc) = build(&default_opts());
    let door = doc.named("IFCDOOR", "D-L1");
    assert!(close(door.arg(8).num().unwrap(), 2100.0));
    assert!(close(door.arg(9).num().unwrap(), 900.0));
}

#[test]
fn door_overall_dimensions_written_in_metres() {
    let (_, _, doc) = build(&opts(1, 4, 3, 0, true, false));
    let door = doc.named("IFCDOOR", "D-L1");
    assert!(close(door.arg(8).num().unwrap(), 2.1));
    assert!(close(door.arg(9).num().unwrap(), 0.9));
}

#[test]
fn opening_box_equals_door_and_voids_the_south_wall() {
    // IfcRelVoidsElement(wall S, opening), IfcRelFillsElement(opening, door); opening box = door box.
    let o = opts(2, 4, 3, 2, true, true);
    let (_, _, doc) = build(&o);
    let voids = doc.of("IFCRELVOIDSELEMENT");
    assert_eq!(voids.len(), 2);
    for v in voids {
        let wall = doc.get(v.r(4));
        let opening = doc.get(v.r(5));
        assert_eq!(wall.ty, "IFCWALL");
        assert_eq!(opening.ty, "IFCOPENINGELEMENT");
        let k = wall
            .s(2)
            .strip_prefix("W-L")
            .and_then(|r| r.strip_suffix("-S"))
            .expect("south wall name");
        let k: u32 = k.parse::<u32>().expect("storey number") - 1;
        assert_box(box_m(&doc, opening, &o), exp_door(&o, k), "opening box");
        let fill = doc
            .of("IFCRELFILLSELEMENT")
            .into_iter()
            .find(|f| f.r(4) == opening.id)
            .expect("fills rel");
        let door = doc.get(fill.r(5));
        assert_eq!(door.ty, "IFCDOOR");
        assert_eq!(door.s(2), format!("D-L{}", k + 1));
        assert_box(box_m(&doc, door, &o), exp_door(&o, k), "door box");
    }
}

#[test]
fn duct_boxes_level_one_default() {
    // d = 0 (even, clashing): y centre 3.0, z [2.85, 3.15]. d = 1 (odd): j = 1, y centre 9.0, z [2.35, 2.65].
    let o = default_opts();
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCDUCTSEGMENT", "Duct L1-1", &o),
        ([0.5, 2.8, 2.85], [23.5, 3.2, 3.15]),
        "Duct L1-1",
    );
    assert_box(
        named_m(&doc, "IFCDUCTSEGMENT", "Duct L1-2", &o),
        ([0.5, 8.8, 2.35], [23.5, 9.2, 2.65]),
        "Duct L1-2",
    );
}

#[test]
fn duct_y_centre_uses_integer_division_of_duct_index_by_bays_y() {
    // bays_y = 3, 5 ducts, storey 1, bay 6:
    // d=2: j=2, 0.6*(2/3)=0 -> y 15.0; d=3: j=0, 0.6*(3/3)=0.6 -> 3.6; d=4: j=1, 0.6*(4/3)=0.6 -> 9.6.
    let o = opts(1, 4, 3, 5, true, true);
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCDUCTSEGMENT", "Duct L1-3", &o),
        ([0.5, 14.8, 2.85], [23.5, 15.2, 3.15]),
        "Duct L1-3",
    );
    assert_box(
        named_m(&doc, "IFCDUCTSEGMENT", "Duct L1-4", &o),
        ([0.5, 3.4, 2.35], [23.5, 3.8, 2.65]),
        "Duct L1-4",
    );
    assert_box(
        named_m(&doc, "IFCDUCTSEGMENT", "Duct L1-5", &o),
        ([0.5, 9.4, 2.85], [23.5, 9.8, 3.15]),
        "Duct L1-5",
    );
}

#[test]
fn duct_x_range_is_building_length_minus_half_metre_each_end() {
    // x in [0.5, X - 0.5] with X = 4 * 6 = 24.
    let o = opts(2, 4, 3, 2, true, true);
    let (_, _, doc) = build(&o);
    for e in doc.of("IFCDUCTSEGMENT") {
        let b = box_m(&doc, e, &o);
        assert!(
            close(b.0[0], 0.5) && close(b.1[0], 23.5),
            "duct x range {:?}",
            b
        );
    }
}

#[test]
fn clash_ducts_even_ducts_lie_inside_beam_depth_on_every_storey() {
    // Beam depth on storey k: z in [z_k + 2.75, z_k + 3.25]; even ducts z in [z_k + 2.85, z_k + 3.15].
    let o = opts(3, 4, 3, 4, true, true);
    let (_, _, doc) = build(&o);
    for k in 0..o.storeys {
        let base = z_of(&o, k);
        for d in [0u32, 2] {
            let name = format!("Duct L{}-{}", k + 1, d + 1);
            let b = box_m(&doc, doc.named("IFCDUCTSEGMENT", &name), &o);
            assert!(
                b.0[2] >= base + 2.75 - 1e-9 && b.1[2] <= base + 3.25 + 1e-9,
                "{name} z range {:?}",
                b
            );
            assert_box(b, exp_duct(&o, k, d), &name);
        }
    }
}

#[test]
fn clash_ducts_odd_ducts_sit_0_10_below_the_beams() {
    // Odd duct top = beam bottom - 0.10: 2.65 = 2.75 - 0.10 on storey 1.
    let o = default_opts();
    let (_, _, doc) = build(&o);
    let b = named_m(&doc, "IFCDUCTSEGMENT", "Duct L1-2", &o);
    assert!(close(b.1[2], 2.75 - 0.10), "odd duct top {}", b.1[2]);
}

#[test]
fn clash_ducts_off_puts_every_duct_below_the_beams() {
    let o = opts(2, 4, 3, 2, false, true);
    let (_, _, doc) = build(&o);
    for k in 0..o.storeys {
        for d in 0..o.ducts_per_storey {
            let name = format!("Duct L{}-{}", k + 1, d + 1);
            let b = box_m(&doc, doc.named("IFCDUCTSEGMENT", &name), &o);
            assert_box(b, exp_duct(&o, k, d), &name);
            assert!(
                b.1[2] <= z_of(&o, k) + 2.75 + 1e-9,
                "{name} must not reach beam depth"
            );
        }
    }
}

#[test]
fn geometry_with_custom_bay_size_and_storey_height() {
    // bay 5.0, height 4.0 in metres mode, 4 x 3 bays: X = 20, Y = 15.
    let mut o = opts(2, 4, 3, 0, false, false);
    o.bay_size = 5.0;
    o.storey_height = 4.0;
    let (_, _, doc) = build(&o);
    assert_box(
        named_m(&doc, "IFCSLAB", "Slab L2", &o),
        ([-0.4, -0.4, 3.75], [20.4, 15.4, 4.0]),
        "Slab L2",
    );
    assert_box(
        named_m(&doc, "IFCDOOR", "D-L2", &o),
        ([2.05, -0.4, 4.0], [2.95, -0.2, 6.1]),
        "D-L2",
    );
    // column z [4.0, 4.0 + 4.0 - 0.75 = 7.25]
    assert_box(
        named_m(&doc, "IFCCOLUMN", "C-L2-4-3", &o),
        ([19.8, 14.8, 4.0], [20.2, 15.2, 7.25]),
        "C-L2-4-3",
    );
}

#[test]
fn profile_dimensions_and_extrusion_depth_in_millimetres() {
    // Wall S: plan size x 24.8 m, y 0.2 m, height 3.25 m -> written 24800, 200, 3250.
    let (_, _, doc) = build(&default_opts());
    let wall = doc.named("IFCWALL", "W-L1-S");
    let solid = solid_of(&doc, wall);
    let prof = profile_of(&doc, solid);
    assert!(close(prof.arg(3).num().unwrap(), 24800.0));
    assert!(close(prof.arg(4).num().unwrap(), 200.0));
    assert!(close(solid.arg(3).num().unwrap(), 3250.0));
}

#[test]
fn profile_position_centres_rectangle_on_half_dimensions() {
    // Wall S profile Position at (dx/2, dy/2) = (12.4, 0.1) m -> (12400, 100).
    let (_, _, doc) = build(&default_opts());
    let wall = doc.named("IFCWALL", "W-L1-S");
    let prof = profile_of(&doc, solid_of(&doc, wall));
    let loc = doc.point(doc.get(prof.r(2)).r(0));
    assert!(
        close(loc[0], 12400.0) && close(loc[1], 100.0),
        "profile centre {loc:?}"
    );
}

#[test]
fn extrusion_direction_is_z_axis() {
    let (_, _, doc) = build(&default_opts());
    for e in elements(&doc) {
        let solid = solid_of(&doc, e);
        assert_eq!(
            doc.direction(solid.r(2)),
            [0.0, 0.0, 1.0],
            "extrusion direction of #{}",
            e.id
        );
    }
}

#[test]
fn element_placements_are_relative_to_their_storey() {
    let (_, _, doc) = build(&default_opts());
    let storey_placements: HashSet<u64> =
        doc.of("IFCBUILDINGSTOREY").iter().map(|s| s.r(5)).collect();
    for e in elements(&doc) {
        let placement = doc.get(e.r(5));
        assert_eq!(placement.ty, "IFCLOCALPLACEMENT");
        let parent = placement.r(0);
        assert!(
            storey_placements.contains(&parent),
            "#{} placed relative to a non-storey placement",
            e.id
        );
    }
}

#[test]
fn storey_origin_at_elevation_and_building_and_site_at_origin() {
    let o = opts(3, 4, 3, 2, true, true);
    let (_, _, doc) = build(&o);
    let storey = doc.named("IFCBUILDINGSTOREY", "Level 2");
    let f = doc.local(storey.r(5));
    assert_box(
        ([f.o[0], f.o[1], f.o[2]], [0.0; 3]),
        ([0.0, 0.0, 3500.0], [0.0; 3]),
        "storey 2 origin (mm)",
    );
    let building = doc.of("IFCBUILDING")[0];
    let bf = doc.local(building.r(5));
    assert_eq!(bf.o, [0.0, 0.0, 0.0]);
    let site = doc.of("IFCSITE")[0];
    assert_eq!(doc.local(site.r(5)).o, [0.0, 0.0, 0.0]);
}

#[test]
fn every_element_has_body_swept_solid_with_one_extruded_solid() {
    let (_, _, doc) = build(&default_opts());
    for e in elements(&doc) {
        let pds = doc.get(e.r(6));
        assert_eq!(pds.ty, "IFCPRODUCTDEFINITIONSHAPE");
        let reps = pds.refs_at(2);
        assert_eq!(reps.len(), 1);
        let shape = doc.get(reps[0]);
        assert_eq!(shape.ty, "IFCSHAPEREPRESENTATION");
        assert_eq!(shape.s(1), "Body");
        assert_eq!(shape.s(2), "SweptSolid");
        assert_eq!(shape.refs_at(3).len(), 1);
        assert_eq!(doc.get(shape.refs_at(3)[0]).ty, "IFCEXTRUDEDAREASOLID");
    }
}

#[test]
fn model_context_has_precision_and_three_dimensions() {
    // 3D context named 'Model' (in ContextType or ContextIdentifier), precision 1.E-5.
    let (_, _, doc) = build(&default_opts());
    let ctx = doc
        .of("IFCGEOMETRICREPRESENTATIONCONTEXT")
        .into_iter()
        .find(|c| c.arg(0).string() == Some("Model") || c.arg(1).string() == Some("Model"))
        .expect("Model context");
    assert_eq!(ctx.arg(2).num(), Some(3.0));
    assert!(close(ctx.arg(3).num().unwrap(), 1e-5));
}

#[test]
fn body_subcontext_is_present() {
    let (_, _, doc) = build(&default_opts());
    let found = doc
        .of("IFCGEOMETRICREPRESENTATIONSUBCONTEXT")
        .into_iter()
        .any(|c| c.arg(0).string() == Some("Body") || c.arg(1).string() == Some("Body"));
    assert!(found, "a 'Body' subcontext must exist");
}

#[test]
fn element_geometry_is_identical_with_millimetres_off() {
    // Same element boxes in metres when millimetres is false.
    let o = opts(2, 4, 3, 2, true, false);
    let (_, _, doc) = build(&o);
    for k in 0..o.storeys {
        let name = format!("Slab L{}", k + 1);
        assert_box(named_m(&doc, "IFCSLAB", &name, &o), exp_slab(&o, k), &name);
        for d in 0..o.ducts_per_storey {
            let name = format!("Duct L{}-{}", k + 1, d + 1);
            assert_box(
                named_m(&doc, "IFCDUCTSEGMENT", &name, &o),
                exp_duct(&o, k, d),
                &name,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// clash_ducts geometry, checked by overlap
// ---------------------------------------------------------------------------

#[test]
fn geometric_duct_beam_overlaps_match_expected_clashes_default() {
    let o = default_opts();
    let (_, s, doc) = build(&o);
    assert_eq!(duct_beam_overlaps(&doc, &o), s.expected_duct_beam_clashes);
    assert_eq!(s.expected_duct_beam_clashes, 9);
}

#[test]
fn geometric_duct_beam_overlaps_match_expected_for_two_storeys_odd_ducts() {
    let o = opts(2, 2, 3, 3, true, true);
    let (_, s, doc) = build(&o);
    assert_eq!(duct_beam_overlaps(&doc, &o), s.expected_duct_beam_clashes);
    assert_eq!(s.expected_duct_beam_clashes, 4);
}

#[test]
fn geometric_duct_beam_overlaps_match_expected_for_single_row_many_ducts() {
    let o = opts(1, 3, 1, 5, true, true);
    let (_, s, doc) = build(&o);
    assert_eq!(duct_beam_overlaps(&doc, &o), s.expected_duct_beam_clashes);
    assert_eq!(s.expected_duct_beam_clashes, 6);
}

#[test]
fn geometric_duct_beam_overlaps_zero_for_single_bay_in_x() {
    let o = opts(1, 1, 1, 2, true, true);
    let (_, s, doc) = build(&o);
    assert_eq!(duct_beam_overlaps(&doc, &o), 0);
    assert_eq!(s.expected_duct_beam_clashes, 0);
}

#[test]
fn geometric_duct_beam_overlaps_zero_when_clash_ducts_off() {
    let o = opts(2, 4, 3, 2, false, true);
    let (_, s, doc) = build(&o);
    assert_eq!(duct_beam_overlaps(&doc, &o), 0);
    assert_eq!(s.expected_duct_beam_clashes, 0);
}

// ---------------------------------------------------------------------------
// Property sets
// ---------------------------------------------------------------------------

fn pset_props(doc: &Doc, element: u64) -> (&Ent, Vec<&Ent>) {
    let rels: Vec<&Ent> = doc
        .of("IFCRELDEFINESBYPROPERTIES")
        .into_iter()
        .filter(|r| r.refs_at(4).contains(&element))
        .collect();
    assert_eq!(
        rels.len(),
        1,
        "one IfcRelDefinesByProperties for #{element}"
    );
    let pset = doc.get(rels[0].r(5));
    assert_eq!(pset.ty, "IFCPROPERTYSET");
    let props = pset.refs_at(4).iter().map(|p| doc.get(*p)).collect();
    (pset, props)
}

fn prop<'a>(props: &[&'a Ent], name: &str) -> &'a Ent {
    props
        .iter()
        .copied()
        .find(|p| p.s(0) == name)
        .unwrap_or_else(|| panic!("property {name} missing"))
}

#[test]
fn wall_pset_common_has_external_flag_and_fire_rating() {
    let (_, _, doc) = build(&default_opts());
    let wall = doc.named("IFCWALL", "W-L1-N");
    let (pset, props) = pset_props(&doc, wall.id);
    assert_eq!(pset.s(2), "Pset_WallCommon");
    assert_eq!(props.len(), 2);
    let ext = prop(&props, "IsExternal");
    assert_eq!(ext.arg(2).typed_name(), Some("IFCBOOLEAN"));
    assert_eq!(ext.arg(2).enum_name(), Some("T"));
    let fr = prop(&props, "FireRating");
    assert_eq!(fr.arg(2).typed_name(), Some("IFCLABEL"));
    assert_eq!(fr.arg(2).string(), Some("60"));
}

#[test]
fn column_pset_common_load_bearing_true() {
    let (_, _, doc) = build(&default_opts());
    let col = doc.named("IFCCOLUMN", "C-L2-1-1");
    let (pset, props) = pset_props(&doc, col.id);
    assert_eq!(pset.s(2), "Pset_ColumnCommon");
    assert_eq!(props.len(), 1);
    let lb = prop(&props, "LoadBearing");
    assert_eq!(lb.arg(2).typed_name(), Some("IFCBOOLEAN"));
    assert_eq!(lb.arg(2).enum_name(), Some("T"));
}

#[test]
fn duct_pset_reference_is_upper_case_identifier() {
    // Duct L1-2 (d = 1) -> Reference IFCIDENTIFIER('DUCT-L1-2').
    let (_, _, doc) = build(&default_opts());
    let duct = doc.named("IFCDUCTSEGMENT", "Duct L1-2");
    let (pset, props) = pset_props(&doc, duct.id);
    assert_eq!(pset.s(2), "Pset_DuctSegmentCommon");
    let r = prop(&props, "Reference");
    assert_eq!(r.arg(2).typed_name(), Some("IFCIDENTIFIER"));
    assert_eq!(r.arg(2).string(), Some("DUCT-L1-2"));
}

#[test]
fn walls_columns_and_ducts_each_have_exactly_one_property_relation() {
    let o = opts(2, 2, 2, 2, true, true);
    let (_, _, doc) = build(&o);
    for e in doc
        .data
        .iter()
        .filter(|e| ["IFCWALL", "IFCCOLUMN", "IFCDUCTSEGMENT"].contains(&e.ty.as_str()))
    {
        let n = doc
            .of("IFCRELDEFINESBYPROPERTIES")
            .iter()
            .filter(|r| r.refs_at(4).contains(&e.id))
            .count();
        assert_eq!(n, 1, "#{} {} property relations", e.id, e.ty);
    }
}

#[test]
fn property_relation_count_is_walls_columns_and_ducts() {
    let o = opts(2, 3, 2, 3, true, true);
    let (_, s, doc) = build(&o);
    assert_eq!(
        doc.of("IFCRELDEFINESBYPROPERTIES").len(),
        s.walls + s.columns + s.ducts
    );
}

// ---------------------------------------------------------------------------
// Relationships and references
// ---------------------------------------------------------------------------

#[test]
fn containment_one_relation_per_storey_lists_its_elements() {
    // Per storey: columns (bx+1)(by+1) + beams + slab 1 + walls 4 + door 1 + ducts.
    let o = default_opts();
    let (_, _, doc) = build(&o);
    let per_storey = (5 * 4) + 31 + 1 + 4 + 1 + 2;
    for k in 0..o.storeys {
        let st = doc.named("IFCBUILDINGSTOREY", &format!("Level {}", k + 1));
        let rels: Vec<&Ent> = doc
            .of("IFCRELCONTAINEDINSPATIALSTRUCTURE")
            .into_iter()
            .filter(|r| r.r(5) == st.id)
            .collect();
        assert_eq!(rels.len(), 1, "one containment relation for storey {k}");
        assert_eq!(rels[0].refs_at(4).len(), per_storey);
    }
}

#[test]
fn containment_lists_every_non_opening_element_exactly_once() {
    let o = opts(2, 2, 3, 3, true, true);
    let (_, _, doc) = build(&o);
    let mut listed: Vec<u64> = doc
        .of("IFCRELCONTAINEDINSPATIALSTRUCTURE")
        .iter()
        .flat_map(|r| r.refs_at(4))
        .collect();
    listed.sort_unstable();
    let before = listed.len();
    listed.dedup();
    assert_eq!(before, listed.len(), "an element is listed twice");
    let mut expected: Vec<u64> = elements(&doc)
        .into_iter()
        .filter(|e| e.ty != "IFCOPENINGELEMENT")
        .map(|e| e.id)
        .collect();
    expected.sort_unstable();
    assert_eq!(listed, expected);
}

#[test]
fn containment_excludes_opening_elements() {
    let (_, _, doc) = build(&default_opts());
    let openings: HashSet<u64> = doc.of("IFCOPENINGELEMENT").iter().map(|e| e.id).collect();
    assert_eq!(openings.len(), 3);
    for rel in doc.of("IFCRELCONTAINEDINSPATIALSTRUCTURE") {
        for id in rel.refs_at(4) {
            assert!(
                !openings.contains(&id),
                "opening #{id} must not be contained in a storey"
            );
        }
    }
}

#[test]
fn every_element_reaches_its_storey_through_containment() {
    // Slabs extend 0.25 m below their storey elevation; everything else lies above it.
    let o = opts(2, 2, 2, 2, true, true);
    let s = unit_scale(&o);
    let (_, _, doc) = build(&o);
    for e in elements(&doc)
        .into_iter()
        .filter(|e| e.ty != "IFCOPENINGELEMENT")
    {
        let st = storey_of(&doc, e.id);
        assert_eq!(st.ty, "IFCBUILDINGSTOREY");
        let z_min = box_m(&doc, e, &o).0[2];
        let base = doc.local(st.r(5)).o[2] / s;
        assert!(z_min >= base - 0.25 - 1e-9, "#{} below its storey", e.id);
    }
}

#[test]
fn all_columns_match_the_grid_expectation() {
    let o = opts(3, 3, 2, 0, true, true);
    let (_, _, doc) = build(&o);
    for k in 0..o.storeys {
        for i in 0..=o.bays_x {
            for j in 0..=o.bays_y {
                let name = format!("C-L{}-{}-{}", k + 1, i, j);
                assert_box(
                    named_m(&doc, "IFCCOLUMN", &name, &o),
                    exp_column(&o, k, i, j),
                    &name,
                );
            }
        }
    }
}

#[test]
fn no_dangling_references_in_generated_file() {
    let (_, _, doc) = build(&opts(2, 3, 2, 3, true, true));
    for e in doc.header.iter().chain(doc.data.iter()) {
        let mut refs = Vec::new();
        for a in &e.args {
            a.collect_refs(&mut refs);
        }
        for r in refs {
            assert!(
                doc.index.contains_key(&r),
                "#{} {} refers to missing #{r}",
                e.id,
                e.ty
            );
        }
    }
}

#[test]
fn owner_history_is_null_on_every_rooted_entity() {
    let (_, _, doc) = build(&default_opts());
    for e in doc.data.iter().filter(|e| ROOTED.contains(&e.ty.as_str())) {
        assert!(
            e.arg(1).is_null(),
            "#{} {} OwnerHistory must be $",
            e.id,
            e.ty
        );
    }
}

// ---------------------------------------------------------------------------
// GlobalIds
// ---------------------------------------------------------------------------

#[test]
fn global_ids_match_seed_formula_default_seed() {
    check_global_ids(&default_opts());
}

#[test]
fn global_ids_match_seed_formula_for_seed_seven() {
    let mut o = opts(2, 2, 2, 2, true, true);
    o.seed = 7;
    check_global_ids(&o);
}

#[test]
fn global_ids_are_unique_across_the_file() {
    let (_, _, doc) = build(&opts(3, 4, 3, 2, true, true));
    let ids: HashSet<String> = doc
        .data
        .iter()
        .filter(|e| ROOTED.contains(&e.ty.as_str()))
        .map(|e| e.s(0).to_string())
        .collect();
    let total = doc
        .data
        .iter()
        .filter(|e| ROOTED.contains(&e.ty.as_str()))
        .count();
    assert_eq!(ids.len(), total);
}

#[test]
fn global_ids_are_22_characters_from_ifc_alphabet() {
    let (_, _, doc) = build(&default_opts());
    for e in doc.data.iter().filter(|e| ROOTED.contains(&e.ty.as_str())) {
        let g = e.s(0);
        assert_eq!(g.chars().count(), 22, "GlobalId {g:?}");
        assert!(
            g.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$'),
            "GlobalId {g:?} has characters outside the IFC alphabet"
        );
    }
}

#[test]
fn different_seeds_give_different_global_ids_for_the_same_entity() {
    let (_, _, a) = build(&default_opts());
    let mut o = default_opts();
    o.seed = 2;
    let (_, _, b) = build(&o);
    let wa = a.named("IFCWALL", "W-L1-S");
    let wb = b.named("IFCWALL", "W-L1-S");
    assert_eq!(wa.id, wb.id, "same structure gives the same entity ids");
    assert_ne!(wa.s(0), wb.s(0));
}

#[test]
fn seed_zero_uses_entity_id_as_the_global_id_seed() {
    let mut o = opts(1, 1, 1, 0, true, true);
    o.seed = 0;
    let (_, _, doc) = build(&o);
    for e in doc.data.iter().filter(|e| ROOTED.contains(&e.ty.as_str())) {
        assert_eq!(e.s(0), plumb_ifc::new_global_id(e.id).as_str(), "#{}", e.id);
    }
}

// ---------------------------------------------------------------------------
// Determinism
// ---------------------------------------------------------------------------

#[test]
fn same_options_give_identical_text_and_summary() {
    let o = opts(3, 4, 3, 2, true, true);
    let (a, sa) = generate(&o);
    let (b, sb) = generate(&o);
    assert_eq!(a, b);
    assert_eq!(sa, sb);
}

#[test]
fn different_seed_changes_text_but_not_counts() {
    let o = opts(2, 3, 2, 2, true, true);
    let mut p = o.clone();
    p.seed = 99;
    let (ta, sa) = generate(&o);
    let (tb, sb) = generate(&p);
    assert_ne!(ta, tb);
    assert_eq!(sa, sb);
}

#[test]
fn default_generation_is_deterministic_across_calls() {
    let (a, _) = generate(&GenOptions::default());
    let (b, _) = generate(&GenOptions::default());
    assert_eq!(a, b);
}

// ---------------------------------------------------------------------------
// Larger model
// ---------------------------------------------------------------------------

#[test]
fn moderate_model_counts_and_clashes() {
    // 4 storeys, 5 x 5 bays, 4 ducts: columns 4*36 = 144; beams 4*(5*6 + 5*6) = 240;
    // clashes 4 * 2 * 4 = 32.
    let (_, s, doc) = build(&opts(4, 5, 5, 4, true, true));
    assert_eq!(counts_of(&s), [4, 144, 240, 4, 16, 4, 16, 32]);
    assert_eq!(file_counts(&doc)[..7], counts_of(&s)[..7]);
}
