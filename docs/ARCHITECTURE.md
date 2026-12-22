# plumb: architecture and API contract (v0.5.0)

plumb is a Rust toolkit for Revit building models. It opens Revit files (`.rvt` projects, `.rfa` families, `.rte` and `.rft` templates) directly, without Revit, through the clean-room Apache-2.0 reader rvt-rs, and it opens IFC (STEP Part 21) files too. It builds triangle geometry, runs clash and clearance checks, renders PNG views, edits models with undo, writes IFC, and runs an MCP server with 5 tools so Claude can open, inspect and edit a model.

A Revit file is read into an IFC4 model in memory (see plumb-rvt), and every other crate works on that model. plumb never writes Revit files: edits are saved as IFC. How much of a Revit file is read (elements, geometry, properties) is up to rvt-rs and depends on the file's Revit release.

This document is the contract every crate is built against. Public items must match it exactly: names, signatures, derives and semantics. Anything not specified is an implementation detail.

## Rules for every crate

- Rust 2021. Put `#![forbid(unsafe_code)]` at the top of every `lib.rs`/`main.rs`.
- Library code must not panic on malformed input; return errors. Use `unwrap`/`expect` only where an invariant makes failure impossible.
- Do not add dependencies or edit any `Cargo.toml` or `Cargo.lock`. The skeleton declares every dependency a crate may use.
- Geometry outputs are in metres. IFC files may use millimetres or feet; `plumb_ifc::length_unit_scale` gives metres per model unit.
- Deterministic: the same input gives the same output (ordering, ids, GUIDs, pixels), whatever the thread count.
- `crates/<name>/tests/spec.rs` is reserved for the independent acceptance suite. Implementers put their own tests in `src/` (`#[cfg(test)]`) or in `tests/impl_*.rs`.
- `cargo build` must produce no warnings for the crate. Stub crates carry `#![allow(unused_variables, dead_code)]`; remove it when the crate is implemented.
- plumb-rvt is the only crate that uses the `rvt` crate (v0.4). `rvt` is pinned to exactly 0.29.0: the STEP text plumb-rvt produces is part of this contract.

## Workspace

```
Cargo.toml              workspace (members = ["crates/*"], resolver = "2")
crates/plumb-math       vectors, 4x4 matrices, AABBs, triangle meshes
crates/plumb-step       STEP Part 21 parser and writer
crates/plumb-ifc        IFC semantics: element index, spatial tree, properties, search, units, GUIDs
crates/plumb-geom       IFC geometry -> world-space triangle meshes in metres
crates/plumb-clash      hard-clash and clearance engine on meshes
crates/plumb-render     software rasterizer -> RGB image -> PNG
crates/plumb-edit       edit operations, atomic transactions, undo/redo
crates/plumb-mcp        MCP (Model Context Protocol) stdio JSON-RPC server and tool-handler trait
crates/plumb-gen        synthetic IFC4 building generator for tests and benchmarks
crates/plumb-rvt        Revit files -> IFC4 STEP text in memory, through rvt-rs (v0.4)
crates/plumb-core       Session tying everything together, and the MCP tool handler
crates/plumb-cli        the `plumb` binary
fixtures/               small test files with documented expected facts (fixtures/rvt: a synthetic Revit file and its IFC)
docs/                   this document
.cargo/config.toml      on Windows, links the C runtime into `plumb.exe` (v0.5.0)
tools/                  third_party_notices.py, which writes THIRD-PARTY-NOTICES.md for the crates that `cargo tree` says are linked, and ifc_schema.py, which writes the type tables of plumb-ifc (v0.5.0)
bench/                  compare_ifcopenshell.py, which times plumb and IfcOpenShell on the same files (v0.5.0)
.github/workflows/      ci.yml (Linux, Windows, macOS) and release.yml (after ci.yml, binaries for a v* tag that matches the version, in a draft release) (v0.5.0)
```

| Crate | Dependencies (exact list) |
|---|---|
| plumb-math | serde (derive) |
| plumb-step | thiserror, rustc-hash, memchr, rayon |
| plumb-ifc | plumb-step, rustc-hash, serde (derive) |
| plumb-geom | plumb-step, plumb-math, thiserror, rayon, rustc-hash |
| plumb-clash | plumb-math, rayon, rustc-hash, serde (derive) |
| plumb-render | plumb-math, png |
| plumb-edit | plumb-step, plumb-ifc, plumb-geom (v0.5.0), rustc-hash, serde (derive), thiserror; dev: serde_json |
| plumb-mcp | serde (derive), serde_json |
| plumb-gen | plumb-ifc |
| plumb-rvt | rvt, crc32fast (v0.5.0), serde (derive), thiserror |
| plumb-core | every plumb crate above, serde (derive), serde_json, rustc-hash, thiserror, anyhow, base64; on Unix only (`[target.'cfg(unix)'.dependencies]`), libc (v0.4.2, for `O_NONBLOCK`, `O_NOFOLLOW` and `O_NOCTTY` in `check_write_target`) |
| plumb-cli | plumb-core, plumb-gen, plumb-mcp, plumb-ifc, plumb-rvt, clap (derive), serde_json, anyhow |

Versions, declared once in `[workspace.dependencies]`: serde 1 (features derive), serde_json 1, thiserror 2, rustc-hash 2, memchr 2, rayon 1, png 0.17, base64 0.22, anyhow 1, clap 4 (features derive), rvt =0.29.0 (exact, default features), crc32fast 1 (v0.5.0; the version already in `Cargo.lock`), libc 0.2 (v0.4.2; the version already in `Cargo.lock`). `[workspace.package]`: version 0.5.0, edition 2021.

`plumb-gen` uses only `plumb_ifc::new_global_id` from plumb-ifc. `plumb-edit` uses the three GUID functions and, since v0.5.0, what the type tables say of a type (`starts_with_text`, `is_product_type`, `type_matches`, `canonical_type_name`), but not the index. From plumb-geom it takes `placement_transform`, which turns the direction of a move into the axes of another placement (v0.5.0).

---

## plumb-math (fully implemented in the skeleton)

```rust
pub type Vec3 = [f64; 3];

pub fn add(a: Vec3, b: Vec3) -> Vec3;
pub fn sub(a: Vec3, b: Vec3) -> Vec3;
pub fn scale(a: Vec3, s: f64) -> Vec3;
pub fn dot(a: Vec3, b: Vec3) -> f64;
pub fn cross(a: Vec3, b: Vec3) -> Vec3;
pub fn length(a: Vec3) -> f64;                // (v0.4.2) NaN if a component is NaN; else +inf if a component is infinite; else sqrt(dot(a, a)) when dot(a, a) is finite and >= 1e-290 (bit for bit as in v0.4.1); else m * sqrt(sum over i of (a_i / m)^2) with m = max_i |a_i|, and 0 when m = 0
pub fn distance(a: Vec3, b: Vec3) -> f64;
pub fn normalize(a: Vec3) -> Vec3;           // [0,0,0] if length(a) < 1e-15; (v0.4.2) NaN in all three components if a component is not finite; else a_i * (1 / length(a)) when dot(a, a) is finite and >= 1e-290 (as in v0.4.1); else (a_i / m) / length(a / m) with m = max_i |a_i|
pub fn lerp(a: Vec3, b: Vec3, t: f64) -> Vec3;

/// Row-major 4x4 matrix, m.0[row][col]. Points are column vectors: p' = M * [x, y, z, 1]^T.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mat4(pub [[f64; 4]; 4]);
impl Default for Mat4 { /* identity */ }
impl Mat4 {
    pub fn identity() -> Mat4;
    pub fn translation(t: Vec3) -> Mat4;
    pub fn scaling(s: Vec3) -> Mat4;
    /// Columns 0, 1, 2 are the x, y, z axes; column 3 is the origin.
    pub fn from_axes(origin: Vec3, x: Vec3, y: Vec3, z: Vec3) -> Mat4;
    pub fn mul(&self, rhs: &Mat4) -> Mat4;             // self * rhs
    pub fn transform_point(&self, p: Vec3) -> Vec3;
    pub fn transform_vector(&self, v: Vec3) -> Vec3;   // ignores translation
    pub fn determinant(&self) -> f64;
    pub fn inverse(&self) -> Option<Mat4>;             // None if |det| < 1e-12
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Aabb { pub min: Vec3, pub max: Vec3 }
impl Aabb {
    pub fn empty() -> Aabb;                            // min = +inf, max = -inf
    pub fn from_points(points: &[Vec3]) -> Aabb;       // empty() for no points
    pub fn is_empty(&self) -> bool;                    // any min[i] > max[i]
    pub fn expand(&mut self, p: Vec3);
    pub fn union(&self, other: &Aabb) -> Aabb;
    pub fn intersects(&self, other: &Aabb) -> bool;    // closed boxes, touching counts; false if either is empty
    pub fn intersection(&self, other: &Aabb) -> Aabb;  // componentwise max of mins / min of maxes; may be empty
    pub fn inflate(&self, d: f64) -> Aabb;             // empty stays empty
    pub fn center(&self) -> Vec3;
    pub fn size(&self) -> Vec3;                        // [0,0,0] for empty
    pub fn contains_point(&self, p: Vec3) -> bool;     // closed
    pub fn distance(&self, other: &Aabb) -> f64;       // 0 if intersecting, Euclidean gap otherwise, +inf if either is empty
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh { pub positions: Vec<Vec3>, pub triangles: Vec<[u32; 3]> }
impl Mesh {
    pub fn new() -> Mesh;
    pub fn is_empty(&self) -> bool;                    // no triangles
    pub fn aabb(&self) -> Aabb;                        // over all positions
    pub fn append(&mut self, other: &Mesh);            // re-bases other's indices
    /// Transforms positions. If m.determinant() < 0 it also reverses each triangle's
    /// winding, so outward orientation is preserved under mirroring.
    pub fn transform(&mut self, m: &Mat4);
    pub fn transformed(&self, m: &Mat4) -> Mesh;
    pub fn triangle(&self, i: usize) -> [Vec3; 3];
    pub fn signed_volume(&self) -> f64;                // sum over triangles of dot(a, cross(b, c)) / 6; (v0.4.2) taken about the origin, so it loses precision far from the origin; plumb-geom does not use it to decide orientation (see below)
    pub fn volume(&self) -> f64;                       // |signed_volume|
    pub fn surface_area(&self) -> f64;
    /// 8 vertices, 12 triangles, outward-oriented (counter-clockwise seen from outside).
    pub fn box_mesh(b: &Aabb) -> Mesh;
}
```

Orientation convention used across plumb: a closed mesh is **outward-oriented** when every triangle is counter-clockwise seen from outside, which makes `signed_volume() > 0`.

Wherever plumb-geom decides which way a closed mesh faces in order to make it outward-oriented, it takes the signed volume about one of that mesh's own vertices `p`, the sum of `dot(a - p, cross(b - p, c - p)) / 6` over its triangles, not about the origin (v0.4.1). For a closed mesh the two are equal in exact arithmetic, but the origin-based sum cancels badly far from the origin, so a small mesh far from the origin could be turned inside-out; the decision about a vertex of the mesh does not depend on where the mesh lies.

---

## plumb-step: STEP Part 21 (ISO 10303-21) parser and writer

```rust
pub type EntityId = u64;
pub const MAX_ENTITY_ID: EntityId = i64::MAX as u64; // largest accepted id (v0.3.3)

#[derive(Debug, Clone)]
pub enum Value {
    Null,                       // $
    Derived,                    // *
    Integer(i64),
    Real(f64),
    String(String),             // decoded text
    Enum(String),               // .ELEMENT. -> "ELEMENT" (uppercase, no dots); booleans are Enum("T") / Enum("F")
    Ref(EntityId),              // #12
    Binary(String),             // "0FF" -> "0FF" (the text between the double quotes)
    List(Vec<Value>),
    Typed(String, Box<Value>),  // IFCLABEL('x') -> Typed("IFCLABEL", String("x")); name uppercase
    Table(Box<NumberTable>),    // (v0.5.0) a long list of equally long rows of numbers, stored compactly
}
impl PartialEq for Value { /* by content; a Table equals the List of its rows (v0.5.0) */ }
impl Value {
    pub fn as_ref_id(&self) -> Option<EntityId>;   // Ref
    pub fn as_f64(&self) -> Option<f64>;           // Real, or Integer as f64; looks through Typed
    pub fn as_i64(&self) -> Option<i64>;           // Integer; looks through Typed
    pub fn as_str(&self) -> Option<&str>;          // String; looks through Typed
    pub fn as_enum(&self) -> Option<&str>;         // Enum; looks through Typed
    pub fn as_bool(&self) -> Option<bool>;         // Enum "T" -> true, "F" -> false; looks through Typed
    pub fn as_list(&self) -> Option<&[Value]>;     // List (does not look through Typed; None for a Table)
    pub fn as_table(&self) -> Option<&NumberTable>; // Table (does not look through Typed) (v0.5.0)
    pub fn items(&self) -> Option<Cow<'_, [Value]>>; // List, or the rows of a Table each as a List (does not look through Typed) (v0.5.0)
    pub fn is_null(&self) -> bool;                 // Null or Derived
}

pub const MIN_TABLE_ROWS: usize = 16;              // fewest rows the parser stores as a Table (v0.5.0)

#[derive(Debug, Clone, PartialEq)]
pub struct NumberTable { /* private */ }           // (v0.5.0)
impl NumberTable {
    pub fn from_rows(rows: &[Value]) -> Option<NumberTable>;
    pub fn len(&self) -> usize;                    // number of rows, at least 1
    pub fn is_empty(&self) -> bool;                // always false
    pub fn width(&self) -> usize;                  // numbers in each row, at least 1
    pub fn reals(&self) -> Option<&[f64]>;         // every number, row by row, if they are Real
    pub fn integers(&self) -> Option<&[i32]>;      // every number, row by row, if they are Integer
    pub fn to_rows(&self) -> Vec<Value>;           // the rows, each a List
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub id: EntityId,                              // 0 for header entities
    pub type_name: String,                         // uppercase, e.g. "IFCWALL"
    pub args: Vec<Value>,
    pub extra_parts: Vec<(String, Vec<Value>)>,    // complex instances only: the parts after the first
}
impl Entity {
    pub fn new(id: EntityId, type_name: &str, args: Vec<Value>) -> Entity; // uppercases type_name; extra_parts empty
    pub fn arg(&self, i: usize) -> Option<&Value>;
    pub fn ref_at(&self, i: usize) -> Option<EntityId>;
    pub fn f64_at(&self, i: usize) -> Option<f64>;
    pub fn str_at(&self, i: usize) -> Option<&str>;
    pub fn list_at(&self, i: usize) -> Option<&[Value]>;
    pub fn is(&self, type_name: &str) -> bool;     // ASCII case-insensitive equality with self.type_name
    pub fn refs(&self) -> Vec<EntityId>;           // every Ref in args then extra_parts, depth-first, in order, duplicates kept
}

#[derive(Debug, thiserror::Error)]
pub enum StepError {
    #[error("line {line}: {msg}")]
    Parse { line: usize, msg: String },
    #[error("duplicate entity id #{0}")]
    DuplicateId(EntityId),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Default)]
pub struct StepFile { /* private */ }
impl PartialEq for StepFile { /* equal iff header() equal and iter() yields equal entities in the same order */ }
impl StepFile {
    pub fn new(schema: &str) -> StepFile;
    pub fn parse(input: &[u8]) -> Result<StepFile, StepError>;
    pub fn read(path: impl AsRef<std::path::Path>) -> Result<StepFile, StepError>;
    pub fn header(&self) -> &[Entity];
    pub fn schema(&self) -> Option<String>;
    pub fn len(&self) -> usize;                    // number of DATA entities
    pub fn is_empty(&self) -> bool;
    pub fn get(&self, id: EntityId) -> Option<&Entity>;
    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity>;
    pub fn contains(&self, id: EntityId) -> bool;
    pub fn iter(&self) -> impl Iterator<Item = &Entity> + '_;
    pub fn of_type(&self, type_name: &str) -> Vec<&Entity>;
    pub fn max_id(&self) -> EntityId;
    pub fn next_id(&self) -> EntityId;
    pub fn insert(&mut self, entity: Entity) -> Result<(), StepError>;
    pub fn insert_at(&mut self, position: usize, entity: Entity) -> Result<(), StepError>;
    pub fn position(&self, id: EntityId) -> Option<usize>;
    pub fn add(&mut self, type_name: &str, args: Vec<Value>) -> EntityId;
    pub fn remove(&mut self, id: EntityId) -> Option<Entity>;
    pub fn replace(&mut self, entity: Entity) -> Option<Entity>;
    pub fn inverse_refs(&self) -> rustc_hash::FxHashMap<EntityId, Vec<EntityId>>;
    pub fn write_to<W: std::io::Write>(&self, w: &mut W) -> std::io::Result<()>;
    pub fn to_step_string(&self) -> String;
    pub fn write(&self, path: impl AsRef<std::path::Path>) -> std::io::Result<()>;
}
pub fn format_real(x: f64) -> String;
pub fn encode_string(s: &str) -> String;
pub fn decode_string(raw: &str) -> String;
```

### StepFile semantics

- `new(schema)` makes an empty file whose header is exactly three entities, all id 0:
  `FILE_DESCRIPTION((''),'2;1')`, `FILE_NAME('','',(''),(''),'','','')`, `FILE_SCHEMA(('<SCHEMA>'))`, where `<SCHEMA>` is `schema` uppercased.
- `header()` returns the header entities in file order (id 0).
- `schema()` returns the first string inside the first argument (a list) of `FILE_SCHEMA`, uppercased; `None` if there is no `FILE_SCHEMA` or no string.
- `iter()` yields DATA entities in insertion order: file order first, then entities added with `insert`/`add`/`replace` (of a new id) in call order. `remove` takes an entity out of the sequence. `replace` of an existing id keeps its position.
- `of_type(t)` returns entities whose `type_name` equals `t` ASCII-case-insensitively, in `iter()` order.
- `max_id()` is the largest id currently present (0 if none). `next_id()` is 1 + the largest id ever present in this `StepFile`, including removed ones (1 for an empty file). `add` creates `Entity::new(next_id(), type_name, args)` and returns its id. If `next_id()` is beyond `MAX_ENTITY_ID` (only once `MAX_ENTITY_ID` itself has been used), `add` takes the lowest free id instead, so every id it returns is in range and the written file parses again (v0.3.4).
- Entity ids are `1..=MAX_ENTITY_ID` with `pub const MAX_ENTITY_ID: EntityId = i64::MAX as u64` (2^63 - 1; other programs may read less: IfcOpenShell 0.9 takes ids below 2^31) (v0.3.3). The parser rejects a larger id with a `Parse` error ("entity id too large"); `insert` and `insert_at` return `Err(StepError::Parse { line: 0, msg })` for one. So `next_id()` never overflows.
- `insert` returns `Err(StepError::DuplicateId(id))` if the id is present, and `Err(StepError::Parse { line: 0, msg })` for id 0.
- `insert_at(position, entity)` is `insert` (same errors), except that the entity becomes element `min(position, len())` of `iter()`; the entities from that index on move one place later. `position(id)` is the index of `id` in `iter()` order (`None` if absent). Together they let an editor put a removed entity back exactly where it was.
- `get_mut` callers must not change `id`.
- `inverse_refs()` maps each referenced id (present or dangling) to the ids of the entities that reference it, each referencing id listed once, in `iter()` order.
- `read` reads the file into memory and calls `parse`.

### Number tables (v0.5.0)

Tessellated models keep almost all of their data in lists such as `((0.,0.,0.),(1.,0.,0.),...)`: coordinates and triangle indices. As nested `Value`s each row costs about 144 bytes. A `NumberTable` holds the same numbers in one array: 8 bytes per Real, 4 bytes per Integer.

- A list is *tabular* when it has at least one row, every row is a `List` of the same length `w >= 1`, and either every item of every row is a `Real`, or every item of every row is an `Integer` from `i32::MIN` to `i32::MAX`. Mixed kinds, rows of different lengths, empty rows, and rows holding anything else are not tabular.
- The parser stores a tabular list of at least `MIN_TABLE_ROWS` rows as `Table`, wherever it appears in an instance (nested, or inside `Typed`), and every other list as `List`. A row is always a list of numbers, so a row is never itself a table.
- `from_rows(rows)` gives the table of a tabular list with any number of rows, and `None` for a list that is not tabular. A row that is itself a `Table` is not tabular.
- Only the parser makes tables. `insert`, `insert_at`, `add`, `replace` and `get_mut` keep the values they are given.
- A `Table` means exactly what the `List` of its rows (`to_rows()`) means: the two are equal, are written as the same text, hold no references (`refs`, `inverse_refs`), and give the same result in every plumb crate, including the same mesh and the same error with the same text.
- Reading a table never changes an error: a malformed list gives the same `StepError` (text and line) as it would without tables, and the nesting limit is the same.
- Memory: what `parse` keeps for a table is at most 8 bytes per Real or 4 bytes per Integer, plus 200 bytes per table. The array of the table being read grows as it goes, so for a moment it may take three times its final size.

### Parsing rules

- Structure: `ISO-10303-21;` `HEADER;` header entities `ENDSEC;` then one or more `DATA;` ... `ENDSEC;` sections (merged in order), then `END-ISO-10303-21;`. Keywords are case-insensitive. Whitespace (space, tab, CR, LF) and comments `/* ... */` may appear between any two tokens. Text after `END-ISO-10303-21;` is ignored.
- Header entity: `NAME(params);`. Data instance: `#<id>=NAME(params);` or a complex instance `#<id>=(NAME1(params)NAME2(params)...);`. For complex instances `type_name`/`args` hold the first part and `extra_parts` the rest.
- Parameters:
  - `$` -> `Null`; `*` -> `Derived`.
  - Integer `12`, `-3`, `+7` -> `Integer`.
  - Real: digits with a `.` and/or an exponent (`1.`, `-0.5`, `1.E-05`, `2.5e3`, `1E5`) -> `Real`. A leading `.` (`.5`) is accepted.
  - `'...'` -> `String(decode_string(body))`.
  - `.ABC.` -> `Enum("ABC")`, uppercased.
  - `#123` -> `Ref(123)`.
  - `"0FF"` -> `Binary("0FF")`.
  - `( ... )` -> `List` (may be empty or nested), or `Table` for a long list of rows of numbers (v0.5.0, see Number tables).
  - `NAME( param )` -> `Typed("NAME", Box(param))`.
- `decode_string(raw)` decodes the body of a string literal (without the surrounding quotes):
  - `''` -> `'`; `\\` -> `\`;
  - `\X2\` followed by groups of 4 hex digits (UTF-16 code units, surrogate pairs combined) up to `\X0\`;
  - `\X4\` followed by groups of 8 hex digits (Unicode code points) up to `\X0\`;
  - `\X\HH` -> the character U+00HH;
  - `\S\c` -> the character with code (c as u8 + 128) in ISO-8859-1;
  - `\P<letter>\` code-page switches are removed;
  - any other backslash sequence is kept literally. Invalid hex is kept literally.
  - Bytes 0x80 and above inside a string literal (files written without `\X2\` escapes) are decoded as UTF-8 where they form valid UTF-8, and each remaining byte as the ISO-8859-1 character with that code. This is never an error.
- Errors: unterminated string, missing `;`, an unexpected token, an id that is not a positive integer, a missing `DATA;` section -> `StepError::Parse` with the 1-based line number where the offending instance starts. A repeated id -> `StepError::DuplicateId`.
- Must handle CRLF, very long lines and files over 100 MB in a single pass over the bytes (no regex). Target: at least 50 MB/s in a release build.

### Writing rules

```
ISO-10303-21;
HEADER;
FILE_DESCRIPTION((''),'2;1');
...
ENDSEC;
DATA;
#1=IFCPERSON($,$,'Doe',$,$,$,$,$);
#2=(A(1)B(2));
ENDSEC;
END-ISO-10303-21;
```

- Every line ends with `\n`. One instance per line in `iter()` order. Arguments are comma-separated with no spaces.
- `Null` -> `$`, `Derived` -> `*`, `Integer` -> decimal, `Real` -> `format_real`, `String` -> `encode_string`, `Enum` -> `.X.`, `Ref` -> `#n`, `Binary` -> `"..."`, `List` -> `(a,b)`, `Typed` -> `NAME(v)`, `Table` -> as the `List` of its rows (v0.5.0).
- `format_real(x)`: let `s = format!("{:?}", x)` (Rust Debug formatting, which round-trips exactly).
  - If `s` contains `e`: split it into mantissa and exponent at the `e`. Add a `.` to the mantissa if it has none. The result is `mantissa + "E" + exponent`: `1e-5` -> `1.E-5`, `1e21` -> `1.E21`, `1.5e-7` -> `1.5E-7`.
  - Otherwise, if `s` ends with `.0`, drop the final `0`: `1.0` -> `1.`, `0.0` -> `0.`, `-0.0` -> `-0.`, `123456789.0` -> `123456789.`. Any other `s` is kept: `0.1`, `-2.5`.
  - NaN and infinities are written as `0.`.
  - Guarantee: parsing `format_real(x)` gives back exactly `x` for every finite `x`.
- `encode_string(s)` returns the full literal including the quotes: `'` becomes `''`, `\` becomes `\\`, ASCII 0x20..=0x7E is copied, and every maximal run of other characters up to U+FFFF becomes `\X2\` + 4 uppercase hex digits each + `\X0\`. Example: `Gr\u{f6}\u{df}e` -> `'Gr\X2\00F600DF\X0\e'`. (v0.5.0) Every maximal run of characters above U+FFFF becomes `\X4\` + 8 uppercase hex digits each + `\X0\`, as ISO 10303-21 asks: `a\u{1f600}` -> `'a\X4\0001F600\X0\'`, `\u{e9}\u{1f600}` -> `'\X2\00E9\X0\\X4\0001F600\X0\'`. Until v0.4.3 they were written as UTF-16 surrogate pairs in `\X2\`, which other readers drop; the parser still reads those.
- Round trip: `StepFile::parse(f.to_step_string().as_bytes())` equals `f`.

### Acceptance checklist (plumb-step)

Every `Value` variant parsed and written; nested and empty lists; typed parameters including nested typed values; complex instances; comments and whitespace everywhere; CRLF; header entities and `schema()`; every string escape listed; errors and line numbers (unterminated string, duplicate id, missing semicolon); the `format_real` examples and random round trips; `encode_string`/`decode_string` inverse on Unicode; `insert`/`insert_at`/`position`/`add`/`remove`/`replace`/`next_id` (never reuses an id, even after removing the largest); `of_type` case-insensitivity; `inverse_refs`; `get_mut`; iteration order; write -> parse round trip of a realistic IFC snippet; `Value` accessors including looking through `Typed`.

Number tables (v0.5.0): which lists become tables and which do not (15 rows, mixed kinds, uneven rows, empty rows, integers beyond i32); comments and whitespace inside a table; equality with the list form both ways; the same written text; the same errors and lines; tables inside `Typed` and complex instances; edits and undo of an entity that holds a table; memory kept per number.

---

## plumb-ifc: IFC semantics

```rust
use plumb_step::{EntityId, StepFile};

pub fn canonical_type_name(type_name: &str) -> String;
pub fn known_type_name(type_name: &str) -> Option<&'static str>;   // v0.5.0: the canonical name when the table has it, else None
pub fn is_product_type(type_name: &str) -> bool;
pub fn starts_with_text(type_name: &str) -> bool;                   // v0.5.0: no GlobalId, but a text comes first
pub fn is_spatial_type(type_name: &str) -> bool;
pub fn is_opening_type(type_name: &str) -> bool;
pub fn type_matches(query: &str, type_name: &str) -> bool;
pub fn length_unit_scale(file: &StepFile) -> f64;
pub fn plane_angle_unit_scale(file: &StepFile) -> f64;  // v0.3
pub fn new_global_id(seed: u64) -> String;             // skeleton implements
pub fn global_id_to_u128(global_id: &str) -> Option<u128>; // skeleton implements
pub fn u128_to_global_id(v: u128) -> String;           // skeleton implements

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ElementInfo {
    pub id: EntityId,
    pub global_id: String,
    pub ifc_type: String,              // canonical, e.g. "IfcWallStandardCase"
    pub name: Option<String>,
    pub object_type: Option<String>,
    pub tag: Option<String>,
    pub container: Option<EntityId>,
    pub storey: Option<EntityId>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct StoreyInfo { pub id: EntityId, pub global_id: String, pub name: Option<String>, pub elevation: Option<f64> }

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum PropValue { Bool(bool), Int(i64), Real(f64), Text(String), Null }

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PropertySet { pub id: EntityId, pub name: String, pub properties: Vec<(String, PropValue)>, pub from_type: bool }
// (v0.5.0) `properties` is serialized as an object, {"IsExternal": true, "FireRating": "1 HR"}, in list order; of several
// properties with one name, only the first. Until v0.4.3 it was a list of pairs, which neither jq nor a reader expects.

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)] // Deserialize by hand since v0.4.3: strict JSON form
pub struct Query {
    #[serde(default)] pub types: Vec<String>,
    #[serde(default)] pub name: Option<String>,
    #[serde(default)] pub global_ids: Vec<String>,
    #[serde(default)] pub storey: Option<String>,
    #[serde(default)] pub description: Option<String>,   // v0.5.0
    #[serde(default)] pub property: Option<PropertyFilter>,
    #[serde(default)] pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)] // Deserialize by hand since v0.4.3: strict JSON form
pub struct PropertyFilter {
    #[serde(default)] pub pset: Option<String>,
    pub name: String,
    #[serde(default)] pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Material { pub name: String, pub thickness: Option<f64> }   // v0.5.0; thickness of a layer in model units, not serialized when None

#[derive(Debug, Clone)]
pub struct IfcIndex { /* private */ }
impl IfcIndex {
    pub fn build(file: &StepFile) -> IfcIndex;
    pub fn schema(&self) -> &str;                       // file.schema(), or "" if missing
    pub fn length_scale(&self) -> f64;                  // length_unit_scale(file)
    pub fn angle_scale(&self) -> f64;                   // plane_angle_unit_scale(file) (v0.3)
    pub fn elements(&self) -> &[ElementInfo];
    pub fn spatial(&self) -> &[ElementInfo];
    pub fn storeys(&self) -> Vec<StoreyInfo>;
    pub fn element(&self, id: EntityId) -> Option<&ElementInfo>;            // elements or spatial
    pub fn by_global_id(&self, global_id: &str) -> Option<&ElementInfo>;    // elements or spatial
    pub fn property_sets(&self, file: &StepFile, id: EntityId) -> Vec<PropertySet>;
    pub fn search(&self, file: &StepFile, query: &Query) -> Vec<&ElementInfo>;
    pub fn fills_pairs(&self) -> &[(EntityId, EntityId)];
    pub fn filled_openings(&self) -> &[EntityId];                                    // v0.5.0: the opening of each of these pairs
    pub fn counts_by_type(&self) -> Vec<(String, usize)>;
    pub fn is_box_shape(&self, id: EntityId) -> bool;   // see "Box shapes" (v0.5.0)
    pub fn box_shapes(&self) -> usize;                  // how many of elements() are box shapes (v0.5.0)
    pub fn is_scenery(&self, file: &StepFile, id: EntityId) -> bool;   // see "Box shapes" (v0.5.0)
    pub fn by_element_id(&self, element_id: i64) -> Option<EntityId>; // first of elements(), then spatial(), whose RvtElementRecordGeometry ElementId is element_id (v0.5.0)
    pub fn project_name<'f>(&self, file: &'f StepFile) -> Option<&'f str>;                  // v0.5.0
    pub fn parts(&self, id: EntityId) -> &[EntityId];                                       // v0.5.0
    pub fn host(&self, id: EntityId) -> Option<EntityId>;                                   // v0.5.0
    pub fn openings(&self, id: EntityId) -> Vec<EntityId>;                                  // v0.5.0
    pub fn whole(&self, id: EntityId) -> Option<EntityId>;                                  // v0.5.0
    pub fn overall_size(&self, file: &StepFile, id: EntityId) -> Option<(f64, f64)>;        // v0.5.0: (width, height), model units
    pub fn materials(&self, file: &StepFile, id: EntityId) -> Vec<Material>;                // v0.5.0
    pub fn level(&self, id: EntityId) -> Option<&str>;                                      // v0.5.0
    pub fn storey_name(&self, info: &ElementInfo) -> Option<&str>;                          // v0.5.0
    pub fn joined_pairs(&self) -> &[(EntityId, EntityId)];                                  // v0.5.0
}
```

All type-name arguments are ASCII case-insensitive.

### Attribute positions (0-based)

IfcRoot: 0 GlobalId, 1 OwnerHistory, 2 Name, 3 Description. IfcObject: 4 ObjectType. IfcProduct: 5 ObjectPlacement, 6 Representation. IfcElement: 7 Tag. IfcSpatialStructureElement: 7 LongName, 8 CompositionType. IfcBuildingStorey: 9 Elevation. These positions are the same in IFC2X3 and IFC4.

### Type tables

(v0.5.0) The table `schema::PRODUCTS` has every type that is derived from IfcProduct in IFC4 or IFC4X3 ADD2, and those of IFC2X3 that these dropped (IFCELECTRICDISTRIBUTIONPOINT and the like), 234 in all, each with the types it is derived from directly: those of IFC4 and those of IFC4X3 where they differ. IFCBUILTELEMENT, the new name of IFCBUILDINGELEMENT, counts as derived from it. IFC2X3 derives six types from another type than the later versions do (there a reinforcing bar is a building element); those are in `schema::OLD_PARENTS`. `schema::TEXT_FIRST` has the types without a GlobalId whose first argument is a text, sorted. `tools/ifc_schema.py` makes the three tables from IfcOpenShell's schemas. Until v0.4.3 the tables had 114 of these types, so an IFCJUNCTIONBOX or an IFCDISTRIBUTIONCHAMBERELEMENT in a file was not an element, had no shape and was in no clash.

- `is_spatial_type`: IFCSPATIALELEMENT, IFCSPATIALSTRUCTUREELEMENT and every type derived from them, such as IFCSITE, IFCBUILDING, IFCBUILDINGSTOREY, IFCSPACE, IFCSPATIALZONE, IFCBRIDGE, IFCROADPART.
- `is_opening_type`: IFCFEATUREELEMENTSUBTRACTION and every type derived from it, such as IFCOPENINGELEMENT, IFCOPENINGSTANDARDCASE, IFCVOIDINGFEATURE, IFCEARTHWORKSCUT.
- `is_product_type`: true for every type of the table but IFCPORT and IFCDISTRIBUTIONPORT; so also for IFCANNOTATION, IFCGRID, IFCPROXY and the types of structural analysis, which usually have no shape.
  It is false for non-products, including IFCPROJECT, IFCPROPERTYSET, IFCRELAGGREGATES, IFCCARTESIANPOINT, IFCWALLTYPE, IFCOWNERHISTORY, IFCEXTRUDEDAREASOLID.
- `canonical_type_name`: a table covering at least every name above plus IFCPROJECT -> `IfcProject`, using IFC's CamelCase (`IFCWALLSTANDARDCASE` -> `IfcWallStandardCase`, `IFCBUILDINGELEMENTPROXY` -> `IfcBuildingElementProxy`, `IFCDUCTSEGMENT` -> `IfcDuctSegment`, `IFCCABLECARRIERSEGMENT` -> `IfcCableCarrierSegment`, `IFCAIRTERMINALBOX` -> `IfcAirTerminalBox`, `IFCBUILDINGSTOREY` -> `IfcBuildingStorey`). Unknown names that start with `IFC` -> `"Ifc"` + the next character uppercase + the rest lowercase (`IFCFOOBAR` -> `IfcFoobar`). Other unknown names -> first character uppercase, rest lowercase.
- `type_matches(query, type_name)`: true if they are equal, or
  - `type_name` is derived from `query` by the table, directly or not (v0.5.0): so IFCWALL means IFCWALLSTANDARDCASE too, IFCFLOWTERMINAL means IFCSANITARYTERMINAL and IFCSPACEHEATER, IFCDISTRIBUTIONELEMENT everything in a pipe, duct or cable system, IFCELEMENT every element but not IFCANNOTATION, IFCGRID and IFCPROXY; or
  - `query` is IFCPRODUCT, IFCOBJECT, IFCOBJECTDEFINITION or IFCROOT (the last three since v0.5.0), which people use for "everything", and `is_product_type(type_name)`; or
  - `query` is IFCSPATIALELEMENT, and `is_spatial_type(type_name)`. (IFCSPATIALSTRUCTUREELEMENT goes by the table since v0.5.0, so it does not find an IFCSPATIALZONE.)

  `search` goes by the table of IFC2X3 in a file whose schema name starts with `IFC2X`, so IFCBUILDINGELEMENT finds the reinforcing bars there, and by that of IFC4 and IFC4X3 in every other file. The function `type_matches` has no file, and goes by the latter.

### Units

`length_unit_scale(file)` returns metres per model length unit:
1. Use the IFCUNITASSIGNMENT referenced by the first IFCPROJECT's argument 8 (UnitsInContext); otherwise the first IFCUNITASSIGNMENT in the file; otherwise return 1.0.
2. Take the first unit in its list (argument 0) whose UnitType is `LENGTHUNIT`:
   - IFCSIUNIT (0 Dimensions, 1 UnitType, 2 Prefix, 3 Name): Name must be `METRE` (otherwise 1.0). Prefix `$` -> 1.0; EXA 1e18, PETA 1e15, TERA 1e12, GIGA 1e9, MEGA 1e6, KILO 1e3, HECTO 1e2, DECA 1e1, DECI 1e-1, CENTI 1e-2, MILLI 1e-3, MICRO 1e-6, NANO 1e-9, PICO 1e-12, FEMTO 1e-15, ATTO 1e-18.
   - IFCCONVERSIONBASEDUNIT (0 Dimensions, 1 UnitType, 2 Name, 3 ConversionFactor): ConversionFactor is an IFCMEASUREWITHUNIT (0 ValueComponent, 1 UnitComponent). Result = ValueComponent as f64 x the scale of UnitComponent, evaluated by these same rules (recursion depth at most 8). A foot is `IFCMEASUREWITHUNIT(IFCLENGTHMEASURE(0.3048),#si_metre)` -> 0.3048.
3. If nothing applies, 1.0.

`plane_angle_unit_scale(file)` (v0.3) returns radians per model plane-angle unit by the same rules, with UnitType `PLANEANGLEUNIT` in step 2: an IFCSIUNIT must be named `RADIAN` (otherwise 1.0; prefixes as above), and an IFCCONVERSIONBASEDUNIT is evaluated as above. Revit and ArchiCAD declare degrees: `IFCCONVERSIONBASEDUNIT(#dims,.PLANEANGLEUNIT.,'DEGREE',#m)` with `#m=IFCMEASUREWITHUNIT(IFCPLANEANGLEMEASURE(0.0174532925199433),#si_radian)` gives 0.0174532925199433. If nothing applies, 1.0.

### GUIDs (implemented in the skeleton)

IFC GlobalIds are 22 characters over the alphabet `0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$`, encoding a 128-bit number: the first character holds the top 2 bits (value 0 to 3), then 21 characters hold 6 bits each, most significant first.
- `u128_to_global_id(v)` encodes; `global_id_to_u128(s)` decodes (None unless `s` is 22 alphabet characters with a first character of value 0 to 3).
- `new_global_id(seed)`: splitmix64 with state `s = seed`; each step does `s = s.wrapping_add(0x9E3779B97F4A7C15); z = s; z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9); z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB); z ^ (z >> 31)`. Take `hi` = first output, `lo` = second output, and return `u128_to_global_id(((hi as u128) << 64) | lo as u128)`.

### Index semantics

- `elements()`: every DATA entity, in `iter()` order, with `is_product_type && !is_spatial_type && !is_opening_type` and a String at argument 0.
- `spatial()`: every entity with `is_spatial_type` and a String at argument 0, in `iter()` order.
- `ElementInfo`: `global_id` = arg 0; `ifc_type` = `canonical_type_name(type_name)`; `name` = arg 2 if a String; `object_type` = arg 4 if a String; `tag` = arg 7 if a String (for elements only; spatial entries have `tag: None`).
- `container`:
  - For an element: the RelatingStructure (arg 5) of the first IFCRELCONTAINEDINSPATIALSTRUCTURE whose RelatedElements (arg 4) list contains it. If none: when it is in the RelatedObjects (arg 5) of an IFCRELAGGREGATES whose RelatingObject (arg 4) is spatial, that parent; when the parent is a non-spatial product, the parent's container (recursively). If still none and it fills an opening (see `fills_pairs`), the host's container. Otherwise `None`. Cycle-safe.
  - For a spatial entry: its IFCRELAGGREGATES parent, or `None`.
- `storey`: the entity itself if it is an IFCBUILDINGSTOREY; otherwise follow `container`, then aggregate parents, up to the first IFCBUILDINGSTOREY (at most 64 steps; `None` if none).
- `storeys()`: every IFCBUILDINGSTOREY in `spatial()`, with `elevation` = arg 9 as f64 (model units), sorted by elevation ascending (missing elevations last), ties in file order. Elevations compare numerically, so `-0.0` and `0.0` are a tie (v0.3.3).
- `fills_pairs()`: for each IFCRELFILLSELEMENT (4 RelatingOpeningElement, 5 RelatedBuildingElement), in file order, find an IFCRELVOIDSELEMENT (4 RelatingBuildingElement, 5 RelatedOpeningElement) with the same opening and emit `(filler, host)`, for example `(door, wall)`. `filled_openings()` (v0.5.0) has the opening of each of these pairs, in the same order.
- `counts_by_type()`: counts of `elements()` by canonical type, sorted by count descending, then name ascending.
- `property_sets(file, id)`:
  1. Occurrence sets: for each IFCRELDEFINESBYPROPERTIES (4 RelatedObjects, 5 RelatingPropertyDefinition) whose RelatedObjects contains `id`, in file order. RelatingPropertyDefinition may be a single Ref or a List of Refs (IFC4 property set definition sets). Each IFCPROPERTYSET or IFCELEMENTQUANTITY becomes a `PropertySet` with `from_type: false`.
  2. Type sets: for each IFCRELDEFINESBYTYPE (4 RelatedObjects, 5 RelatingType) containing `id`, the type object's argument 5 (HasPropertySets, a list of Refs or `$`). Each IFCPROPERTYSET or IFCELEMENTQUANTITY becomes a `PropertySet` with `from_type: true`.
  - IFCPROPERTYSET: `id` = its id, `name` = arg 2 (empty string if missing), properties from arg 4 (HasProperties) in list order:
    - IFCPROPERTYSINGLEVALUE (0 Name, 1 Description, 2 NominalValue, 3 Unit): Enum T/F -> Bool; Enum U or other enum -> Null for U, Text for other enums; Integer -> Int; Real -> Real; String -> Text; `$` -> Null. Typed and untyped values are both accepted.
    - IFCPROPERTYENUMERATEDVALUE (0 Name, 1 Description, 2 EnumerationValues): Text of the values joined with `", "` (each as its string, integer or real form), or Null if empty or `$`.
    - Any other property entity with a String Name at arg 0 -> (Name, Null). Properties without a Name are skipped.
  - IFCELEMENTQUANTITY (0..3 root, 4 MethodOfMeasurement, 5 Quantities): each IFCQUANTITYLENGTH, IFCQUANTITYAREA, IFCQUANTITYVOLUME, IFCQUANTITYCOUNT, IFCQUANTITYWEIGHT or IFCQUANTITYTIME (0 Name, 1 Description, 2 Unit, 3 Value) -> (Name, Real(value as f64)).
- `search(file, query)`: candidates are `elements()` and `spatial()`, returned ordered by entity id ascending. All given filters must match:
  - `types` (if non-empty): `type_matches(q, entity type)` for at least one `q`;
  - `name`: case-insensitive substring of the element's name (no name never matches);
  - `global_ids` (if non-empty): exact match with one of them;
  - `storey`: the element's `storey_name` is one that the filter means. (v0.5.0) When a storey of `storeys()` (or, in a model without storeys, a level) has exactly the name given (ignoring case), those with exactly this name are meant, so `Level 1` does not find `Level 10`; otherwise, as until v0.4.3, every one whose name contains it (ignoring case). A storey is not on itself, so this filter does not find the storey (v0.5.0);
  - `description` (v0.5.0): case-insensitive substring of argument 3 (no description never matches);
  - `property`: some property set (with a case-insensitively equal name, if `pset` is given) has a property with a case-insensitively equal name and, if `value` is given, a matching value. Bool matches "true"/"false"; Int matches its decimal form; Real matches numerically when `value` parses as f64 (`|a - b| <= 1e-9 * max(1, |a|)`); Text matches case-insensitively; Null matches no value. (v0.5.0) An empty `value` asks for what is missing: it matches an entry that has no such property, or has it only without a value (Null, or a text that is empty or blank). A property of a type's set does not count when an occurrence set of the same name (ignoring case) has a property of the same name (ignoring case): the element's own value overrides that of its type;
  - `limit`: keep at most this many results, applied last.
- (v0.4.3) Strict JSON form. `Query` and `PropertyFilter` implement `Deserialize` by hand, with the same field names, defaults and Rust types as the derive gave, plus two rules: the value must be a JSON object, and a key that is not one of the fields is an error whose message names it (as serde's `unknown field` message does). Before v0.4.3 a misspelled key (`typez`, `type`) was ignored, which widened a search to every element, and a JSON array was read field by field in declaration order (serde's derive accepts both). `null` is still accepted for the optional fields. (v0.5.0) What is empty means nothing, because a form that somebody has not filled in, or an AI that fills in every field, sends it: an empty `name`, `storey`, `description` or `pset` is as if it was not given, blank entries of `types` and `global_ids` are left out, and so is a `property` whose name, set and value are all empty. An empty `value` beside a name stays (see `property`). A suggested shape: a private `#[derive(Deserialize)] #[serde(deny_unknown_fields)]` mirror of the fields, read through `Deserializer::deserialize_map` and `serde::de::value::MapAccessDeserializer`, so that only a map reaches it.

- (v0.5.0) What else an element says about itself:
  - `project_name(file)`: argument 2 (Name) of the first IFCPROJECT when it is a String that is not blank, otherwise its argument 5 (LongName) under the same condition, otherwise `None`.
  - `parts(id)`: the RelatedObjects (5) of every IFCRELAGGREGATES whose RelatingObject (4) is `id`, in file order, without repeats. `whole(id)`: the RelatingObject of the first one that has `id` among its RelatedObjects.
  - `host(id)`: the host of the first pair of `fills_pairs()` whose filler is `id`, such as the wall of a door.
  - `openings(id)`: the openings that are to be cut out of `id`: the RelatedOpeningElement (5) of every IFCRELVOIDSELEMENT whose RelatingBuildingElement (4) is `id`, in file order, then those of the element that `id` is a part of, and so on up, because a wall that is drawn by its layers is voided as a whole. An opening that several relationships name belongs to the first. Without repeats.
  - `overall_size(file, id)`: for an IFCDOOR, an IFCWINDOW or one of their `...STANDARDCASE`, (argument 9 OverallWidth, argument 8 OverallHeight), when both are numbers above 0; `None` for everything else.
  - `level(id)`: rvt-rs makes no storeys from the levels of Revit files up to 2022, nor from those of some later ones, but elements name their level in a property. Only when `storeys()` is empty: the first text that is not blank among the properties `Reference Level`, `Level`, `Base Level` and `Base Constraint` (in this order of preference, names compared exactly) of the occurrence sets named exactly `Constraints` of an entry of `elements()`; otherwise `None`. `storey_name(info)` is the name of the entry's `storey`, or, when it has none, its `level`. So such models can be searched by storey too.
  - `joined_pairs()`: pairs of elements that the file joins to each other, each once, smaller id first, sorted. (a) By their ports: an IFCRELCONNECTSPORTS (4 RelatingPort, 5 RelatedPort, 6 RealizingElement) joins the owners of the two ports with each other and the realizing element with both. The owner of a port is the RelatingObject (4) of the first IFCRELNESTS that has it among its RelatedObjects (5), or the RelatedElement (5) of the first IFCRELCONNECTSPORTTOELEMENT with it as RelatingPort (4), whichever comes first in the file. (b) Directly: IFCRELCONNECTSELEMENTS, IFCRELCONNECTSPATHELEMENTS and IFCRELCONNECTSWITHREALIZINGELEMENTS join 5 RelatingElement with 6 RelatedElement; the last one also joins each of its RealizingElements (7) with both; IFCRELCOVERSBLDGELEMENTS joins 4 RelatingBuildingElement with each of the 5 RelatedCoverings. No element is joined with itself.
  - `materials(file, id)`: what the RelatingMaterial (5) of the first IFCRELASSOCIATESMATERIAL with `id` among its RelatedObjects (4) stands for, or, when there is none, that of its first type object that has one. A layer set usage or a profile set usage stands for its set (0); a layer set for its layers (0) in order; a layer for its material (0), with the layer's thickness (1); a list for its entries (0); a constituent set and a profile set for their members (2), and each member for its material (2). An IFCMATERIAL gives one `Material` with its name (0); one without a name, and a layer without a material, is left out.

### Box shapes (v0.5.0)

rvt-rs cannot decode the shape of every element. Where it cannot, mostly in files of Revit 2015 to 2022, it places the element's bounding box, with the right position and size, and says so in the model. plumb passes that on, because a clash with such a box may not be a clash.

- An element is a *box shape* when it has an occurrence property set named `RvtElementRecordGeometry` whose single-value property `BodySource` is the text `partition_element_record_bbox`, `partition_beam_box_along_axis` or `partition_family_instance_turned_box`, and that set has no property `ProfileResolved` that is true. Names and values are compared exactly. This is rvt-rs's own definition (`exported.bounding_box_bodies`), and the box of a family instance that stands at an angle, such as a tree, turned to that angle: rvt-rs counts it apart, but it is no more the shape of the tree. (The box of a curtain wall mullion along its own axes, `partition_family_instance_oriented_box`, is its shape.) When an element has several sets of that name, one that makes it a box shape is enough. An element whose Representation (argument 6) is not a reference has no shape at all, so it is not a box shape: rvt-rs leaves the marker on an assembly, such as a stair, that is drawn by its parts.
- It is worked out once, in `build`, from the relationships, not by reading the property sets of every element. The set is an ordinary part of the model, so a converted IFC file keeps the answer.
- *Scenery*: `is_scenery(file, id)` is true for a box shape of type IFCBUILDINGELEMENTPROXY of which an occurrence set has the property `Category` with the text `Planting` or `Entourage`. Trees stand around a building in boxes of 18 m, so a picture is not framed on them.
- `is_box_shape(id)` is false for an id that is not an element. An IFC file that no Revit file was read into has no box shapes.

### Acceptance checklist (plumb-ifc)

v0.5.0: box shapes (both markers, a resolved profile, another set or property of the same name, a set shared by several elements, several sets, spatial entries, an edit that removes or changes the property).


v0.4.3: the JSON form of `Query` and `PropertyFilter` rejects a JSON array and an unknown key, the latter with a message naming it (`typez`, `type`, `limt`, `globalIds`, `Storey`, `psett`, `valeu`); it parses every field and `{}`, accepts `null` for the optional fields, and round-trips.

Canonical names (table and fallback); product, spatial and opening tables; `type_matches` including every group; unit scale for metres, millimetres, centimetres, feet (conversion-based) and the default; plane-angle scale for radians, degrees (conversion-based) and the default (v0.3); elements and spatial lists; container and storey resolution including aggregated sub-elements, spaces and doors that fill openings; storey sorting; occurrence and type property sets, quantities, enumerated values; each search filter alone and combined, limit, ordering; `fills_pairs`; `counts_by_type` ordering; `by_global_id`; IFC2X3 and IFC4 input.

---

## plumb-geom: IFC geometry to meshes

```rust
use plumb_step::{EntityId, StepFile};
pub use plumb_math::{Aabb, Mat4, Mesh, Vec3};

#[derive(Debug, Clone, PartialEq)]
pub struct GeomOptions { pub length_scale: f64, pub circle_segments: u32, pub angle_scale: f64 }
impl Default for GeomOptions { /* length_scale: 1.0, circle_segments: 16, angle_scale: 1.0 */ }
// circle_segments is capped at 1024 (larger values behave as 1024, so options cannot exhaust
// memory); profiles, cylinders and swept disks use at least 3 sides (v0.3.3).

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum GeomError {
    #[error("entity #{0} not found")]
    Missing(EntityId),
    #[error("unsupported {0} at #{1}")]
    Unsupported(String, EntityId),
    #[error("invalid geometry at #{0}: {1}")]
    Invalid(EntityId, String),
}

pub fn placement_transform(file: &StepFile, placement: EntityId, opts: &GeomOptions) -> Result<Mat4, GeomError>;
pub fn axis2_placement(file: &StepFile, id: EntityId, opts: &GeomOptions) -> Result<Mat4, GeomError>;
pub fn profile_polygon(file: &StepFile, profile: EntityId, opts: &GeomOptions) -> Result<Vec<[f64; 2]>, GeomError>;
pub fn triangulate_polygon(points: &[[f64; 2]]) -> Vec<[u32; 3]>;
pub fn item_mesh(file: &StepFile, item: EntityId, opts: &GeomOptions) -> Result<Mesh, GeomError>;
pub fn product_mesh(file: &StepFile, product: EntityId, opts: &GeomOptions) -> Result<Option<Mesh>, GeomError>;
pub fn product_meshes(file: &StepFile, products: &[EntityId], opts: &GeomOptions) -> Vec<(EntityId, Result<Option<Mesh>, GeomError>)>;
pub fn cut_openings(body: &Mesh, openings: &[Mesh]) -> Mesh;                               // v0.5.0
pub fn product_meshes_without_openings(file: &StepFile, products: &[(EntityId, Vec<EntityId>)], opts: &GeomOptions) -> Vec<(EntityId, Result<Option<Mesh>, GeomError>)>;   // v0.5.0: the openings of each product with it
```

Coordinate and index lists (`CoordList`, `CoordIndex`, `PnIndex` and the like) may arrive as `Value::Table` (v0.5.0). A table gives the same mesh or the same error, text included, as the list of its rows, and is read without building that list.

### Scaling

All outputs are metres: multiply every length from the file (coordinates, depths, radii, profile dimensions, placement translations) by `opts.length_scale`. Directions, ratios and the `Scale` of transformation operators are unitless. Angles stored as parameter values (trimmed conics, v0.3) are multiplied by `opts.angle_scale` to give radians; callers pass `plumb_ifc::plane_angle_unit_scale(file)`.

### Placements

- `axis2_placement(id)`:
  - IFCAXIS2PLACEMENT3D (0 Location IFCCARTESIANPOINT, 1 Axis IFCDIRECTION or `$`, 2 RefDirection IFCDIRECTION or `$`): `z = normalize(Axis or [0,0,1])`; `x0 = RefDirection or [1,0,0]`; `x = normalize(x0 - dot(x0, z) * z)` (if that is degenerate, use any unit vector perpendicular to z; v0.4.2: degenerate means `|x0 - dot(x0, z) * z| <= 1e-12 * |x0|` with `z` a unit vector, a zero `x0` included, and since v0.5.0 one that is not longer than 1e-150, and the perpendicular is then `normalize(cross(z, e_k))`, where `k` is the index of the smallest `|z_k|` (the first such `k` on a tie) and `e_k` is the k-th unit axis); `y = cross(z, x)`. Result `Mat4::from_axes(location * scale, x, y, z)`.
  - IFCAXIS2PLACEMENT2D (0 Location, 1 RefDirection): the same with `z = [0,0,1]` and 2D directions extended with z = 0.
  - IFCCARTESIANPOINT (0 Coordinates): 2 or 3 numbers; a missing z is 0. IFCDIRECTION (0 DirectionRatios): 2 or 3 numbers.
- `placement_transform(id)`: IFCLOCALPLACEMENT (0 PlacementRelTo `$` or Ref, 1 RelativePlacement) = `parent * axis2_placement(RelativePlacement)` where the parent is `placement_transform(PlacementRelTo)` or identity. A chain deeper than 64 -> `Invalid`. IFCGRIDPLACEMENT -> `Unsupported`. Missing entities -> `Missing`.

### Representation choice for `product_mesh(product)`

- Product arg 5 (ObjectPlacement: Ref or `$` = identity) and arg 6 (Representation: IFCPRODUCTDEFINITIONSHAPE (0 Name, 1 Description, 2 Representations) or `$`).
- `$` representation -> `Ok(None)`. A missing product -> `Err(Missing)`.
- Each IFCSHAPEREPRESENTATION has (0 ContextOfItems, 1 RepresentationIdentifier, 2 RepresentationType, 3 Items). Choose the first representation whose identifier is `Body` (case-insensitive); else the first `Facetation`; else the first whose identifier is not one of Axis, FootPrint, Annotation, Profile, Reference, Clearance, CoG, Box, Lighting, Survey; else the first `Box`; else `Ok(None)`.
- Mesh every item of the chosen representation with `item_mesh` and append them. Items that fail are skipped if at least one item succeeds; if every item fails, return the first error. An empty result -> `Ok(None)`.
- Apply `placement_transform` and return world coordinates in metres.
- (v0.5.0) The mesh of a product holds only positions that a triangle uses, in their order. A file may list points that no face uses; they are not part of the element, and must not widen its bounding box, which `show`, `focus` and the pictures go by.
- `product_meshes` computes the same thing in parallel (rayon) and returns results in input order.

### Representation items (`item_mesh`, coordinates in the item's representation space, metres)

- IFCEXTRUDEDAREASOLID (0 SweptArea, 1 Position IFCAXIS2PLACEMENT3D or `$`, 2 ExtrudedDirection, 3 Depth): the profile polygon at z = 0 swept along `normalize(ExtrudedDirection) * Depth`, then transformed by Position. The mesh is closed: both caps triangulated with `triangulate_polygon`, sides as two triangles per edge, outward-oriented (`signed_volume() > 0`). IFCEXTRUDEDAREASOLIDTAPERED (4 EndSweptArea): the same, but the top cap is the polygon of EndSweptArea (v0.5.0; until v0.4.3, and when that polygon cannot be read or has another number of corners, SweptArea). A file may list the corners of the two in opposite directions or from different ones, so each corner is joined to the one that belongs to it: of all ways to go round, the one with the least sum of squared distances between them. (v0.5.0) The inner curves of an IFCARBITRARYPROFILEDEFWITHVOIDS, also when it is the parent of an IFCDERIVEDPROFILEDEF, are swept too and cut out with `cut_openings`; one that cannot be read is left out. Hollow sections (IFCCIRCLEHOLLOWPROFILEDEF, IFCRECTANGLEHOLLOWPROFILEDEF) stay solid: what is inside of a pipe is in its way.
- Profiles (`profile_polygon`): the outer boundary as a counter-clockwise polygon in metres, after the profile's Position (IFCAXIS2PLACEMENT2D at arg 2, or `$`) where the type has one. (v0.5.0) Where the outline goes out and comes back the same way, less than 1e-9 m apart, it encloses nothing: such a spike is taken off, also from the holes of an extrusion.
  - IFCRECTANGLEPROFILEDEF (0 ProfileType, 1 ProfileName, 2 Position, 3 XDim, 4 YDim): centred rectangle. IFCROUNDEDRECTANGLEPROFILEDEF and IFCRECTANGLEHOLLOWPROFILEDEF: the outer rectangle (the hollow is ignored).
  - IFCCIRCLEPROFILEDEF (3 Radius) and IFCCIRCLEHOLLOWPROFILEDEF (3 Radius, outer only): a regular polygon with `circle_segments` vertices, the first at angle 0 (on +x). IFCELLIPSEPROFILEDEF (3 SemiAxis1 along x, 4 SemiAxis2 along y): the same sampling.
  - IFCISHAPEPROFILEDEF (3 OverallWidth, 4 OverallDepth, 5 WebThickness, 6 FlangeThickness): the 12-vertex I outline centred on its bounding box. IFCLSHAPEPROFILEDEF (3 Depth, 4 Width or `$` = Depth, 5 Thickness), IFCTSHAPEPROFILEDEF (3 Depth, 4 FlangeWidth, 5 WebThickness, 6 FlangeThickness), IFCUSHAPEPROFILEDEF (3 Depth, 4 FlangeWidth, 5 WebThickness, 6 FlangeThickness) and IFCCSHAPEPROFILEDEF (3 Depth, 4 Width, 5 WallThickness, 6 Girth): their straight-edged outlines (fillets ignored), centred on their bounding boxes.
  - IFCARBITRARYCLOSEDPROFILEDEF (0 ProfileType, 1 ProfileName, 2 OuterCurve) and IFCARBITRARYPROFILEDEFWITHVOIDS (the outer curve; 3 InnerCurves are holes in an extrusion, see there). OuterCurve:
    - IFCPOLYLINE (0 Points): a repeated closing point is dropped.
    - IFCINDEXEDPOLYCURVE (0 Points IFCCARTESIANPOINTLIST2D (0 CoordList), 1 Segments `$` or a list of IFCLINEINDEX((i, j, ...)) / IFCARCINDEX((i, j, k)) typed lists with 1-based indices, 2 SelfIntersect): `$` segments means all points in order; arcs become the arc through the three points sampled with about `circle_segments / 4` segments.
    - IFCCOMPOSITECURVE, IFCCIRCLE, IFCELLIPSE and IFCTRIMMEDCURVE: by the rules in "Curves (v0.3)" below, using x and y. Other curves -> `Unsupported`.
  - IFCDERIVEDPROFILEDEF (0 ProfileType, 1 ProfileName, 2 ParentProfile, 3 Operator IFCCARTESIANTRANSFORMATIONOPERATOR2D (0 Axis1, 1 Axis2, 2 LocalOrigin, 3 Scale) or, since v0.5.0, IFCCARTESIANTRANSFORMATIONOPERATOR2DNONUNIFORM (4 Scale2, `$` = Scale)): the parent polygon transformed.
- IFCFACETEDBREP (0 Outer IFCCLOSEDSHELL (0 CfsFaces)) and IFCFACETEDBREPWITHVOIDS (outer shell only): each IFCFACE (0 Bounds) uses its IFCFACEOUTERBOUND, or its first bound if none is outer (0 Bound IFCPOLYLOOP (0 Polygon), 1 Orientation). Reverse the loop if Orientation is `.F.`. Triangulate the 3D polygon by projecting it onto the axis plane most perpendicular to its Newell normal; output triangles keep the loop's winding (v0.5.0: all of them turn as the whole loop does, also those that are too thin to tell; and the corners are taken relative to the first one, so that a face far from the origin is as good as one near it). (v0.5.0) The other bounds of the face are holes: what is inside of them is left out. Until v0.4.3 they were ignored. The triangles of a face with holes have the corners of its loops and no others, and every side of every loop is the side of one of them, so the face meets those beside it. Where that cannot be (a hole that touches the outline or another hole, holes that overlap, more than 2,000 corners), the holes are cut out of the face, which leaves corners that the faces beside it do not have; then the shell is joined like the result of `cut_openings`.
- IFCSHELLBASEDSURFACEMODEL (0 SbsmBoundary: IFCOPENSHELL / IFCCLOSEDSHELL) and IFCFACEBASEDSURFACEMODEL (0 FbsmFaces: IFCCONNECTEDFACESET (0 CfsFaces)): all faces as above.
- IFCTRIANGULATEDFACESET (0 Coordinates IFCCARTESIANPOINTLIST3D (0 CoordList), 1 Normals, 2 Closed, 3 CoordIndex: list of (i, j, k), 1-based, 4 PnIndex `$` or list): if PnIndex is present, a CoordIndex value n refers to point PnIndex[n - 1] (1-based) in CoordList. A triangle with fewer than 3 distinct points or zero area is skipped, like any degenerate face (v0.3.3).
- IFCPOLYGONALFACESET (0 Coordinates, 1 Closed, 2 Faces: IFCINDEXEDPOLYGONALFACE (0 CoordIndex) or IFCINDEXEDPOLYGONALFACEWITHVOIDS (0 CoordIndex, 1 InnerCoordIndices, holes since v0.5.0), 3 PnIndex): each face triangulated like a brep face, and the set joined like a shell when one of them had to be cut.
- IFCMAPPEDITEM (0 MappingSource IFCREPRESENTATIONMAP (0 MappingOrigin, 1 MappedRepresentation), 1 MappingTarget): the items of MappedRepresentation (all of them) meshed and transformed by `Target * Origin`. MappingOrigin is an IFCAXIS2PLACEMENT3D/2D. MappingTarget is IFCCARTESIANTRANSFORMATIONOPERATOR3D (0 Axis1, 1 Axis2, 2 LocalOrigin, 3 Scale `$` = 1, 4 Axis3) or IFCCARTESIANTRANSFORMATIONOPERATOR3DNONUNIFORM (5 Scale2, 6 Scale3; `$` = Scale): axes built like IFCAXIS2PLACEMENT3D (z from Axis3, x from Axis1), columns scaled by Scale, Scale2, Scale3, translation = LocalOrigin x length_scale.
- IFCBOOLEANRESULT and IFCBOOLEANCLIPPINGRESULT (0 Operator, 1 FirstOperand, 2 SecondOperand): UNION -> both operands; INTERSECTION -> the FirstOperand mesh. DIFFERENCE (v0.5.0; until v0.4.3 the FirstOperand mesh) -> `cut_openings` of the first operand and the second. When the first operand is a DIFFERENCE too, and so on (at most 1,000 of them), the second operands of all of them are taken out of the innermost first operand at once. A second operand that is a half space stands for what it takes from the first:
  - IFCHALFSPACESOLID (0 BaseSurface, 1 AgreementFlag) and IFCBOXEDHALFSPACE (its box is ignored): BaseSurface must be an IFCPLANE (0 Position IFCAXIS2PLACEMENT3D). The material is on the side that the plane's normal points away from when AgreementFlag is `.T.`, and on the other side when it is `.F.`.
  - IFCPOLYGONALBOUNDEDHALFSPACE (2 Position, 3 PolygonalBoundary): the same half space, but only inside of the boundary, a curve in the xy plane of Position that is extended along its z axis without end.
  - Any other second operand is meshed like an item. One that is missing, unsupported or invalid takes nothing away; an error in the first operand is an error, as before.
- IFCCSGSOLID (0 TreeRootExpression; v0.5.0): the mesh of the expression.
- IFCBOUNDINGBOX (0 Corner, 1 XDim, 2 YDim, 3 ZDim): the box from Corner. IFCBLOCK (0 Position, 1 XLength, 2 YLength, 3 ZLength): a box from the Position origin along +x, +y, +z. IFCRIGHTCIRCULARCYLINDER (0 Position, 1 Height, 2 Radius): z from 0 to Height, `circle_segments` sides.
- IFCSWEPTDISKSOLID (0 Directrix: any curve of "Curves (v0.3)" or IFCINDEXEDPOLYCURVE, in 3D (2D points allowed, z = 0; v0.4.2), 1 Radius, 2 InnerRadius, 3 StartParam, 4 EndParam): one closed `circle_segments`-sided prism per directrix segment (joints may overlap); InnerRadius and the parameters are ignored. (v0.4.2) A directrix keeps a last point equal to its first (see Joining), so a closed directrix sweeps its closing segment too.
- IFCFIXEDREFERENCESWEPTAREASOLID (v0.4.1; 0 SweptArea, 1 Position IFCAXIS2PLACEMENT3D or `$`, 2 Directrix: any curve of "Curves (v0.3)" or IFCINDEXEDPOLYCURVE, in 3D (2D points allowed, z = 0; v0.4.2), 3 StartParam, 4 EndParam, 5 FixedReference IFCDIRECTION): the profile polygon of SweptArea is swept along each segment of the directrix's points; StartParam and EndParam are ignored, and a whole IFCCIRCLE or IFCELLIPSE directrix is closed, as for IFCSWEPTDISKSOLID. (v0.4.2) A directrix keeps a last point equal to its first (see Joining), so a closed IFCPOLYLINE or IFCINDEXEDPOLYCURVE directrix sweeps its closing segment too. For the segment from `a` to `b`: `z = normalize(b - a)`, `x = normalize(F - dot(F, z) * z)` with `F` the FixedReference (if that is degenerate, any unit vector perpendicular to z; v0.4.2: degenerate and perpendicular by the rule of IFCAXIS2PLACEMENT3D, so `F = (1e-13, 0, 1)` on a z-directed segment is degenerate and gives `x = (0, 1, 0)`), `y = cross(z, x)`; the profile point `(u, v)` goes to `a + u*x + v*y` and to `b + u*x + v*y`. Each segment gives one closed prism (caps triangulated with `triangulate_polygon`, sides two triangles per edge, outward-oriented); joints may overlap. The result is transformed by Position. A FixedReference that is not a reference is `Invalid`. Revit models exported by rvt-rs use it for sloped beams and braces.
- Anything else -> `Err(Unsupported(type_name, id))`. Degenerate faces or caps (fewer than 3 distinct points, zero area) are skipped without error. Non-finite numbers -> `Invalid`.

### Openings (v0.5.0)

`cut_openings(body, openings)` takes solids out of a mesh. It knows nothing about IFC: openings of walls, the second operand of a difference and the holes of a profile all go through it.

- `body` is a closed mesh whose triangles turn outwards, convex or not. Each opening is a mesh; its closed parts (triangles joined by shared edges, corners within 1e-7 m taken as one) are its solids, and each of them is cut out. A solid may have any shape, and may touch itself along an edge: it is closed when every side of a triangle is used as often in the one direction as in the other. A part that turns inwards is a cavity of the solid around it, which stays, also where both end in one plane, as in a tube that is given as two shells. Without one around it, or when it reaches out of it by more than 1e-4 m, it is turned round and cut out. A part that is empty, open, or has a coordinate that is not finite is skipped.
- The result is the surface of what is left: the faces of the body outside of the openings, and the faces of the openings inside of the body, turned round. Along a ray from outside the crossings cancel, and its volume is that of the body without the openings. Openings that overlap, contain each other, reach over the edge, cut the body in two, take all of it (an empty mesh) or only touch it are all right.
- How: the planes of the faces of a solid split the triangles that it meets, and the pieces outside of it stay. They are kept as whole convex polygons until the end, so that no solid splits along the sides of triangles that an earlier one has left. The planes are ordered in a tree, so a solid that is not convex needs no pieces of its own: a star with 320 corners is as easy as a box. The faces of the solid that lie inside of the body are found by counting the crossings of rays. The largest solids come first, by the volume of their box, so that one that lies in another finds nothing left to cut: 60 pockets of one depth, each inside the next, leave the faces of the largest and no others, in whatever order they are given. Solids that are apart from each other are taken out together.
- The numbers in a file are rounded, so the corners of a face do not lie in one plane, and faces that should be the same are not. Two rules repair that. The corners of the body and of the solids are moved into the planes of their faces, by at most 5e-6 m; the plane of a flat face is that of all its triangles together or, where a corner would be farther away from it than that, the plane of its largest triangle. A face of an opening that lies within 1e-5 m of the plane of a parallel face of the body is moved into that plane, and the planes of the faces beside it follow the corners that they share. So a wall as thick as its opening keeps no skin.
- When nothing is taken away, the result is `body` itself. Triangles that no opening touches keep their corners. Corners within 1e-7 m of each other are one vertex of the result, and no triangle is degenerate. When the body is closed, so is the result: every side of a triangle belongs to exactly one other one that runs along it the other way. Cracks that the rounded numbers of a file leave between two faces are filled, in up to 8 rounds.
- The result does not depend on where the model lies: coordinates beyond 1 km are brought near the origin for the cut.
- 50 openings in a body of 10,000 triangles take less than 50 ms, 2,000 separate openings in one slab less than 5 s, and so do 400 openings in one place, each inside the next.
- An element of several solids (several items, a union, a mapped item with several items) is cut solid by solid (v0.5.0), because where two of them overlap, the inside of one is not outside of the other.

### Curves (v0.3)

Curves become point lists in metres, after their own Position; a profile uses the x and y of each point.
- IFCPOLYLINE (0 Points) and IFCINDEXEDPOLYCURVE: the points in order, consecutive duplicates merged (see Joining). (v0.4.2) A curve keeps its closing point; only a profile drops it, by the profile rules.
- IFCCIRCLE (0 Position IFCAXIS2PLACEMENT2D or IFCAXIS2PLACEMENT3D, 1 Radius) and IFCELLIPSE (0 Position, 1 SemiAxis1, 2 SemiAxis2): the full closed curve as `circle_segments` points at `t_k = 2*pi*k/n`, `point(t) = Position * (a cos t, b sin t, 0)` with `a = b = Radius` for a circle. That is counter-clockwise in the Position frame, first point on its +x axis.
- IFCTRIMMEDCURVE (0 BasisCurve, 1 Trim1, 2 Trim2, 3 SenseAgreement, 4 MasterRepresentation): each trim is a list that may hold an IFCCARTESIANPOINT reference and an `IFCPARAMETERVALUE(x)` value (untyped numbers count as parameter values). Use the parameters when MasterRepresentation is `.PARAMETER.` and both trims have one, the points when it is `.CARTESIAN.` and both have one; otherwise the parameters if both have one, else the points if both have one, else `Invalid`.
  - BasisCurve IFCLINE (0 Pnt IFCCARTESIANPOINT, 1 Dir IFCVECTOR (0 Orientation IFCDIRECTION, 1 Magnitude)): parameter `t` gives `Pnt + t * Magnitude * normalize(Orientation)`; a point trim is used as given. The result is the 2 points `[start, end]`, start from Trim1 and end from Trim2.
  - BasisCurve IFCCIRCLE or IFCELLIPSE: a parameter is an angle, `t = x * opts.angle_scale` radians; a point trim gives `t = atan2(y_l / b, x_l / a)`, where `(x_l, y_l)` are the trim point's coordinates mapped into the Position frame (`inverse(Position) * p`). Trim points are given in the same frame as the Position itself, not in the Position frame: ArchiCAD writes a circle centred at (4185, -8100) with x axis (0, -1) and radius 500 trimmed by the points (4685, -8100) and (4185, -8600), which are the parameters 90 and 0 degrees. The sweep is `d = t2 - t1`: with SenseAgreement `.T.` add or subtract 2*pi until `0 < d <= 2*pi` (counter-clockwise); with `.F.` until `-2*pi <= d < 0` (clockwise). (v0.5.0) When less than 1e-9 is left of `d`, it is a full turn: a file that ends a circle at 6.283185307180 means all of it, not the 4e-13 that this is too much. Sample `m = max(2, ceil(circle_segments * |d| / (2*pi)))` segments: the `m + 1` points at `t1 + k * d / m`, `k = 0..=m`. For example, with `length_scale` 1.0 and `angle_scale` 0.0174532925199433 (degrees), a circle of radius 16.5 centred at (122.1, 21.45) trimmed from 270 to 0 with `.T.` is the quarter arc from (122.1, 4.95) to (138.6, 21.45), sampled with 4 segments at the default 16 `circle_segments`.
  - Any other BasisCurve -> `Unsupported` with its type name. A BasisCurve that is not a reference (`$`) -> `Unsupported("IFCTRIMMEDCURVE", id)`.
- IFCCOMPOSITECURVE (0 Segments: IFCCOMPOSITECURVESEGMENT (0 Transition, 1 SameSense, 2 ParentCurve), 1 SelfIntersect): each ParentCurve by these rules (IFCCOMPOSITECURVE may nest, at most 16 levels deep, deeper -> `Invalid`), its points reversed when SameSense is `.F.`, concatenated in order.
- Joining: consecutive points closer than 1e-9 m are merged into one. For a profile, a last point equal to the first (within 1e-9 m) is dropped; the profile rules then apply (counter-clockwise output). (v0.4.2) Only a profile drops it: for a directrix, or any other curve (IFCCOMPOSITECURVE included), a last point equal to the first (within 1e-9 m) is kept as a point, and each segment from one point to the next is swept, so a closed loop of n distinct points is swept as n segments.
- A parent or basis curve that is missing -> `Missing`; one of another type -> `Unsupported`.

`triangulate_polygon(points)`: ear clipping for simple polygons (convex or concave), either input orientation. Returned triangles are counter-clockwise in the xy plane. A duplicate point is dropped. (v0.5.0) A point on the straight line between its neighbours is a corner of the triangles beside it, so that the caps of a prism meet its sides there; until v0.4.3 the caps left it out, and the surface had cracks of no width. Fewer than 3 points or zero area -> empty.

### Acceptance checklist (plumb-geom)

Placement chains with a 90 degree rotation about z and a millimetre scale; every item type above; every curve rule of "Curves (v0.3)" (full circle and ellipse, trimmed lines by parameter and by point, trimmed circles in both senses with degree parameters, a Revit-style composite of polylines and quarter arcs with exact end points, nested composites); profile areas (rectangle exactly XDim x YDim; circle equals `n/2 * r^2 * sin(2pi/n)`; I-shape exactly `2*B*tf + (D - 2*tf)*tw`); a concave L-shaped polyline extrusion with exact volume; a faceted-brep cube's volume; a triangulated face set with PnIndex; a mapped item with scale and translation; boolean clipping uses the first operand; representation choice (Body preferred over Axis and Box); outward orientation (`signed_volume() > 0` for extrusions and closed breps); `Ok(None)` without a representation; `Unsupported` carrying the type name; `product_meshes` order. v0.4.1, IFCFIXEDREFERENCESWEPTAREASOLID: a rectangle swept along a straight segment with its x axis on the FixedReference (exact vertices and volume), a sloped segment as rvt-rs writes it, a two-segment polyline (two closed prisms), a FixedReference along the segment, Position, millimetres, indexed and trimmed-line directrices, ignored parameters, a closed circle directrix, a zero-length directrix (empty mesh), a concave profile with exact volume, an unsupported directrix, a missing FixedReference (`Invalid`) and `product_mesh` of a member. v0.4.2: a closed IFCPOLYLINE directrix sweeps its closing segment (a 4 x 3 m rectangle frame with a 0.2 m square profile under IFCFIXEDREFERENCESWEPTAREASOLID: volume 0.56, 4 prisms; the same under IFCSWEPTDISKSOLID with radius 0.1: 14 times the 16-gon area); a closing point 1e-10 m from the first still closes the loop; a closed IFCINDEXEDPOLYCURVE directrix is unchanged; a closed IFCPOLYLINE profile keeps its area and 4 vertices; a 2D directrix sweeps at z = 0 exactly like its 3D form. Numerics: `frame` with the FixedReference (1e-13, 0, 1) on a z-directed segment takes the perpendicular (0, 1, 0), and with (1e-11, 0, 1) it uses the FixedReference.

---

## plumb-clash: clash and clearance engine

```rust
pub use plumb_math::{Aabb, Mesh, Vec3};
pub type ElemId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClashKind { Hard, Clearance }

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Clash { pub a: ElemId, pub b: ElemId, pub kind: ClashKind, pub distance: f64, pub overlap: f64, pub point: Vec3 } // overlap: v0.5.0

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClashTest {
    pub name: String,
    pub set_a: Vec<ElemId>,
    pub set_b: Vec<ElemId>,
    pub tolerance: f64,
    pub clearance: Option<f64>,
    pub ignore_pairs: Vec<(ElemId, ElemId)>,
}

pub struct ClashEngine<'a> { /* private */ }
impl<'a> ClashEngine<'a> {
    pub fn new<I: IntoIterator<Item = (ElemId, &'a Mesh)>>(meshes: I) -> ClashEngine<'a>;
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
    pub fn aabb(&self, id: ElemId) -> Option<Aabb>;
    pub fn run(&self, test: &ClashTest) -> Vec<Clash>;
}

pub fn triangles_intersect(t1: &[Vec3; 3], t2: &[Vec3; 3]) -> bool;
pub fn triangle_distance(t1: &[Vec3; 3], t2: &[Vec3; 3]) -> (f64, Vec3, Vec3);
pub fn point_in_mesh(p: Vec3, mesh: &Mesh) -> bool;
pub fn meshes_intersect(a: &Mesh, b: &Mesh) -> bool;
pub fn mesh_distance(a: &Mesh, b: &Mesh, max_distance: f64) -> Option<(f64, Vec3, Vec3)>;
```

### Semantics

- `new`: empty meshes are ignored; for a repeated id the last mesh wins. `len()` counts the meshes kept. `aabb(id)` is the mesh's AABB.
- Memory (v0.5.0): `new` keeps at most 400 bytes per mesh and nothing per triangle. The search structure of a mesh (its triangle hierarchy) is built the first time a `run` needs that mesh for a candidate pair, and the engine keeps it. What the engine holds after a `run` is at most 80 bytes per triangle of the meshes that were in a candidate pair. The meshes themselves are borrowed, never copied. Results do not depend on when a structure is built, on the thread count, or on earlier runs.
- Candidate pairs in `run`: if `set_b` is empty, every unordered pair of distinct ids in `set_a`; otherwise every pair `(a, b)` with `a` in `set_a`, `b` in `set_b`, `a != b`. Each unordered pair is tested at most once. Pairs in `ignore_pairs` (either order) are skipped. Ids without a mesh in the engine are ignored.
- **Hard**: `meshes_intersect(a, b)` is true. If `tolerance > 0`, it is reported only when its overlap is `>= tolerance - 1e-9`, as it is or rounded to a micrometre, as it is shown (v0.5.0): a clash that is shown with the tolerance itself is not left out. Hard clashes have `distance = 0.0` and `point` = centre of the AABB intersection. (v0.5.0) So it is, too, when the boxes of two elements that touch miss each other by a rounding error. `overlap` is the depth of the clash, in metres, never negative and always a finite number: the narrowest width of the common part of the two solids, and at most the smallest extent of the intersection of the two AABBs; for a common part that is only a skin, its thickness (see below). It is 0 for elements that only touch, also when they touch all around, as a door in a hole of its size does, or a column in the hole of a slab: a corner of one must lie 2e-5 m or more inside the other, or next to a place where two faces meet there must be a point 2e-5 m from the planes of both that lies inside both solids, with room around it for a ball of that diameter, or they have no space in common. (Lines in which two triangles lead through each other are looked at first, then the corners of each solid inside the other, then all other places where the surfaces meet, so a small part that goes in is not lost among many places that touch. Last come the middles of the triangles that meet the other solid: a pointed solid that touches the other one with its corners, from inside, has space only farther away from them. At most 16,384 of each kind are looked at, spread evenly.) So an overlap of 0.01 mm counts as touching.
  - The common part is known by its corners: the ends of the segments in which triangles of the two meshes meet, points in which they meet, and the vertices of each mesh inside the other. A place where the solids only touch is no corner of it (v0.5.0), so a clash is not deeper because the elements also touch somewhere else: a column that goes through one half of a wall and fills a notch in the other half is as deep as the first half is thick, and a beam that is let 60 mm into a plate stays 60 mm deep when it also touches a stub on the plate. A segment counts where two faces go through each other in it, or where the solids have space in common beside it. It may run along edges of both solids, so it is looked at piece by piece, from where one of the faces along it begins or ends to the next such place, in the middle of each piece. Two triangles in one plane add nothing: at a corner of the common part there is also a face of the other solid that is not in that plane. A vertex counts that is 2e-5 m or more inside the other solid, and any other point when the solids have space in common beside it. That is so where a point 2e-5 m from the planes of one, two or three of the faces that pass the place within 1e-4 m (the nearest 8 of each solid) has room around it in both solids for a ball of that diameter, and the way to it lies in both of them, too: at one half of it, one quarter, one eighth and so on, until the last one is within 0.25 mm of the place. So a tip or an edge that sticks out of the other solid by a few micrometres is still a corner, and so is the end of a sharp wedge, where there is room only farther away. When no corner is found that way, all of these places count. The width of the common part along a direction is how far its corners spread along it. The narrowest is taken over x, y, z and the normals of the faces of the common part: of the triangles that meet a triangle of the other mesh or have a corner inside of it, at most 64 different ones, those of the largest triangles first; a normal and its opposite are one direction, and so are two that differ by less than a millionth, as those of one face do when its coordinates are rounded far from the origin. When the faces of the common part have 8 directions or fewer, the directions across two edges are taken too (an edge is perpendicular to two of the normals, and the direction to two edges). Only faces with common space on one side of them count for that, so that a part that only touches changes nothing; normals that differ by less than a thousandth are one, and at most 4,096 places are looked at. So for two convex solids with few faces it is the narrowest width there is. With more faces it can be more: a little for round ones, up to 1.6 times in random shapes. So it can for a common part that is not convex, such as an L, or one that consists of several pieces, and since x, y and z are among the directions, the depth of such a part can change when the model is turned: a row of posts of 0.1 m that go through a slab of 0.2 m is 0.1 m deep when it runs along x or y, and 0.2 m when it runs diagonally.
  - So two bars of 3 cm that cross are 3 cm deep, whatever their direction, and a pipe through a wall is as deep as the wall is thick, or as the pipe if that is less. When the elements meet in several places, the width is that of all of them together, up to the smallest extent of the common box, unless all of them are shallow (see skins below).
  - A common part that is only a *skin* is as deep as it is thick (v0.5.0), not as it is wide: a pipe in a sleeve that is a millimetre too narrow has a ring in common with the wall, which is a millimetre thick, but as wide as the pipe. It is a skin when it is nowhere thicker than a quarter of the narrowest width, and neither solid goes all the way through the other in it. A solid goes through where its thickness lies inside the other, at least four fifths of it, and, seen across that, the other one ends before it does (or as far, within 5 %) on two opposite sides: its faces there look away from each other by 120° or more, and nothing else of its surface is nearer to the middle between the two than a quarter of the way from side to side. Neither of the two is needed where it is as thin as the first one (at most a quarter thicker). So the web of a beam that is let into a plate at its edge does not go through the corner between the top and the end of the plate. Two crossing I-beams, or a plate in a wall, have a thin part in common too, but only because they are thin themselves, and so has a beam that is in the model twice; their depth stays the width. The sheet of a duct in a hole that is too small may lie in the wall with its whole thickness, but it follows the surface of the hole: the duct is as deep as a solid one of its size, however thin its sheet is. A lug that sticks in a wall ends inside of it, so it is as deep as it sticks in, or as it is thick if that is less (and as deep as it sticks in when it has a ring around it that makes the common part wider). The thickness of a skin is the greatest depth at which the surface of the one solid lies in the other, or the largest ball between the two where that is more, or how far one of them reaches straight into the other where that is more still. That last one is for what is past the middle of the other solid: an I-beam with flanges wider than that, let 60 mm into a plate of 80 mm, is 60 mm deep, as a solid beam is, although its flanges are only 10 mm thick and 20 mm away from the far side of the plate. From the middle of each line where two triangles meet, the way is followed at right angles to each of the two faces, 2e-5 m beside the other one, to where the solid that came in through this face ends, if the other solid ends after it. How deep it is there is the distance to the nearest surface of the other solid, without what lies farther ahead. (At most 128 of these lines are looked at, spread evenly.) So a square column that is 1 mm too large on each side of its hole is `0.001 * sqrt(2)` m deep, at its corners. This is looked for at the middle of the corners of the common part and at places on the surface of each solid inside the other: corners, middles of the parts of sides that are inside, and middles between two places where a triangle meets the other solid, on at most 128 triangles of each, spread evenly. Of the triangles that are not among these, the corners inside the other solid and the middles between two meeting places are measured too, so a small part that reaches deep is not missed. Where an element has several parts, a surface of one that lies inside of another is not the surface of the element: a hole between four boxes is as narrow as one in a single solid. How far a place is from the surface is then the distance to the nearest place where the surface of a part is free, be it on a face or on a line where the free part of a face ends because another part meets it (exact to 2e-5 m). A width of less than 0.32 mm is not looked at.
  - When one of the meshes is not closed (some edge, with corners rounded to 1e-7 m, is used an odd number of times, and also not made up of shorter edges that lie on it), inside and outside mean little, and `overlap` is the smallest extent of the intersection of the AABBs.
  - Until v0.4.3 the tolerance was compared without the 1e-9 m, so that an overlap of exactly the tolerance was reported or not by rounding.
- **Clearance**: only if `clearance` is `Some(c)` with `c > 0`, and only for pairs where `meshes_intersect` is false. Report when `mesh_distance(a, b, c)` returns `Some((d, pa, pb))`: `distance = d`, `overlap = 0.0` (v0.5.0), `point` = midpoint of `pa` and `pb`.
- Pairs that intersect but are filtered out by the tolerance are not reported at all.
- Output: for two-set tests, `a` is the element taken from `set_a` (if both elements are in both sets, `a` is the smaller id); for single-set tests, `a < b`. Sorted by `(a, b)`. Identical results whatever the thread count.
- `triangles_intersect`: true if the two closed triangles share at least one point (touching counts). Handles coplanar triangles (2D overlap test) and degenerate triangles (segments or points) without panicking. Geometric epsilon 1e-9 m, a distance whatever the triangles' size: a point counts as on an edge line, or inside a triangle, when its distance to the line is within 1e-9 m (compare a 2D cross product divided by the edge length, never the raw cross product, which scales with the edge length) (v0.3.3).
- `triangle_distance`: the minimum distance between two triangles and a closest point on each (`0.0` if they intersect).
- `point_in_mesh`: parity of ray crossings from `p` along a fixed non-axis-aligned direction (for example `normalize([1.0, 0.3713, 0.1927])`), for closed meshes. Points on the surface may give either answer. (v0.5.0) An element is often made of several solids that overlap, or of the same solid twice; inside both, the number of crossings is even. So when it is even, and the crossings do not cancel by direction (into the mesh, out of it), and the mesh is *consistently oriented*, the point is inside. Consistently oriented means that, with vertices at equal coordinates taken as one (equal when each coordinate is rounded to a multiple of 1e-7 m, because corners that were computed one by one differ in the last digits; coordinates of 2^53 such steps and more are compared exactly), every edge is used as often in one direction as in the other by the triangles that have three different corners. A cavity, whose shell faces the other way, cancels and stays outside; a mesh with a hole or with faces turned the wrong way is judged by parity alone, as before. Like every free function here it is pure: it keeps no state between calls (no cache keyed on the mesh), so a mesh edited in place between calls is always seen as it now is.
- `meshes_intersect(a, b)`: some triangle of `a` intersects some triangle of `b`, or a vertex of `a` is inside `b`, or a vertex of `b` is inside `a` (containment). False if either mesh is empty.
- `mesh_distance(a, b, max)`: the minimum distance between the two surfaces and a closest point on each, if it is `< max`; otherwise `None`. Containment is not considered.
- Performance target: 20,000 axis-aligned boxes (12 triangles each) on a grid where about 5% touch or overlap a neighbour, single-set test, under 2 s in a release build on 4 cores. Use a broad phase (sort-and-sweep or a BVH on AABBs) and per-mesh triangle acceleration for large meshes. (v0.5.0) How deep a clash is takes longer to find out than that there is one, and the longer the finer the two solids are: the 13,213 clashes in a bundle of 250 rods that run into each other take 2 s with 16 sides to each rod, and 30 s with 100 sides, on 4 cores.

### Acceptance checklist (plumb-clash)

Overlapping boxes -> Hard; boxes sharing a face -> Hard with tolerance 0 and nothing with tolerance 0.01; a box inside another without surface contact -> Hard (containment); boxes 0.03 apart with clearance 0.05 -> Clearance with distance about 0.03, and nothing at 0.06; two-set and single-set semantics; pairs reported once; `ignore_pairs`; output order; `triangles_intersect` cases (crossing, coplanar overlapping, coplanar disjoint, touching at a vertex, parallel apart, degenerate); `triangle_distance` values; `point_in_mesh` inside and outside a box and a concave L-shaped prism; determinism.

---

## plumb-render: software rasterizer

```rust
pub use plumb_math::{Aabb, Mesh, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View { Top, Front, Right, Iso }

#[derive(Debug, Clone, Copy)]
pub struct RenderItem<'a> { pub mesh: &'a Mesh, pub color: [u8; 3], pub highlight: bool }

#[derive(Debug, Clone, PartialEq)]
pub struct RenderOptions {
    pub view: View,
    pub width: u32,
    pub height: u32,
    pub focus: Option<Aabb>,
    pub margin: f64,
    pub background: [u8; 3],
    pub edges: bool,
    pub dim_others: bool,
    pub own_highlight: bool,   // v0.5.0: a highlighted item is drawn in its own colour, not in HIGHLIGHT
}
impl Default for RenderOptions { /* view: Iso, width: 800, height: 600, focus: None, margin: 0.1, background: [255,255,255], edges: true, dim_others: false, own_highlight: false */ }

#[derive(Debug, Clone, PartialEq)]
pub struct Image { pub width: u32, pub height: u32, pub pixels: Vec<u8> }  // RGB, row-major, top row first
impl Image {
    pub fn new(width: u32, height: u32, background: [u8; 3]) -> Image;
    pub fn get(&self, x: u32, y: u32) -> [u8; 3];
    pub fn put(&mut self, x: u32, y: u32, c: [u8; 3]);
    pub fn to_png(&self) -> Vec<u8>;              // 8-bit RGB PNG
}

pub const HIGHLIGHT: [u8; 3] = [230, 40, 40];
pub const HIGHLIGHT_B: [u8; 3] = [40, 110, 230];   // v0.5.0: the second element of a clash
pub const LIGHT: Vec3 = [0.4, -0.5, 0.75];         // normalised before use

pub fn render(items: &[RenderItem], opts: &RenderOptions) -> Image;
pub fn render_with_boxes(items: &[RenderItem], boxes: &[RenderItem], opts: &RenderOptions) -> Image;   // v0.5.0: `boxes` are see-through
pub fn color_for_type(ifc_type: &str) -> [u8; 3];
```

### Camera (orthographic, right-handed world, z up)

| View | view direction d | screen right r | screen up u |
|---|---|---|---|
| Top | (0, 0, -1) | (1, 0, 0) | (0, 1, 0) |
| Front | (0, 1, 0) | (1, 0, 0) | (0, 0, 1) |
| Right | (-1, 0, 0) | (0, 1, 0) | (0, 0, 1) |
| Iso | normalize(-1, 1, -1) | normalize(1, 1, 0) | normalize(cross(r, d)) = normalize(-1, 1, 2) |

- Region R = `focus` if given, else the union of the AABBs of all non-empty item meshes. If R is empty, return a background-filled image.
- Project R's 8 corners: `pu = dot(p, r)`, `pv = dot(p, u)`. Let `w = max pu - min pu`, `h = max pv - min pv`, `s = max(w, h, 1e-9)`. Expand the rectangle by `margin * s` on every side. Uniform scale `k = min(width / (w + 2*margin*s), height / (h + 2*margin*s))`. With `(cu, cv)` the rectangle centre, a point maps to screen `x = (pu - cu) * k + width / 2`, `y = height / 2 - (pv - cv) * k`.
- A pixel (px, py) is covered by a triangle if its centre `(px + 0.5, py + 0.5)` lies inside or on the edge of the projected triangle. Depth = `dot(p, d)` (smaller is nearer), interpolated; a z-buffer keeps the nearest surface.
- Flat shading: with `n = normalize(triangle normal)` and `L = normalize(LIGHT)`, each channel is `round(c * (0.35 + 0.65 * |dot(n, L)|))` (two-sided), clamped to 0..=255, where `c` is the item colour, or `HIGHLIGHT` when `highlight` is true and `own_highlight` is not (v0.5.0).
- `dim_others`: if true, every non-highlighted item's shaded colour is blended as `round(0.3 * shaded + 0.7 * background)` per channel. (v0.5.0) A highlighted item also shows through the others: where the nearest highlighted surface of a pixel is hidden behind another item, the pixel is `round(0.6 * h + 0.4 * o)` per channel, with `h` the pixel that the highlighted items alone give (same camera) and `o` the pixel without this rule. Every other pixel is as without the rule. With `dim_others: false` a hidden item stays hidden.
- (v0.5.0) The two elements of a clash show through each other where one is inside the other. With `dim_others` and `own_highlight`, the highlighted items form two groups: those with the colour of the first highlighted item, and the others. Where the nearest surface of one group (`m`) lies behind the nearest surface of the other (`n`) and before the farthest surface of that other group, both seen in this pixel, `h` is `round(0.6 * m + 0.4 * n)` per channel, and the pixel is `h`, or the mix of `h` and `o` above when another item is in front. So the part of a duct inside a beam can be seen. An item that is only behind the other group stays hidden by it.
- `render_with_boxes(items, boxes, opts)` (v0.5.0) is for elements of which only the bounding box is known: these must not hide the shapes that are known. It is `render(items, opts)`, framed on `items` and `boxes` together (without `focus`), and then, in every pixel where the nearest surface of `boxes` is not behind the nearest surface of `items`, `round(0.3 * b + 0.7 * p)` per channel, with `b` the pixel that `boxes` alone give (same camera, with `edges`, never dimmed) and `p` the pixel before. Of boxes behind each other only the nearest shows. Without boxes it is `render(items, opts)`.
- `edges`: if true, draw crease edges (edges whose two triangles' normals differ by more than 30 degrees, or edges used by one triangle) in the shaded colour x 0.5, depth-tested with a small bias. With `edges: false` every covered pixel has exactly its fill colour.
- Degenerate triangles are skipped. Output is deterministic.
- `color_for_type` (canonical IFC names): IfcWall and IfcWallStandardCase (200,200,200); IfcSlab (170,170,170); IfcColumn (210,180,140); IfcBeam (205,170,125); IfcDoor (139,90,43); IfcWindow (135,206,235); IfcRoof (160,82,45); IfcStair and IfcStairFlight (190,190,160); IfcRailing (120,120,120); IfcDuctSegment and IfcDuctFitting (255,165,0); IfcPipeSegment and IfcPipeFitting (60,179,113); IfcCableCarrierSegment (218,112,214); IfcFurnishingElement and IfcFurniture (222,184,135); IfcSpace (173,216,230); IfcBuildingElementProxy (147,112,219); IfcCovering (220,220,200); IfcPlate (176,196,222); IfcMember (205,133,63). Any other name: FNV-1a 64-bit hash `h` of its bytes, colour `[80 + (h % 121), 80 + ((h >> 8) % 121), 80 + ((h >> 16) % 121)]`.

### Acceptance checklist (plumb-render)

Image size and background-only output for no items; a box seen from Top fills a centred region with the shaded colour of its top face; occlusion (the nearer of two boxes wins); view conventions (a box at +x shows on the right in Top and Front; at +z, higher in Front; at +y, higher in Top and right in Right); `focus` zooms in; highlight colour; `dim_others`; margin; PNG output decodes (png crate) to identical pixels; the `color_for_type` table and fallback; determinism.

v0.5.0: see-through boxes before, behind and on a solid one and over the background, many random ones against a reference, framing, no boxes; two colours of highlighted boxes inside, through, before and behind each other, and behind a wall, and many random ones against a reference; with `dim_others`, a highlighted box behind a wall, half behind it and in front of it; two highlighted boxes behind each other and behind a wall; many random boxes seen from Top against a reference computed box by box; `dim_others: false`, no highlighted item and only highlighted items are unchanged.

---

## plumb-edit: edits, transactions, undo

```rust
use plumb_step::{Entity, EntityId, StepFile};

#[derive(Debug, Clone, PartialEq, serde::Serialize)] // Deserialize by hand since v0.5.0
#[serde(untagged)]
pub enum PropertyValue { Bool(bool), Int(i64), Real(f64), Text(String) }

#[derive(Debug, Clone, PartialEq, serde::Serialize)] // Deserialize by hand since v0.4.3: strict JSON form
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EditOp {
    SetName { id: EntityId, value: Option<String> },
    SetDescription { id: EntityId, value: Option<String> },
    SetObjectType { id: EntityId, value: Option<String> },
    SetTag { id: EntityId, value: Option<String> },
    Move { id: EntityId, delta: [f64; 3] },
    SetProperty { id: EntityId, pset: String, name: String, value: PropertyValue },
    RemoveProperty { id: EntityId, pset: String, name: String },
    Delete { id: EntityId },
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Changeset { pub added: Vec<EntityId>, pub modified: Vec<EntityId>, pub removed: Vec<EntityId> }

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("entity #{0} not found")]
    NotFound(EntityId),
    #[error("entity #{0} has no GlobalId")]
    NotRooted(EntityId),
    #[error("entity #{0} has a GlobalId of {1} characters; an IFC GlobalId has 22")]
    BadGlobalId(EntityId, usize), // v0.4.2
    #[error("entity #{0} has no editable placement")]
    NoPlacement(EntityId),
    #[error("invalid edit: {0}")]
    Invalid(String),
}

pub struct Editor { /* private */ }
impl Editor {
    pub fn new(file: StepFile) -> Editor;
    pub fn file(&self) -> &StepFile;
    pub fn into_file(self) -> StepFile;
    pub fn apply(&mut self, ops: &[EditOp]) -> Result<Changeset, EditError>;
    pub fn undo(&mut self) -> Option<Changeset>;
    pub fn redo(&mut self) -> Option<Changeset>;
    pub fn can_undo(&self) -> bool;
    pub fn can_redo(&self) -> bool;
    pub fn undo_len(&self) -> usize;
    pub fn redo_len(&self) -> usize;
}
```

JSON forms: `{"op":"move","id":12,"delta":[1.0,0.0,0.0]}`, `{"op":"set_property","id":12,"pset":"Pset_WallCommon","name":"FireRating","value":"90"}`, `{"op":"set_name","id":12,"value":null}`. `PropertyValue` is untagged: JSON `true` -> Bool, `3` -> Int, `3.5` -> Real, `"x"` -> Text. (v0.5.0) Anything else is an error that says what is allowed (`expected text, a number, true or false as the value of a property`), and so is a whole number that does not fit into an `i64` (`<number> is too large for a whole number; give it as text`). (v0.4.3) Strict JSON form: `EditOp` implements `Deserialize` by hand, reading the same tagged object as before, with three rules. The value must be a JSON object (serde's derive also read an array such as `["move",12,[1.0,0.0,0.0]]`, tag first, then the fields in order). A key that is not a field of its op is an error whose message names it. The `value` of `set_name`, `set_description`, `set_object_type` and `set_tag` is required: `null` clears the attribute, and an op without `value` is an error (`missing field \`value\``). Before v0.4.3 a missing `value` cleared the attribute, so a misspelled `valeu` erased it. The Rust type and `Serialize` are unchanged (`None` is written as `"value":null`). A suggested shape: a private mirror enum with `#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]` whose text-op `value` fields use `#[serde(deserialize_with = ...)]` (required yet nullable), read through `deserialize_map` and `MapAccessDeserializer`.

### Semantics

- An op's target `id` must exist (`NotFound`). Argument 0 must be a String, otherwise `NotRooted` (for example `$` or a reference). Display (v0.5.0): `entity #<id> has no GlobalId, so it is no element; search prints the numbers of elements`. (v0.5.0) An entity of a type that can never have a GlobalId is `NotRooted` even when its first argument is a text of 22 characters, because a rename would overwrite its value: every type for which `plumb_ifc::starts_with_text` is true (see Type tables), such as IFCPROPERTYSINGLEVALUE, IFCMATERIAL or IFCSURFACESTYLE. A String whose length in characters is not 22 is `BadGlobalId(id, len)` (v0.4.2). Display: `entity #<id> has a GlobalId of <len> characters; an IFC GlobalId has 22`. Every op performs this check first, before any change, so a failing op leaves the file and history unchanged. Read paths (`query`, `render`, the element index) are not changed by this rule.
- `apply` is atomic: on `Err` the file and the history are unchanged (file equality, including `iter()` order; use `StepFile::position` and `insert_at` to put removed entities back in place). On `Ok` with a non-empty changeset the transaction is pushed onto the undo stack and the redo stack is cleared. A transaction whose changeset is empty records nothing (v0.4.2): every op was a no-op, for example a same-value `SetName`, a null over a null `SetDescription`, or a `Move` by `[0.0, 0.0, 0.0]`. In that case the file is restored to its state before the transaction (including `iter()` order), no undo step is pushed, the redo stack is kept, the GlobalId counter is not advanced, and `apply` returns `Ok` with the empty `Changeset`. An empty `ops` slice is the same case: `Ok` with the empty `Changeset`, nothing recorded (v0.4.2).
- `Changeset`: `added` = ids that did not exist before and exist after; `removed` = ids that existed before and not after; `modified` = ids that exist in both with different content. Each list sorted ascending; the lists are disjoint.
- `undo()` restores the state before the last transaction and returns the `Changeset` of that restoration (ids the transaction added appear in `removed`, and so on); `None` if nothing to undo. `redo()` re-applies the last undone transaction and returns its `Changeset`. After `undo` then `redo`, the file equals the state after the original `apply`.
- `SetName`/`SetDescription`/`SetObjectType`/`SetTag` write argument 2/3/4/7: `Some(s)` -> `String(s)`, `None` -> `Null`. `Invalid` if the entity has too few arguments.
- (v0.5.0) Argument 4 is not an object type, and argument 7 not a tag, in every entity: on a relationship or a property set, writing there would replace its references with text. So `SetObjectType` needs a type for which `is_product_type` is true, or IFCPROJECT; anything else is `Invalid("#<id> is an <canonical type name>, which has no object type")`. `SetTag` needs an element (`is_product_type` and neither `is_spatial_type` nor one of IFCANNOTATION, IFCGRID and IFCPROXY), or a type object: a type name that ends in `TYPE` or `STYLE`, does not start with `IFCREL` (IFCRELDEFINESBYTYPE), is not IFCTASKTYPE, IFCEVENTTYPE or IFCPROCEDURETYPE and does not end in `RESOURCETYPE`; anything else is `Invalid("#<id> is an <canonical type name>, which has no tag")`. These checks come after the checks of the entity and its GlobalId and before the one of the number of arguments.
- `Move { delta }`: P = the product's ObjectPlacement (arg 5), which must be an IFCLOCALPLACEMENT whose RelativePlacement (arg 1) is an IFCAXIS2PLACEMENT3D or IFCAXIS2PLACEMENT2D whose Location (arg 0) is an IFCCARTESIANPOINT; otherwise `NoPlacement`. P's RelativePlacement is pointed at a new axis placement (a copy of the old one) whose Location is a new IFCCARTESIANPOINT with coordinates = old + delta. Shared points and axis placements are never mutated. `delta` is in model units, in P's parent frame. (This is plumb-edit. `Session::apply` of plumb-core, and so everything that a user sees, takes metres along the axes of the model, and turns them into this.) For a 2D location, `delta[2]` must be 0 and the new point has 2 coordinates; otherwise `Invalid("entity #<id> has a 2D placement, so it can only move in the plane of that one; this move leads out of it")` (text of v0.5.0: whoever gives the move in the axes of the model has not given a `delta[2]`). A coordinate that would no longer be a finite number is `Invalid` (v0.5.0; it used to be written as 0). A `delta` of `[0.0, 0.0, 0.0]` is a no-op (v0.4.2): after the placement checks and the `delta[2]` check have passed, the op returns `Ok` without changing the file or journaling anything, so its transaction is empty and records nothing.
  - (v0.5.0) What belongs to the product goes along, wherever the file places it: relative to the product, to its storey or to nothing. Nothing else moves, also what is placed relative to P without belonging to the product. To a product belong its openings, projections and surface features (IFCRELVOIDSELEMENT, IFCRELPROJECTSELEMENT, IFCRELADHERESTOELEMENT), what fills an opening (IFCRELFILLSELEMENT), its parts (IFCRELAGGREGATES, IFCRELNESTS), its ports (IFCRELCONNECTSPORTTOELEMENT) and coverings (IFCRELCOVERSBLDGELEMENTS, IFCRELCOVERSSPACES), what is in it when it is a storey or a space (IFCRELCONTAINEDINSPATIALSTRUCTURE), and what belongs to those. A door or a window that moves takes along the opening that it is in, unless something that stays fills it too. Until v0.4.3 what was placed relative to P moved and nothing else, so the hole of a wall stayed where it was when the file placed it relative to the storey, and a neighbour that was placed relative to the wall moved too.
  - An element hangs from its own placement, from the one that this is relative to, and so on. Of these, the highest one that is the own placement of something that moves is changed, once for all that hang from it. `delta` is turned from P's parent frame into that of the placement that is changed (by `placement_transform`); a component that is no more than 1e-12 of the largest one of `delta` after that is 0. Something that goes along and whose placement cannot be changed is left as it is.
  - When something that stays hangs from one of the placements up to the one that is changed, these are copied for what moves (new ids), and what stays keeps the old ones. So a wall that shares its placement with another wall moves alone, with its own openings.
  - A storey also gives its height above the 0.00 of the building, in its Elevation (argument 9). When the product is an IFCBUILDINGSTOREY, `delta[2]` is added to it, and to that of each storey that is a part of it; one that is `$` stays so. When a building or a site moves, its storeys keep theirs. A sum that is not finite is `Invalid`, as for a coordinate.
- `SetProperty { pset, name, value }`: find the first IFCRELDEFINESBYPROPERTIES whose RelatedObjects contains `id` and whose RelatingPropertyDefinition is an IFCPROPERTYSET with Name == `pset` (exact).
  - If that relationship relates other objects too, first move this element onto a private copy: remove `id` from the old relationship's list, then create a copy of the property set (new GlobalId; its properties copied as new IFCPROPERTYSINGLEVALUE entities) and a new IFCRELDEFINESBYPROPERTIES relating only `id`.
  - In the (now private) set, find the IFCPROPERTYSINGLEVALUE with Name == `name` and replace its NominalValue (create a new property entity instead if that property is shared with another set). If absent, add a new IFCPROPERTYSINGLEVALUE(`name`, `$`, value, `$`) to HasProperties.
  - If no set matches, create IFCPROPERTYSET(new GlobalId, OwnerHistory = the element's arg 1, `pset`, `$`, (new property)) and IFCRELDEFINESBYPROPERTIES(new GlobalId, the same OwnerHistory, `$`, `$`, (#id), #set).
  - Value encoding: Bool -> `IFCBOOLEAN(.T.)`/`IFCBOOLEAN(.F.)`, Int -> `IFCINTEGER(n)`, Real -> `IFCREAL(x)`, Text -> `IFCLABEL('s')`. When replacing an existing typed value of the same kind (boolean enum, integer, real, or string), keep its type name, for example `IFCLENGTHMEASURE(2.5)` stays an IFCLENGTHMEASURE. An Int written over a real-valued type is stored as a Real.
  - New GlobalIds come from `plumb_ifc::new_global_id(seed)` with a seed derived deterministically from the file state (for example `next_id()` and a per-editor counter).
- Every entity an op creates gets the id `StepFile::add` would give it: `next_id()`, or the lowest free id once `next_id()` is beyond `MAX_ENTITY_ID`. So ops work next to the top of the id range, and the written file parses again (v0.3.4).
- `RemoveProperty`: like `SetProperty` (including the private copy) but removes the named property from the set; `Invalid` if the set or property does not exist.
- `Delete { id }`: an IFCPROJECT cannot be deleted, because every IFC file needs one: `Invalid("#<id> is the IfcProject, which every IFC file needs")` (v0.5.0). Otherwise remove the entity. Then for every entity that referenced it: remove the reference from any list argument that contains it; if that entity's type starts with `IFCREL` and one of those lists became empty, or if it referenced `id` directly (not inside a list), delete that relationship too (applying the same rule recursively); in a non-relationship entity, a direct reference becomes `$`. (v0.5.0) What only a deleted product used goes with it; until v0.4.3 it was left in place, so the file kept the shapes of everything that was deleted, and IFC checkers complained. Its openings (the IFCRELVOIDSELEMENT that name it, unless an opening voids another element too) are deleted with it, because IFC has no opening without its element; what fills them, a door or a window, stays. Then, starting from the placement (argument 5) and the representation (argument 6) of the products that are deleted, and from the property and quantity sets, material usages (IFCMATERIALLAYERSETUSAGE, IFCMATERIALPROFILESETUSAGE, ...TAPERING) and connection geometries that the removed relationships gave to them, every entity that nothing in the file refers to any more is removed, then what only that one referred to, and so on; entities that only refer to each other in a loop go too. An IFCSTYLEDITEM does not keep the item it colours: it goes with it, and so do styles that nothing else uses. A presentation layer (IFCPRESENTATIONLAYERASSIGNMENT, ...WITHSTYLE) does not keep its items either; it loses those that go, and goes itself when none is left. Never removed this way: an entity with a GlobalId that is no property or quantity set, the IFCPROJECT, unit assignments, owner histories, geometric representation contexts and subcontexts, and materials with their layers and sets, which are the project's library. A placement that another one is relative to stays, so what is placed relative to a deleted storey keeps its place; in an IFC2X3 file a checker can then note that this placement places no product (the inverse attribute PlacesObject asks for one). `Changeset::removed` lists everything that went, ascending. A batch reads the file once for all of its deletes, so 5,000 of them in a file of 280,000 entities take seconds, not minutes. A batch may also delete what an earlier delete of the same batch took along, such as the opening of a wall: that is done already, and no error. A reference wrapped in a typed parameter (for example `IFCLABEL(#12)`) counts as a reference: the typed value is removed from a list that contains it, and as a direct argument it becomes `$` (or deletes the relationship, by the rule above) (v0.3.3).

### Acceptance checklist (plumb-edit)

v0.4.3: an op given as a JSON array is an error; the JSON form of each set_* text op without `value` is an error naming `value`; with `null` it is `None` and with text `Some`; an unknown key on any op is an error naming it (`valeu`, `junk`, `force`, `unit`, `value` on `remove_property`, `Id`, `preview`); every op round-trips, `None` written as `"value":null`; an unknown op and a missing required field are still errors.

Each op; atomic rollback (a failing second op leaves the first unapplied); undo/redo exactness (entity equality) and redo cleared by a new apply; `Move` with a shared placement (copy-on-write), with what belongs to the product following, however the file places it, and with everything else staying (v0.5.0), and with shared points never mutated; `SetProperty` creating a set, updating, adding a property, copy-on-write of a shared set, keeping an existing value type; `RemoveProperty`; `Delete` cleaning lists and relationships; `Changeset` contents; JSON forms of `EditOp` and `PropertyValue`; errors (`NotFound`, `NotRooted`, `BadGlobalId`, `NoPlacement`, `Invalid`); a no-op transaction (empty changeset) records nothing and keeps redo, for each op kind that can be a no-op, and `Move` by `[0.0, 0.0, 0.0]` (v0.4.2); a moved 2D location gets a 2-coordinate point, also when the old point (malformed) had 3 (v0.4.2 review). The v0.4.1 tests that pinned the old rules (an undo step for every `Ok`, `NotRooted` for a GlobalId of the wrong length) are updated to the v0.4.2 rules: `spec.rs`, `spec_b.rs`, `impl_undo.rs`, `impl_random.rs` and `impl_malformed.rs` in `crates/plumb-edit/tests`.

---

## plumb-mcp: MCP stdio server

```rust
pub const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content { Text(String), Image { data_base64: String, mime_type: String } }

#[derive(Debug, Clone, PartialEq)]
pub struct ToolResult { pub content: Vec<Content>, pub is_error: bool }
impl ToolResult {
    pub fn text(s: impl Into<String>) -> ToolResult;   // one Text item, is_error false
    pub fn error(s: impl Into<String>) -> ToolResult;  // one Text item, is_error true
    pub fn to_json(&self) -> serde_json::Value;
}

pub trait ToolHandler {
    fn server_name(&self) -> String;
    fn server_version(&self) -> String;
    fn instructions(&self) -> Option<String> { None }
    fn tools(&self) -> Vec<ToolDef>;
    fn call(&mut self, name: &str, arguments: serde_json::Value) -> ToolResult;
}

pub struct Server<H: ToolHandler> { /* private */ }
impl<H: ToolHandler> Server<H> {
    pub fn new(handler: H) -> Server<H>;
    pub fn handler(&self) -> &H;
    pub fn handler_mut(&mut self) -> &mut H;
    pub fn handle_message(&mut self, line: &str) -> Option<String>;
    pub fn serve<R: std::io::BufRead, W: std::io::Write>(&mut self, reader: R, writer: W) -> std::io::Result<()>;
}
```

### Protocol

- (v0.5.0) `serve` skips a UTF-8 byte order mark (EF BB BF) at the very start of the input. Anywhere else it is part of the line, as before.
- Transport: newline-delimited JSON-RPC 2.0 messages. Responses are compact single-line JSON (`serde_json::to_string`).
- `handle_message(line)`: parse the line. Invalid JSON -> error -32700 with `id: null`. A JSON value that is not an object, lacks `"jsonrpc": "2.0"`, or has a non-string `method` -> -32600 (with the request id if present, else null). A message without an `id` member is a notification: it never gets a response (return `None`), whatever its method. A request (has `id`: number or string, echoed exactly) gets exactly one response. Integer ids in the i64 or u64 range are echoed digit for digit; a larger or fractional number is echoed as serde_json reads it (its nearest f64) (v0.3.3). (v0.4.3) `-0` is an integer in that range, so it is echoed as `-0`. serde_json reads it as the float -0.0, which it writes as `-0.0`, so the server takes the id's text from the message itself (serde_json's `raw_value` feature) when the id is that float; `-0.0`, `-0e0` and other numbers written with a fraction or an exponent are still echoed as serde_json reads them. A number beyond the f64 range, such as `1e309`, anywhere in a line makes the line invalid JSON for serde_json (RFC 8259 section 6 lets a parser limit the range of numbers), so the reply is -32700 with `id: null` even when the line has an id.
- Response shapes: `{"jsonrpc":"2.0","id":<id>,"result":<value>}` and `{"jsonrpc":"2.0","id":<id>,"error":{"code":<int>,"message":<string>}}`.
- Methods:
  - `initialize`: result `{"protocolVersion": v, "capabilities": {"tools": {"listChanged": false}}, "serverInfo": {"name": server_name(), "version": server_version()}}`, plus `"instructions"` when `instructions()` is `Some`. `v` = the client's `params.protocolVersion` if it is in `SUPPORTED_PROTOCOL_VERSIONS`, else `LATEST_PROTOCOL_VERSION`.
  - `ping`: result `{}`.
  - `tools/list`: result `{"tools": [ToolDef as JSON, ...]}` (no pagination).
  - `tools/call`: `params.name` (string, required) and `params.arguments` (object, optional, default `{}`). A missing or non-string name, or a name not in `tools()` -> error -32602. Otherwise the result is `handler.call(name, arguments).to_json()`.
  - Any other method -> error -32601.
  - Order of checks: -32700 and -32600 come first and are answered even when the message has no `id` (with `id: null`); the notification rule applies to valid messages only. In `tools/call`, `arguments` present but not an object -> -32602.
- `ToolResult::to_json()`: `{"content": [...], "isError": bool}`, where `Text(s)` -> `{"type":"text","text":s}` and `Image{..}` -> `{"type":"image","data":data_base64,"mimeType":mime_type}`.
- `serve`: read lines until EOF, skip blank lines, write each response followed by `\n`, and flush after each response.

### Acceptance checklist (plumb-mcp)

v0.4.3: the id `-0` is echoed as `-0` in a result, a -32601, a -32600 and a -32602 response; integer ids at the i64 and u64 limits are echoed digit for digit; `-0.0`, `1.5`, `1e3`, `-0e0` and integers beyond the i64 and u64 ranges are echoed as serde_json reads them; the string id `"-0"` is unchanged; a line holding `1e309` (as an argument or as the id) is answered -32700 with `id: null`.

`initialize` fields and version negotiation (supported and unsupported versions); notifications give no output (including unknown methods); `ping`; `tools/list`; `tools/call` success, tool error result, unknown tool (-32602), missing name (-32602), default arguments; invalid JSON (-32700, id null); invalid request (-32600); unknown method (-32601); string and number ids echoed; `serve` over several lines including blank lines; content JSON shapes.

---

## plumb-gen: synthetic IFC4 building

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct GenOptions {
    pub storeys: u32,
    pub bays_x: u32,
    pub bays_y: u32,
    pub bay_size: f64,
    pub storey_height: f64,
    pub ducts_per_storey: u32,
    pub clash_ducts: bool,
    pub millimetres: bool,
    pub seed: u64,
}
impl Default for GenOptions { /* storeys 3, bays_x 4, bays_y 3, bay_size 6.0, storey_height 3.5, ducts_per_storey 2, clash_ducts true, millimetres true, seed 1 */ }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenSummary {
    pub storeys: usize,
    pub columns: usize,
    pub beams: usize,
    pub slabs: usize,
    pub walls: usize,
    pub doors: usize,
    pub ducts: usize,
    pub expected_duct_beam_clashes: usize,
    pub entities: usize,
}

pub fn generate(opts: &GenOptions) -> (String, GenSummary);
```

### Model (lengths in metres; written x1000 when `millimetres` is true)

Let `X = bays_x * bay_size`, `Y = bays_y * bay_size`, `H = storey_height`, grid lines `x_i = i * bay_size` (i = 0..=bays_x) and `y_j = j * bay_size` (j = 0..=bays_y). Storey k (0-based) has elevation `z_k = k * H`. Element boxes below are given as world-space ranges.

- Spatial structure: one IfcProject (units: length METRE, with prefix MILLI when `millimetres`, plus SQUARE_METRE area and CUBIC_METRE volume units; a 3D IfcGeometricRepresentationContext 'Model' with precision 1.E-5 and a 'Body' IfcGeometricRepresentationSubContext); one IfcSite; one IfcBuilding; one IfcBuildingStorey per storey named `Level {k+1}` with Elevation `z_k` (model units). IfcRelAggregates project->site, site->building, building->storeys. One IfcRelContainedInSpatialStructure per storey listing every element of that storey. Opening elements are not listed there: each is related to its wall only through IfcRelVoidsElement (its placement is relative to the storey, like every element's).
- Slab (one per storey, IfcSlab, PredefinedType .FLOOR., Name `Slab L{k+1}`): x in [-0.4, X+0.4], y in [-0.4, Y+0.4], z in [z_k - 0.25, z_k].
- Columns (IfcColumn, Name `C-L{k+1}-{i}-{j}`) at every grid intersection: x in [x_i - 0.2, x_i + 0.2], y in [y_j - 0.2, y_j + 0.2], z in [z_k, z_k + H - 0.75].
- Beams (IfcBeam, Name `B-L{k+1}-{n}` with n counting from 1 per storey) on every grid segment between adjacent intersections, between column faces. Along x on line y_j: x in [x_i + 0.2, x_{i+1} - 0.2], y in [y_j - 0.15, y_j + 0.15]. Along y on line x_i: x in [x_i - 0.15, x_i + 0.15], y in [y_j + 0.2, y_{j+1} - 0.2]. All beams: z in [z_k + H - 0.75, z_k + H - 0.25].
- Walls (IfcWall, PredefinedType .STANDARD., Names `W-L{k+1}-S`, `-N`, `-W`, `-E`), z in [z_k, z_k + H - 0.25]: S: x in [-0.4, X+0.4], y in [-0.4, -0.2]; N: x in [-0.4, X+0.4], y in [Y+0.2, Y+0.4]; W: x in [-0.4, -0.2], y in [-0.2, Y+0.2]; E: x in [X+0.2, X+0.4], y in [-0.2, Y+0.2].
- Door (IfcDoor, Name `D-L{k+1}`, OverallHeight 2.1, OverallWidth 0.9, PredefinedType .DOOR., OperationType .SINGLE_SWING_LEFT.) in the south wall: x in [bay_size/2 - 0.45, bay_size/2 + 0.45], y in [-0.4, -0.2], z in [z_k, z_k + 2.1]. An IfcOpeningElement (PredefinedType .OPENING.) with the same box, IfcRelVoidsElement(wall S, opening) and IfcRelFillsElement(opening, door).
- Ducts (IfcDuctSegment, PredefinedType .RIGIDSEGMENT., Name `Duct L{k+1}-{d+1}`), d = 0..ducts_per_storey: x in [0.5, X - 0.5], y centre `y_d = (j + 0.5) * bay_size + 0.6 * (d / bays_y)` (integer division) where `j = d % bays_y`, y in [y_d - 0.2, y_d + 0.2]. If `clash_ducts` and d is even: z in [z_k + H - 0.65, z_k + H - 0.35] (inside the beam depth, so the duct hits every y-direction beam on the inner lines x_1..x_{bays_x-1}). Otherwise z in [z_k + H - 1.15, z_k + H - 0.85] (0.10 below the beams).
- Geometry: each element has an IfcLocalPlacement relative to its storey's placement (storey -> building -> site, all at the origin except the storey at z_k), located at the box's minimum corner relative to the storey, with a 'Body' IfcShapeRepresentation (RepresentationType 'SweptSolid') holding one IfcExtrudedAreaSolid: an IfcRectangleProfileDef (.AREA.) of the box's x and y size, its Position centring it at (dx/2, dy/2), extruded along (0,0,1) by the box's z size.
- Property sets (one IfcRelDefinesByProperties per element): walls `Pset_WallCommon` {IsExternal: IFCBOOLEAN(.T.), FireRating: IFCLABEL('60')}; columns `Pset_ColumnCommon` {LoadBearing: IFCBOOLEAN(.T.)}; ducts `Pset_DuctSegmentCommon` {Reference: IFCIDENTIFIER('DUCT-L{k+1}-{d+1}')}.
- OwnerHistory is `$` on every rooted entity (allowed in IFC4). GlobalIds: `plumb_ifc::new_global_id(seed * 1_000_003 + entity_id)`. Entity ids are sequential from 1. Header: FILE_DESCRIPTION(('ViewDefinition [DesignTransferView]'),'2;1'), FILE_NAME with name 'plumb-gen.ifc' and originating system 'plumb-gen', FILE_SCHEMA(('IFC4')).
- `GenSummary`: storeys = storeys; columns = storeys x (bays_x+1)(bays_y+1); beams = storeys x (bays_x(bays_y+1) + bays_y(bays_x+1)); slabs = storeys; walls = 4 x storeys; doors = storeys; ducts = storeys x ducts_per_storey; expected_duct_beam_clashes = the pairs of a duct and a beam whose boxes overlap or touch if `clash_ducts`, else 0 (v0.5.0; it was storeys x ceil(ducts_per_storey / 2) x (bays_x - 1), which is the same with the default options, but wrong with many ducts in few bays); entities = the number of DATA instances written. Counts use saturating arithmetic, so no options overflow (v0.3.3).
- IFC4 attribute counts that must be respected: IfcProject 9; IfcSite 14; IfcBuilding 12; IfcBuildingStorey 10; IfcWall, IfcSlab, IfcColumn, IfcBeam, IfcDuctSegment, IfcOpeningElement 9; IfcDoor 13 (GlobalId, OwnerHistory, Name, Description, ObjectType, ObjectPlacement, Representation, Tag, OverallHeight, OverallWidth, PredefinedType, OperationType, UserDefinedOperationType); IfcRelAggregates, IfcRelContainedInSpatialStructure, IfcRelVoidsElement, IfcRelFillsElement, IfcRelDefinesByProperties 6; IfcPropertySet 5; IfcPropertySingleValue 4; IfcUnitAssignment 1; IfcSIUnit 4; IfcGeometricRepresentationContext 6; IfcGeometricRepresentationSubContext 10; IfcLocalPlacement 2; IfcAxis2Placement3D 3; IfcAxis2Placement2D 2; IfcCartesianPoint 1; IfcDirection 1; IfcProductDefinitionShape 3; IfcShapeRepresentation 4; IfcExtrudedAreaSolid 4; IfcRectangleProfileDef 5.
- Performance: 100 storeys of 10 x 10 bays in under 2 s (release).

### Acceptance checklist (plumb-gen)

Header and schema; `GenSummary` counts for several option sets; the number of `=IFCCOLUMN(` (etc.) instances matches the summary; attribute counts of each entity type; metres vs millimetres unit and coordinate scaling; determinism and seed dependence of GlobalIds; every GlobalId unique and 22 characters; ids sequential; the `clash_ducts` z ranges; `entities` equals the number of `#n=` lines.

---

## plumb-rvt: Revit files through rvt-rs (v0.4)

plumb reads Revit files with the `rvt` crate (rvt-rs, Apache-2.0, exactly 0.29.0). rvt-rs reads a Revit file into an IFC4 model; plumb-rvt writes that model as IFC4 STEP text in memory, and plumb-core parses the text like any IFC file. Revit gives each element's ElementId as its IFC `Tag`, and rvt-rs does the same, with Revit's own GlobalIds.

```rust
#![forbid(unsafe_code)]

/// The signature of an OLE compound file, the container of every Revit file.
pub const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// The reader plumb-rvt is built on.
pub const READER: &str = "rvt-rs 0.29.0";

#[derive(Debug, thiserror::Error)]
pub enum RvtError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("not a Revit file")]
    NotRevit,
    #[error("cannot read the Revit file: {0}")]
    Read(String),                          // rvt-rs failed or panicked (v0.4.2), or a Revit-named file is neither a compound file nor IFC text (v0.4.2, plumb-core `open`)
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RevitSource {
    pub version: Option<u32>,              // Revit release from BasicFileInfo, e.g. 2024
    pub build: Option<String>,             // BasicFileInfo build, e.g. "20230308_1635(x64)"
    pub reader: String,                    // READER
    pub partial: bool,                     // the import is incomplete: rvt-rs could not read every stream whole, or BasicFileInfo could not be read (v0.4.1), or the CFB directory has an unreachable allocated entry, a reachable stream larger than the file or two streams that start at the same sector (v0.5.0), or could not be checked (v0.4.2)
    pub notes: Vec<String>,                // v0.4.2: the BasicFileInfo notes, then what rvt-rs reported while reading, then the streams it could not read whole, then those that are damaged, missing or empty (v0.5.0), then the CFB directory notes; a partial import has at least one note
}

#[derive(Debug, Clone, PartialEq)]
pub struct RevitImport {
    pub step: Vec<u8>,                     // IFC4 STEP text
    pub source: RevitSource,
}

pub fn is_revit(bytes: &[u8]) -> bool;
pub fn has_revit_streams(bytes: &[u8]) -> bool;                             // v0.5.0
pub fn import_bytes(bytes: Vec<u8>) -> Result<RevitImport, RvtError>;
pub fn import_path(path: impl AsRef<std::path::Path>) -> Result<RevitImport, RvtError>;
pub fn quiet_guarded_panics();                                              // v0.4.2
#[doc(hidden)]
pub fn guard_for_tests<T>(f: impl FnOnce() -> T) -> Result<T, RvtError>;   // v0.4.2
```

### Semantics

- `is_revit(bytes)`: `bytes` starts with `CFB_MAGIC`. Other compound files (old Office documents) pass too; importing one fails with `Read`.
- `has_revit_streams(bytes)` (v0.5.0): the directory of the compound file has an entry named `BasicFileInfo`, `RevitPreview4.0`, `TransmissionData`, `PartAtom` or `Partitions`. It looks at the bytes only, for a quick answer to whether this can be a Revit file.
- `import_bytes(bytes)`: `NotRevit` when `!is_revit(&bytes)`. Otherwise, in this order:
  1. `rvt::RevitFile::open_bytes(bytes)`; (v0.5.0) for a file of more than 256 MiB `open_bytes_with_limits` with the default limits, but a `max_stream_bytes` of the length of the file. By default rvt-rs reads no stream of more than 256 MiB, and the main partition of a large project is longer; without it the model has no elements. No stream is longer than the file, which is in memory already;
  2. `basic_file_info()` on that file: when it succeeds, `version` is its `version` when non-zero (else `None`) and `build` is its `build` (v0.4.2: when the build holds a character for which `char::is_control` is true, `version` and `build` are both `None`, since the version may have been read from the same damaged text); when it fails (v0.4.2: a panic in this call included, see the guard), both are `None` and the import goes on;
  3. `rvt::ifc::run_export(&mut file, &rvt::ifc::ExportOptions::default())`;
  4. the Revit file is dropped, then `rvt::ifc::step_writer::write_step_to(&run.model, &StepOptions { timestamp: Some(0) }, &mut step)` writes the STEP text into a `Vec<u8>`.

  `reader` is `READER`. `partial` (v0.4.2) is `true` when `run.diagnostics.is_partial()`, when step 2 failed (v0.4.1: the file's basic information could not be read, so the import is incomplete), when the directory check below finds anything or cannot run, when the damage check below finds a damaged, a missing or an empty stream (v0.5.0), or when `run.notes` has one of a step that rvt-rs left out because of an error (`ExportNote::skipped()`, v0.5.0), such as `saved graphics not read, bodies unchanged: <error>`; a version of 0, a missing build and a build with a control character do not make the import partial, because the model itself was read. `notes` (v0.4.2) is, in this order:
  - (a) the notes of step 2: when step 2 failed, exactly `BasicFileInfo could not be read (<error>), so the Revit version and build are unknown`, where `<error>` is the error's `Display` text, or `rvt-rs panicked: <payload>` for a panic (see the guard), with each `\n` and `\r` replaced by a space; otherwise, when the build held a control character, `BasicFileInfo build tag holds a control character, so the version and build are unknown`; otherwise, when `version` is `None`, `BasicFileInfo gives no version, so the Revit release is unknown`, then, when `build` is `None`, `BasicFileInfo has no build tag, so the build is unknown`;
  - (b) `run.notes`, each formatted with `Display`, in order;
  - (c) `run.unread`, the streams a resource limit kept from being read whole, each formatted with `Display` (rvt-rs's `UnreadStream` text), in order;
  - (d) the notes of the damage check (v0.5.0), without those for the streams of (c), first on the damaged streams, then on the missing ones;
  - (e) the directory notes, in entry-id order;
  - (f) when `partial` is true and the list is still empty, `rvt-rs reported the import as partial without a reason` (it cannot happen with rvt-rs 0.29.0, where `is_partial()` implies a non-empty `run.unread`).

  So a partial import always has at least one note. rvt-rs's work-budget stops are not partial in rvt-rs and are not in `notes` (a known gap of v0.4.2). An error in step 1, 3 or 4 is `Read` with the error's `Display` text. (v0.5.0) When step 1 fails for a file that was cut off, as by a download that broke off, the text is `the file is not complete: it has <n> bytes, but should have <m> or more; copy or download it again (<error>)`. It was cut off when it ends before the end of the last sector that is in use by its FAT, or inside of the FAT or the DIFAT; `<m>` is the end of that sector, as far as the part of the FAT that is there tells. This is not said when the FAT makes no sense: two sectors go on with the same one, one is out of the range of the FAT (whose length only the header tells when the DIFAT is cut off), or a sector of the FAT is listed twice. (When only a part of the last sector is missing, and it is one of a stream, step 1 opens the file, and the damage check tells the stream when more than what fills the sector is lost.) A partial read is not an error. (v0.4.2) Each of the four rvt-rs calls above runs under the guard below: a panic inside one of them is `Read`, as described there, except in step 2, where it is the failure of step 2.
- The STEP text is byte for byte what `SOURCE_DATE_EPOCH=0 rvt-ifc <file> -o <out>` (rvt-rs 0.29.0, no other options) writes, with `--allow-partial` added for a partial read, and (v0.5.0) `--max-stream-bytes <length of the file>` for a file of more than 256 MiB. The fixed timestamp makes it deterministic.
- `import_path(path)` reads the whole file (`Io` on failure) and calls `import_bytes`.
- Directory check (v0.4.2): `import_bytes` runs this check on `bytes` before step 1, with plumb-rvt's own code and no new dependency. It only reads. The header gives the sector shift at byte 0x1E, which must be 9 or 12; sector `n` starts at byte `(n + 1) * 2^shift`. The directory's first sector is the 32-bit word at 0x30; the FAT sectors are the words of the 109-entry DIFAT at 0x4C, where every word after the first 0xFFFFFFFF counts as 0xFFFFFFFF (`cfb` stops reading the header there), followed by those of the DIFAT sectors (each holds `2^shift / 4 - 1` FAT sector numbers, then the next DIFAT sector). Each chain is followed through the FAT, every sector at most once; a FAT word that names a regular sector (at most 0xFFFFFFFA) beyond the end of the file ends the chain, as `cfb` makes it when it opens the file. The directory is a list of 128-byte entries; entry 0 is the root and must have object type 5. An entry is *allocated* when its object type (byte 0x42) is not 0. The *reachable* entries are those visited from the root by starting at the root's child word (0x4C of entry 0) and, for each visited entry, following its left sibling word (0x44), right sibling word (0x48) and child word (0x4C); 0xFFFFFFFF is no link, a link to an entry beyond the directory is no link, and each entry is visited once (this is the walk of `cfb`'s `walk()`, with which rvt-rs lists the streams it reads; `cfb` also opens by name an entry reached only through the root's own sibling words, which MS-CFB requires to be 0xFFFFFFFF, and the check notes such an entry as not reachable). The stream size of an entry is the 64-bit word at 0x78, of which only the low 32 bits count in a file with sector shift 9 (MS-CFB 2.6.3; `cfb` does the same). The findings are taken in entry-id order, at most one per entry: (a) an allocated entry other than the root that is not reachable gives the note `directory entry <id> <name> (<kind>) is allocated but not reachable from the root entry, so it is not read`, where `<name>` is the entry's name decoded from UTF-16LE and quoted as Rust's `{:?}` quotes a string, and `<kind>` is `storage` for object type 1, `stream` for 2 and `object type <t>` otherwise; (b) a reachable stream whose size is larger than the file's length in bytes gives the note `directory entry <id> <name> (stream) declares <size> bytes, more than the file's <len> bytes, so the directory entry is corrupt and the stream is not read`; (c, v0.5.0) a reachable stream that is not empty and starts at the same sector (the 32-bit word at 0x74) as one with a lower id, both of 4,096 bytes or more or both shorter, gives the note `directory entry <id> <name> (stream) starts at the same sector as directory entry <other id> <other name>, so one of them is corrupt and has the content of the other`. Any finding makes the import partial. If the check cannot run (a shift other than 9 or 12, a sector or chain beyond the end of the file, a FAT chain that loops, or an entry 0 that is not the root), the import is partial and the one directory note is `the CFB directory could not be checked for unreachable entries: <reason>`, where `<reason>` says which of these it is. The check never panics, and it does not change the STEP text.
- Damage check (v0.5.0): the streams that hold the model (`Partitions/<n>`, and those for which rvt-rs's `is_checksum_paged_stream` is true) are rows of gzip members, each followed by the CRC-32 and the length of its content. rvt-rs passes over a member that it cannot inflate, some of its readers stop at the first one, and it takes a stream that it cannot read for one that is not there, all without a word. So a file that lost a block on its way comes out as a smaller model. Between steps 2 and 3, under the guard, plumb-rvt goes through the members of each of these streams, as rvt-rs inflates them, which keeps them for the export.
  - A member is *whole* when the 8 bytes after it are the CRC-32 and the length of its content; what starts inside of a whole one is none. The bytes before the first whole member, between two of them and after the last one are the *holes* of the stream.
  - In a partition the holes are rows of markers: a 16-bit tag and values, all little-endian. The tag is the number of a class in the schema that the file holds (`schema_classes()`), so each release has others.
    - `SegmentMarker` stands in front of a member. It has 32-bit flags (1: the member goes on with the one before, 2: the next one goes on with it, and higher bits that are never all 0), and in 32 bits each the number of records in the member, the length of the member and 8 more, and the length of the bodies of these records together, then the kind of the records in 64 bits. With 0 for the first four and no more values, it has no member and ends a part of the partition.
    - `SegmentCheckback` stands behind a member and has the length that stands in the marker in front of it.
    - `ContentMarker` starts a part: 0 and a count, or for a part with a key 0xFFFFFFFF, the tag of `ContentKey`, a count and 16 bytes. With 0 and 0xFFFFFFFF the partition ends, and what follows is not looked at.
    - `SignatureMarker` has a length, so many bytes, a number and twice so many bytes. Up to Revit 2017 there is no such class.
  - Members that go on in each other are a *group*, and so is each other member. Its content is a row of records: a header that ends with the length of the body, the body, and this length once more. In the kind 101 the header has 8 bytes, in the kinds 102 and 103 it has 12, and from Revit 2024 on (`layout_release()`) 4 more, because an id has 8 bytes there. A group is *like its markers* when all of them give the same one of these three kinds, and it has as many records as they add up to, with bodies as long as they add up to (up to Revit 2017 they count 4 bytes more for each record). In a part, each version of an element has one record of each kind, so there are as many of one kind as of another. (rvt-rs describes markers and records in its unstable modules `research::native_segments` and `research::native_document`. 85 sound files of the releases 2015 to 2027, with 92,970 members in 86,100 groups, have no exception.)
  - *Lost* are the holes that hold a member which is not whole; those that are longer than 4,096 bytes (the sound files have at most 988 there); and in a partition, when the schema names the classes above, those at which rvt-rs's readers would stop, or behind which they would leave something out:
    - The markers are out of order: they have the tag of no such class, do not lead from the end of the one member to the start of the next, give another length than the members have, or flags that do not go with those of the member before, or there is more than their own markers between two members of a group.
    - The hole is in front of the first member of a group that is not like its markers, or a part starts in it that has not as many records of one kind as of another, although nothing else of the part is lost. This does not count when half of all groups or more are not like their markers, because then the records have a layout that is not known here.

    All of a stream without a whole member is lost, when another stream has one. When no member of any stream is whole, the file was written without these checksums, and there is nothing to go by.
  - A stream with lost bytes makes the import `partial`, with the note `<stream> is damaged: <lost> of its <size> bytes cannot be read, so elements may be missing or wrong`, where `<size>` is its length without the checksums of its pages. A stream that cannot be read at all, because the file ends before it or its sectors do not fit together, gives `<stream> is damaged: it cannot be read, so elements may be missing or wrong`; one that a limit of rvt-rs keeps from being read is in `run.unread` already. When all that is lost was cut out from the end of a whole member on, there are no bytes to count, and the note is `<stream> is damaged: a part of it is missing, so elements may be missing or wrong`. A panic in the check is left to the export, which reads the same streams.
  - A file of Revit 2015 or later (`layout_release()`) has `Formats/Latest`, `Global/ContentDocuments`, `Global/DocumentIncrementTable`, `Global/ElemTable`, `Global/History`, `Global/Latest`, `Global/PartitionTable` and each partition with elements. Which these are says `Global/DocumentIncrementTable`: a 16-bit tag, a 32-bit number of rows and the rows, then the number and the same rows once more. Row n belongs to `Partitions/<n>`. It has the number of its versions, each with 32 bits for a cause and 32 for how many elements the partition had, the last one those that it has; then a 32-bit number, twice so many bytes, and 77 bytes. When the two copies differ or the table has another layout, it names none. A stream that is not there gives the note `<stream> is missing from the file, so elements may be missing or wrong`, and one of 0 bytes `<stream> is empty, so elements may be missing or wrong`, in this order, and either makes the import `partial`. A partition of 0 bytes that the table does not name gives the same note, after the others: Revit writes markers into one without elements too. Streams may be empty in a file whose table names no partition and whose partitions are all empty. When the directory check has a note, there are none of these: it names the streams that are not reached.
  - Not checked is what does not change the model: the counts of elements in the markers of the parts, their keys, the signatures and the checksums of the pages. (All of them changed at once give the same model in six projects of the releases 2015 to 2027.) Nor is it noticed when two partitions have changed places: their elements then have the other one's name in `SourceStream`, and nothing else is different.
  - The other streams are not checked either: `BasicFileInfo` (version and build) and `PartAtom` (the name and the materials of a family) have no checksums. Damage there can change a name or leave out a material without a note.
- plumb-rvt itself never panics on malformed input, the directory check included. (v0.4.2) It catches panics inside rvt-rs with the guard below, so none escapes `import_bytes` or `import_path`.
- (v0.4.2) The guard. Every rvt-rs call in `import_bytes` (steps 1 to 4) runs through a private function that increments this thread's counter of running guards (a `thread_local!` counter), calls `std::panic::catch_unwind` on the call wrapped in `AssertUnwindSafe`, decrements the counter, and maps the result. An `Err` of the call becomes `RvtError::Read` with its `Display` text, as before. A panic becomes `RvtError::Read(text)` where `text` is `rvt-rs panicked: ` followed by the payload: a `&str` or `String` payload verbatim with each `\n` and `\r` replaced by a space; any other payload gives `a payload that is not text`. A panic ends the import at once and no partial result is returned, except in step 2, where it is the failure of step 2 (`version` and `build` `None`, `partial` true, and the step-2 note with `<error>` = `rvt-rs panicked: <payload>`). Unwinding is required: the workspace must not set `panic = "abort"`, which would make the guard inert.
- (v0.4.2) `quiet_guarded_panics()` installs, once per process, a panic hook that writes nothing for a panic on a thread whose counter of running guards is above zero, and otherwise calls the hook that was installed before it. `plumb` calls it first thing in `main`. Library callers may call it; plumb-rvt and plumb-core do not.
- (v0.4.2) `guard_for_tests(f)` runs `f` through the same guard and returns `Ok` of its value, or the `Read` error a panic in `f` would make. It exists for acceptance tests; it is `#[doc(hidden)]` and not part of the import API.

### Acceptance checklist (plumb-rvt)

`is_revit` on `CFB_MAGIC` alone, on IFC text, on an empty slice and on the first 7 bytes of `CFB_MAGIC`; `NotRevit` for IFC bytes; `Read` for `CFB_MAGIC` followed by garbage; `fixtures/rvt/synthetic-2024.rvt` imports to exactly the bytes of `fixtures/rvt/synthetic-2024.ifc` with `version == Some(2024)`, `build == Some("20230101_0000(x64)")`, `reader == READER`, `partial == false` and no notes, through both `import_path` and `import_bytes`; `import_path` of a missing file is `Io`. v0.4.1: the first 16448 bytes of `fixtures/rvt/synthetic-2024.rvt` (cut inside its BasicFileInfo stream) import without error, with `partial == true`, `version == None`, `build == None`, at least one note, and STEP text equal to `fixtures/rvt/synthetic-2024-cut16448.ifc` (what `SOURCE_DATE_EPOCH=0 rvt-ifc` writes for the cut file). v0.4.2, with byte offsets of `fixtures/rvt/synthetic-2024.rvt` (4096-byte sectors, directory entry `n` at byte `8192 + 128 * n`, BasicFileInfo byte `k` at file byte `16384 + k`): the cut file's first note starts with `BasicFileInfo could not be read (` and ends with `), so the Revit version and build are unknown`. BasicFileInfo bytes 12 to 15 zeroed: `version == Some(2024)`, `build == None`, `partial == false`, the single note `BasicFileInfo has no build tag, so the build is unknown`; the same for BasicFileInfo bytes 20 to 21 zeroed and for bytes 12 to 229 zeroed. The text `  Build: 2023`, a NUL, then `101_0000(x64)` written in UTF-16LE from BasicFileInfo byte 8 (the rest of the stream zero): `version == None`, `build == None`, `partial == false` and the control-character note. The 8-byte stream size at byte 9080, 9720 or 9976 (`Formats/Latest`, `Global/Latest`, `PartAtom`) set to `ff ff ff ff 00 00 00 00`: `partial == true`, a note naming that stream with `is larger than the stream limit`, and the directory note for its entry. Bytes 8388 to 8391 (the left sibling of entry 1) set to `ff ff ff ff`: `partial == true`, `version == Some(2024)` and exactly seven notes, the directory notes of entries 2, 7, 8, 9, 10, 11 and 12 in that order. Bytes 9080 to 9087 set to `00 00 00 00 ff ff ff ff`: `partial == true` and exactly two notes, the rvt-rs note for `Formats/Latest`, then the directory note for entry 6. Bytes 12228 to 12231 (the left sibling of free entry 31) set to `02 00 00 00`: `partial == false`, no notes. Bytes 128 to 131 (header DIFAT word 13, after the first `ff ff ff ff`) set to `ff ff ff 7f`, and, separately, bytes 4100 to 4103 (the FAT word of the directory sector) set to `00 01 00 00` (sector 256, beyond the file): `partial == false`, no notes and the fixture's STEP text, because `cfb` reads both files whole. Bytes 4100 to 4103 set to `ff ff ff ff`: `Err(Read)` (a free sector inside the directory chain; `cfb` refuses the file). The whole fixture stays `partial == false` with no notes. The guard: `guard_for_tests` maps a `&str` panic, a `String` panic with a newline and a non-text payload to the texts above, and returns `Ok` for a call that does not panic; a panic inside `guard_for_tests` with `quiet_guarded_panics` installed writes nothing to stderr.

---

## plumb-core: the Session (v0.2)

```rust
use plumb_step::{EntityId, StepFile};
pub use plumb_clash::ClashKind;
pub use plumb_edit::{Changeset, EditOp, PropertyValue};
pub use plumb_ifc::{ElementInfo, IfcIndex, PropValue, PropertyFilter, PropertySet, Query, StoreyInfo};
pub use plumb_math::{Aabb, Mesh};
pub use plumb_render::{Image, View};
pub use plumb_rvt::RevitSource;           // v0.4

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    Step(#[from] plumb_step::StepError),
    #[error(transparent)]
    Edit(#[from] plumb_edit::EditError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Revit(#[from] plumb_rvt::RvtError),    // v0.4
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ElementRow {
    pub id: EntityId,
    pub global_id: String,
    pub ifc_type: String,
    pub name: Option<String>,
    pub storey: Option<String>,            // name of ElementInfo::storey, if that storey has a name
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ElementDetails {
    #[serde(flatten)]
    pub row: ElementRow,
    pub description: Option<String>,       // v0.5.0: argument 3 of the entity, what set_description changes
    pub object_type: Option<String>,
    pub tag: Option<String>,
    pub container: Option<EntityId>,
    pub property_sets: Vec<PropertySet>,
    pub materials: Vec<Material>,          // v0.5.0: index().materials(), thickness in metres; not serialized when empty
    pub size: Option<Size>,                // v0.5.0: index().overall_size() in metres; not serialized when None
    pub host: Option<ElementRow>,          // v0.5.0: the row of index().host(); not serialized when None
    pub parts: usize,                      // v0.5.0: how many parts stand for it when it has no mesh (see "Parts"); not serialized when 0
    pub bounds: Option<Aabb>,              // AABB of the element's mesh, metres; or (v0.5.0) of the parts that stand for it
    pub box_shape: bool,                   // v0.5.0: index().is_box_shape(id); not serialized when false
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Size { pub width: f64, pub height: f64 }   // v0.5.0

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ModelSummary {
    pub path: Option<String>,
    pub source: Option<RevitSource>,       // v0.4: Session::source(), cloned; None for IFC
    pub project: Option<String>,           // v0.5.0: index().project_name(); not serialized when None
    pub schema: String,
    pub entities: usize,                   // file().len()
    pub elements: usize,                   // index().elements().len()
    pub box_shapes: usize,                 // v0.5.0: index().box_shapes(); not serialized when 0
    pub spatial: usize,                    // index().spatial().len()
    pub length_unit_scale: f64,
    pub storeys: Vec<StoreyInfo>,          // index().storeys(), but elevations in metres (v0.5.0; in model units until v0.4.3)
    pub counts_by_type: Vec<(String, usize)>,
    pub bounds: Option<Aabb>,              // Session::bounds()
    pub undo_depth: usize,
    pub redo_depth: usize,
    pub hints: Vec<String>,                // v0.5.0: see "Hints"
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)] // Deserialize by hand since v0.4.3: strict JSON form, as Query
pub struct ClashSpec {
    #[serde(default)]
    pub a: Query,
    #[serde(default)]
    pub b: Option<Query>,
    #[serde(default)]
    pub tolerance: f64,
    #[serde(default)]
    pub clearance: Option<f64>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ClashRow { pub a: ElementRow, pub b: ElementRow, pub kind: ClashKind, pub distance: f64, pub overlap: Option<f64>, pub point: [f64; 3], pub box_shape: bool } // overlap, box_shape: v0.5.0

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ClashReport { pub set_a: usize, pub set_b: usize, pub total: usize, pub clashes: Vec<ClashRow>, pub truncated: bool, pub box_shapes: usize, pub hints: Vec<String> } // truncated: v0.4.2, box_shapes and hints: v0.5.0

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SearchPage { pub count: usize, pub truncated: bool, pub elements: Vec<ElementRow>, pub hints: Vec<String> } // v0.4.2, hints: v0.5.0

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)] // Deserialize by hand since v0.4.3: strict JSON form, as Query
pub struct RenderSpec {
    #[serde(default)]
    pub view: Option<String>,              // "top" | "front" | "right" | "iso" (case-insensitive); None = "iso"
    #[serde(default)]
    pub width: Option<u32>,                // None = 800
    #[serde(default)]
    pub height: Option<u32>,               // None = 600
    #[serde(default)]
    pub highlight: Vec<String>,            // element references
    #[serde(default)]
    pub focus: Vec<String>,                // element references
    #[serde(default)]
    pub dim_others: Option<bool>,          // None = !highlight.is_empty() || clash.is_some()
    pub clash: Option<[String; 2]>,        // v0.5.0: two element references; not serialized when None
}

/// v0.5.0: an element that sits in an opening of another one, or is a part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Belonging { pub id: EntityId, pub to: EntityId, pub by: Bond }                    // v0.5.0
pub enum Bond { Opening(EntityId), Part, Storey }                                           // v0.5.0: sits in this opening of it, is a part of it, is on this storey

pub struct Session { /* private */ }
impl Session {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Session, CoreError>;
    pub fn from_bytes(bytes: &[u8]) -> Result<Session, CoreError>;
    pub fn from_file(file: StepFile) -> Session;
    pub fn path(&self) -> Option<&std::path::Path>;
    pub fn source(&self) -> Option<&RevitSource>;   // v0.4
    pub fn file(&self) -> &StepFile;
    pub fn index(&self) -> &IfcIndex;
    pub fn resolve(&self, reference: &str) -> Option<EntityId>;
    pub fn row(&self, id: EntityId) -> Option<ElementRow>;
    pub fn search(&self, query: &Query) -> Vec<ElementRow>;
    pub fn search_page(&self, query: &Query) -> SearchPage; // v0.4.2
    pub fn details(&mut self, id: EntityId) -> Option<ElementDetails>;
    pub fn mesh(&mut self, id: EntityId) -> Option<&Mesh>;
    pub fn bounds(&mut self) -> Option<Aabb>;
    pub fn summary(&mut self) -> ModelSummary;
    pub fn clash(&mut self, spec: &ClashSpec) -> ClashReport;
    pub fn render(&mut self, spec: &RenderSpec) -> Result<Image, CoreError>;
    pub fn apply(&mut self, ops: &[EditOp]) -> Result<Changeset, CoreError>;
    pub fn undo(&mut self) -> Option<Changeset>;
    pub fn redo(&mut self) -> Option<Changeset>;
    pub fn undo_depth(&self) -> usize;
    pub fn redo_depth(&self) -> usize;
    pub fn belongings(&self) -> Vec<Belonging>;                                      // v0.5.0: see "Hints"
    pub fn left_behind(&self, before: &[Belonging]) -> Vec<String>;                  // v0.5.0: see "Hints"
    pub fn box_shape_hint(&self) -> Option<String>;                                  // v0.5.0: see "Hints"
    pub fn save(&self, path: impl AsRef<std::path::Path>) -> Result<u64, CoreError>; // v0.4.2: the number of bytes written
}

/// The MCP tool handler: four tools over one open Session.
pub struct PlumbTools { /* private */ }
impl PlumbTools {
    pub fn new(session: Session) -> PlumbTools;
    pub fn session(&self) -> &Session;
    pub fn session_mut(&mut self) -> &mut Session;
}
impl plumb_mcp::ToolHandler for PlumbTools { /* see "MCP tools" */ }

/// What `plumb mcp` serves (v0.5.0): the same four tools over a model that is still being opened, and a fifth, `open`.
pub const LOAD_WAIT: std::time::Duration = std::time::Duration::from_secs(50);
pub struct LoadingTools { /* private */ }
impl LoadingTools {
    pub fn empty() -> LoadingTools;                                      // no model yet; the `open` tool opens one
    pub fn open(path: impl AsRef<std::path::Path>) -> LoadingTools;      // `start` with `Session::open(path)`; the name is the path as given
    pub fn start<F>(name: impl Into<String>, load: F) -> LoadingTools
        where F: FnOnce() -> Result<Session, CoreError> + Send + 'static; // runs `load` on a thread of its own
    pub fn with_wait(self, wait: std::time::Duration) -> LoadingTools;   // how long a call waits for the model, instead of LOAD_WAIT
    pub fn finish(&mut self) -> Result<&mut PlumbTools, String>;         // waits for the load to end, however long it takes
    pub fn outcome(&mut self) -> Result<(), String>;                     // for the exit status of `plumb mcp`: see "Loading"
}
impl plumb_mcp::ToolHandler for LoadingTools { /* see "Loading" */ }

/// v0.4.1: `Ok` when plumb may write a file at `path`, `Err(CoreError::Invalid)` when that could write a Revit file.
pub fn check_write_target(path: impl AsRef<std::path::Path>) -> Result<(), CoreError>;

/// v0.5.0: whether a path names the program's own standard output. See "Safe saves".
pub fn is_stdout_path(path: impl AsRef<std::path::Path>) -> bool;
/// v0.5.0: writes a file so that a failure leaves the one that was there as it was. See "Safe saves".
pub fn write_file<T>(path: impl AsRef<std::path::Path>, write: impl FnOnce(&mut dyn std::io::Write) -> std::io::Result<T>) -> Result<T, CoreError>;
```

### Safe saves (v0.5.0)

Until v0.4.3 a save emptied the target first and then wrote to it, so a full disk destroyed the model that was there. Now every file plumb writes (`Session::save`, and `render -o` and `gen -o` in plumb-cli) goes through `write_file(path, write)`:

1. `check_write_target(path)`; its error is returned unchanged and nothing is written.
2. When `path` leads to something that exists and is not a regular file, as the system resolves it (`std::fs::metadata(path)`: a FIFO, a device, a terminal, a directory, or the pipe behind `/dev/fd/3`), `path` itself is opened and written directly, with the rules of v0.4.3 (never waits for a FIFO without a reader). An error leaves what an interrupted write leaves.
3. Otherwise the *destination* is the end of the chain of symbolic links that starts at `path` (the chain `check_write_target` follows), so a link stays a link.
4. An existing regular file must be writable: it is opened for writing, without changing it, and an error of that open (read-only, or held by another program on Windows) is returned.
5. `write` then writes to a new file in the destination's directory, created with `create_new` and named `.plumb-<process id>-<number>.tmp` (without the file name, which may already be as long as a name can be); `write` gets a buffered writer. On unix the new file has the mode of an existing destination from its first byte, as far as the umask allows, so that nobody can read it who may not read the old one. When `write`, the flush and the close have succeeded, an existing destination's permissions are copied to the new file, and the new file is renamed over the destination.
6. When anything fails after the new file was made, the new file is removed, the destination is what it was, and the first error is returned.
7. Two cases need the destination, which exists and passed rule 4, to be written *in place*: the directory does not allow the new file (`PermissionDenied` or `ReadOnlyFilesystem`), or the new file cannot be renamed over the destination because that is a mount point of its own (`ResourceBusy` or `CrossesDevices`, as for a file mounted into a container; the new file's contents are then copied, and it is removed). First the old contents are read into memory. When writing in place fails, the old contents are written back and the first error is returned; when that fails too, the error's text gets `; the file that was there could not be put back` at its end.

So a save needs room for the old and the new file at once, and other hard links to the old file keep the old contents. It protects against errors, not against a power cut: nothing is synced to the disk by force. What `write` returns is returned.

A path that names the program's own standard output (`is_stdout_path`: `-` on every system, and on unix `/dev/stdout`, `/dev/fd/1` or `/proc/self/fd/1`, compared as text) is written to that stream, whatever it is, after the checks of rule 1: `>>` keeps what the file had, and there is no temporary file. When the reader has closed it, the save is an error. On Linux the name is a link to the file that the shell opened, so the rules for Revit files hold for it; macOS does not say which file it is, so there they cannot. With `>` the shell empties a file before plumb starts, which no program can prevent; when such an empty file has a Revit name, the refusal says so: ` (the file is empty: with > the shell empties a file before plumb starts)` stands before `, so nothing was written`. The MCP `edit` tool refuses all of these names (`save needs the path of a file: the standard output carries the answers of this server`), because the model would end up between the answers. In plumb-cli everything that `gen`, `convert`, `edit` and `render` say about the file, text or JSON, goes to stderr then, so the stream holds the file and nothing else.

A save that a signal stops (Ctrl-C, kill) can leave a `.plumb-*.tmp` file behind, and an incomplete file when it is written in place or to a stream. A file that is written in place changes for its other hard links too.

`Session::save` has one more rule. It does not replace the file that the session was opened from when another program has changed that since: when `path` leads to the same file (an equal path, one that the system resolves to the same file, or on unix another name of the same inode), and the length or the modification time of the file is not what it was when the session read it or last saved over it, the save is the error `another program has changed '<path>' since plumb read or wrote it, and saving over it would lose that; save under another name`. A file that is gone is written again.

### Hints (v0.5.0)

An empty answer often means that the question was wrong: a misspelled type gives 0 clashes, which reads as "all clear". So plumb says what cannot match. A hint is one plain sentence or two, for a person or an AI. `hints` is not serialized when it is empty.

- `ModelSummary::hints`, in this order:
  1. `elements` is 0: with a `source`, `No building elements were read from this Revit file. rvt-rs does not read most family files (.rfa) yet, so they look empty.`, or, when it is `partial`, `No building elements were read from this Revit file, because only a part of it could be read. The notes of its source say why.`; without one, `This file has no building elements.`
  2. `elements` is above 0 and `storeys` is empty: `This model has no storeys, so a storey filter matches nothing.`, or, when `level(id)` (see plumb-ifc) of some entry of `elements()` is not `None`, `This model has no storeys; the level that an element names stands for its storey. Levels: 'Level 1', 'Level 2'.`, with the distinct levels in `str` order.
  3. Some, but not all, of `elements()` have no `storey_name`: `<n> of <elements> elements are on no storey, so a storey filter does not find them.` (`1 of <elements> elements is on no storey, so a storey filter does not find it.`)
  4. `box_shapes` is above 0: `<n> of <elements> elements are drawn as their bounding box, because rvt-rs could not decode their shape. A clash with one of them is a possible clash.`
- *Query hints* of a `Query` that matches no entry at all (its `limit` ignored), in this order:
  1. `storey` is given and no storey has a name that contains it (the rule of the filter): `No storey is called '<storey>'. Storeys in this model: 'A', 'B'.`, with the names in `storeys()` order, storeys without a name or with an empty one left out. In a model without storeys the same for its levels, `No level is called '<storey>'. Levels in this model: 'A', 'B'.`, in `str` order, or, when it has no levels either, summary hint 2. When there is such a storey, but no entry is on it: `Nothing is on the storey 'Roof'.` (or `the level`), with the names of all the storeys that the filter means, in `str` order.
  2. `types` holds names that no entry of `elements()` or `spatial()` matches: `No element is of type 'IfcWal', 'IfcFoo'. Types in this model: 'IfcWall', 'IfcSlab'.`, with those names as given, in order, and the model's types in `counts_by_type()` order; for a search, which also finds spatial entries, the types of `spatial()` follow, in order of first appearance. A name that is the type of entities in the file which plumb does not list (openings, ports, relationships and the like; compared as a type name, ignoring case, without derived types) is left out of this sentence and gets one of its own before it: `The file has 29 'IfcOpeningElement', which plumb does not list as elements.`, in plumb's spelling when its table has the type (`plumb_ifc::known_type_name`), otherwise as given.
  3. `name` is given and no entry has a name that contains it: `No element has a name that contains '<name>'.`
  4. `description` is given and no entry has one that contains it: `No element has a description that contains '<text>'.`
  5. `global_ids` holds ids that no entry has: `No element has the GlobalId 'x', 'y'.`, with those ids as given.
  6. `property` is given and no entry has a property of that name (in a set of that name, if `pset` is given), whatever its value: `No element has a property '<name>'.` or `No element has a property '<name>' in a set '<pset>'.` After the second one a sentence can follow: when entries have the property in other sets, ` It is in the set 'A', 'B' or 'C'.` (in order of first appearance); otherwise, when entries have a property whose whole name is `<pset>.<name>`, ` The property '<pset>.<name>' is in the set '<set>': write '<set>.<pset>.<name>'.`, with the first such set.
  7. `property` is given, entries have it, and nothing above was said. *rest* are the entries that match every other condition, *with* those of them that have the property, whatever its value. When *rest* is empty, hint 8 applies. When *with* is empty: `None of the <n> elements that match the other conditions has a property '<name>'.`, or `The element that matches the other conditions has no property '<name>'.` (with ` in a set '<pset>'` before the full stop when it is given). Otherwise the value does not match: `No element has the value '<value>' for '<name>'. Values: 'a', 'b' and 3 more.`, or with other conditions `None of the <n> elements that match the other conditions has the value '<value>' for '<name>'. Values: ...` (`The element that matches the other conditions does not have the value ...`). When the value is empty, everything has one: `All <n> elements that match the other conditions have a value for '<name>'.` (`The element that matches the other conditions has a value for '<name>'.`). The values are those of *with*, as the filter takes them (`true`, `false`, a number in Rust's `{}` form, or the text), without repeats, those that most elements have first, equals in `str` order. Null and empty texts are left out; when nothing is left, ` They have no value.` takes the place of ` Values: ...`.
  8. Nothing above was said, and the query has two conditions or more: `No element matches all conditions together. Alone, the type matches 47, the name 3 and the storey 12.`, with one part per condition in the order type, name, GlobalId, storey, description, property, and the number of entries that it alone matches.
  - A query that matches something has hints too when one of its lists has names that match nothing, because the others hide a misspelled one: for `types` with several names those of hint 2, but `No element is of type 'IfcBeamm'.` without the types of the model, and for several `global_ids` hint 5.
  - The entries are `elements()` and `spatial()` for a search, and `elements()` for a clash set, where every query hint starts with `Set A: ` or `Set B: ` (v0.5.0).
  - A list of names shows at most 20, then ` and <n> more` before the full stop. An empty list leaves its sentence out. A name that was given twice is told once (types: whatever their case), and a text of more than 80 characters is cut to 77 and `...`.
- `SearchPage::hints`: the query hints when `count` is 0.
- `ClashReport::hints`: when `set_a` is 0, one of the following; then, when `b` is given and `set_b` is 0, the same for `b` (`set B`). When the query (its `limit` ignored) matches nothing: its query hints, or `This file has no building elements.` when `elements()` is empty and there are none. When it matches something: `Set A is empty because its limit is 0.` for a limit of 0; `Set A has only spaces, storeys, buildings or sites, which are not checked for clashes.` when no match is in `elements()`; otherwise `No element of set A has geometry.` A set that is not empty has the hints of a query that matches something.
- `Session::left_behind(before)`, for an edit, with `before` = `Session::belongings()` from before it: a `Belonging` for each pair of `fills_pairs()`, with its opening, one for every entry of `elements()` whose `whole(id)` is one too, and one for every entry of `elements()` that has a `storey`. IFC lets all of these stay when what they belong to goes, and so does plumb, but it says so, in this order:
  1. Fillers that are still there while their host is gone: `Still there, without the element that it sat in: #665 IfcDoor 'D-L1'.`
  2. Parts that are still there while their whole is gone: `Still there, without the element that it is a part of: #17 IfcPlate '-'.`
  3. Elements that are still there but on no storey now, and not named by the sentence before: `Still there, without the storey that it was on: #29 IfcSlab 'Slab L1'.` A storey filter does not find them, except when that was the only storey and each names a level, as in what rvt-rs writes: in a model without storeys, the level stands for the storey.
  4. Fillers that are still there and so is their host, while the opening is gone: `Still there, without its opening: #665 IfcDoor 'D-L1' in #609 IfcWall 'W-L1-S'.` They clash from then on.
  5. Openings that are still there and that nothing fills any more, while their host is still there and a filler is gone: `Still there, with nothing in it: the opening #2672 in #2076 IfcWall 'Basic Wall'. Delete the opening too to close it.`

  For several it is `that they sat in`, `that they are parts of`, `that they were on`, `without their openings`, and `with nothing in them: the openings #1 in ..., #2 in .... Delete the openings too to close them.` At most 5 are named, in the order of their ids, then ` and <n> more`.
- `Session::box_shape_hint()`: summary hint 4 alone, for `convert`.
- A reference that does not resolve is reported as `element reference '<reference>' does not resolve`, by `render`, by the `query` tool and by `plumb show`. (v0.5.0) When the reference is `#<digits>` or `<digits>` and `eid:<digits>` resolves, `; did you mean 'eid:<digits>'?` is added, and when it is `eid:<digits>` and `#<digits>` resolves, `; did you mean '#<digits>'?` (digits as given, the reference trimmed).

### Loading (v0.5.0)

A Revit project can take longer to read than an MCP client waits for the server to start (30 s in Claude Code), so the server must answer before the model is open.

- `start` returns at once; `load` runs on a new thread with a stack of at least 8 MiB. A load that fails is not tried again.
- `server_name` and `server_version` give exactly what `PlumbTools` gives, `tools` gives `open` and then the four tools of `PlumbTools`, and `instructions` gives those of `PlumbTools` and then ` Use open to open another file in its place.`, or, when no model was given at the start, ` No model is open yet: use open first.` None of them waits for the model.
- `call` waits for the model, for at most `LOAD_WAIT` from the start of that call (a client gives up on a request after about 60 s), and then does what `PlumbTools::call` does. Edits are kept from call to call.
- A client may send several calls at once. The server takes them one after the other, so a second call would wait another `LOAD_WAIT`, long after the client has given up on it. So a call that starts less than a second after a call that gave up waiting does not wait: it is answered at once with the text below (unless the model is ready by then). A call that comes later waits again.
- If the model is still not open by then, the result is an error with the text `'<name>' is still loading after <n> s. Large Revit files can take minutes; call the tool again.`, where `n` is the number of whole seconds since `start`. The load goes on.
- If the load failed, the result of `open` is an error with the text `cannot open '<name>': <error>`, and that of a call of one of the four tools is an error that also says how to go on: `no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file (cannot open '<name>': <error>)`. A panic in `load` is a failed load with the error `the file could not be read (the reader stopped unexpectedly)`.
- `finish` waits for the load to end and gives the tools, or `Err` with the same `cannot open ...` text, or `Err("no model is open")`.

`plumb mcp` can start without a file, and its client can change the file, so that one entry in the settings of Claude Desktop serves every model.

- Without a model, a call of one of the four tools is an error with the text `no model is open; use open with the full path of a Revit (.rvt, .rfa) or IFC file`.
- `open` takes `path`, a string, and `discard`, a boolean, false by default. As with the other tools, an unknown argument is an error that names it (`unknown argument 'file' for open; it takes path and discard.`), and so is a missing or wrong one (`path must be the path of a file`, `discard must be a boolean`). `path` is used as given: relative to the folder the server runs in.
  1. When a model is being loaded from exactly this path, or has been loaded or failed to load and no call has reported it yet, the call waits for it as every call does, and starts nothing. So a client that is told that the model is still loading can call `open` again. But when the length or the modification time of the file is not what it was when that load began, or the file can no longer be looked at, the call does not wait for this load and does not report it: it goes on with the next rules, so the file is read again. (A file that is exported anew after the server has started is the usual case. A load by `start`, which has no file, never counts as changed.)
  2. When the open model has edits that are not saved and `discard` is not true, nothing changes, and the text of the error is `'<name>' has edits that are not saved; save them with edit, or use open with discard set to true to drop them`. A model has edits that are not saved when `undo_depth()` is above 0 and an `ops`, `undo` or `redo` has changed it since it was opened or last saved by the `edit` tool.
  3. When the file cannot be opened for reading, or is a folder, nothing changes, and the text of the error is `cannot open '<path>': <error>`. So a wrong path does not cost the open model. The same holds for a file that is no model. An empty one: `it is empty`. A FIFO, a device or a socket: `it is a pipe or a device, not a file`. A compound file (`plumb_rvt::is_revit`) without any stream that only Revit files have (`plumb_rvt::has_revit_streams`), such as a Word document: `it is neither a Revit nor an IFC file`, or, when it has a Revit name, `it is not a Revit file, or a damaged one`. Any other file that does not start as the parser of IFC files wants it, with `ISO-10303-21` in any case and `;` after a byte order mark, white space and comments of any length: `it is neither a Revit nor an IFC file`. So a text that only mentions ISO-10303-21 is none.
  4. Otherwise the open model is dropped, the file is loaded as `LoadingTools::open` does, and the call waits for it as every call does. The rule for calls that a client sends at once does not apply to this wait.
  5. The result is what `query` gives without arguments, the summary of the new model, or one of the errors above (`is still loading`, `cannot open`). After a failed load no model is open, and every call of the four tools says so and why, until `open` succeeds.
- A load that was started and then replaced goes on in its thread until it ends; its result is dropped.
- `outcome` waits for the load of the model that was given at the start, and gives `Err` with the `cannot open ...` text when it failed. It is `Ok` at once without such a model, and after an `open` that replaced it.

### Session semantics

- `open(path)` reads the file's bytes and remembers `path`. When `plumb_rvt::is_revit(&bytes)` (v0.4), the bytes go to `plumb_rvt::import_bytes`, the import's `step` is parsed with `StepFile::parse`, and `source()` is the import's `source`; import errors are `CoreError::Revit`. Otherwise the bytes are parsed as IFC with `StepFile::parse` and `source()` is `None`. The file name and extension are not looked at, with one exception (v0.4.2): when the bytes are not a compound file, the last component of `path` is a Revit name (rule 1 of `check_write_target`) and the IFC parse fails with error `e`, `open` returns `CoreError::Revit(RvtError::Read(format!("it is not a compound file, and not IFC text either ({e})")))`, whose message is `cannot read the Revit file: it is not a compound file, and not IFC text either (<e>)`. So Revit content under any name is imported, IFC text under a Revit name opens as IFC, and an empty or damaged file with a Revit name says what it is. `from_bytes` does the same with bytes; `from_file` wraps a parsed file, with `source()` `None`. Both leave `path()` as `None`. The session owns a `plumb_edit::Editor` over the file and an `IfcIndex` built from it. After every successful `apply`, `undo` and `redo` the index is rebuilt and every cached mesh is dropped.
- `resolve(reference)`: the reference is trimmed. If it is `#<digits>` or `<digits>` and the digits name an entry of `elements()` or `spatial()` (`index().element(id)`), that id. Otherwise the trimmed reference is looked up with `index().by_global_id` (a GlobalId may be all digits) (v0.3.3). Anything else is `None`.
- `resolve` with a Revit ElementId (v0.4): a trimmed reference that starts with `eid:` (prefix ASCII case-insensitive) is an ElementId reference. When the rest is one or more ASCII digits and nothing else, it resolves to the first entry of `elements()` whose `tag` is exactly those digits; otherwise it is `None`. (v0.5.0) When no tag matches, it resolves to the first entry of `elements()`, then of `spatial()`, that has an occurrence property set `RvtElementRecordGeometry` whose property `ElementId` is that integer, so that a Revit room, which has no tag in IFC, is found too; when none has, it is `None`. It is never looked up as a GlobalId. Example: `eid:198694`.
- `row(id)`: the `ElementRow` of an entry of `elements()` or `spatial()`, else `None`. `search(query)` is `index().search(file(), query)` mapped to rows, same order.
- `details(id)`: `None` unless `row(id)` exists; `property_sets` from `index().property_sets`; `bounds` = `mesh(id)`'s AABB.
- `mesh(id)`: `plumb_geom::product_mesh` with `GeomOptions { length_scale: index().length_scale(), angle_scale: index().angle_scale(), ..Default::default() }`, cached per id until the next edit. Errors and `Ok(None)` both give `None`. (v0.5.0) Then the meshes of `index().openings(id)`, made with the same options, are taken out of it with `plumb_geom::cut_openings` (`product_meshes_without_openings` does both, in parallel), so a pipe that passes through an opening does not meet the wall; an opening without a mesh is left out, and an element of which nothing is left has no mesh. Bounds, pictures and clashes all use this mesh.
- `bounds()`: the union of the AABBs of the meshes of every entry of `elements()` (not `spatial()`); `None` if there are none. Meshes for many elements are computed with `product_meshes` (parallel) and cached.
- `summary()`: the fields as commented; `path` is `path()` as a lossy string; `source` is `source()` cloned (`null` in JSON for an IFC file).
- `search_page(query)` (v0.4.2): `count` is the number of elements and spatial entries that match `query` with `query.limit` ignored, the same matches `search` returns with no limit. `elements` is the first `query.limit` of those matches, in the same order, each as an `ElementRow` (all of them when `limit` is `None`). `truncated` is `count > elements.len()`: a limit is given and fewer matches are listed than exist. `search` itself is unchanged. The CLI `search` and the MCP `query` filter both return this page, so they cannot disagree. Limits (v0.4.2, stated once): the MCP `query` filter and MCP `clash` default their limit to 100; the CLI `search` and `clash` have no default limit.
- Box shapes (v0.5.0, see plumb-ifc): `ClashRow::box_shape` is true when `a` or `b` is a box shape, and is not serialized when false. `ClashReport::box_shapes` is how many of the `total` clashes (not only of the listed ones) involve one, and is not serialized when 0. So the JSON for a model without box shapes is what it was in v0.4.3. Which clashes are found, and their order, does not change.
- `clash(spec)`:
  - `set_a` = the ids returned by `index().search(file(), &spec.a)` that are in `elements()` and have a mesh, and the parts that stand for those that have none (v0.5.0, see Parts). `set_b` = the same for `spec.b` when it is `Some`, otherwise empty (single-set test). When `spec.b` is `Some` but its set is empty (nothing to test against), or `set_a` is empty, no test runs: `total` is 0 and `clashes` is empty. A `b` that matches nothing never turns into a single-set test of `a`.
  - (v0.5.0) `hints` of a report whose sets are not empty: for set A, then for set B, when the query matches elements that stand for their parts (see Parts) and does not match all of these parts itself, `<n> elements of set A have no shape of their own, so their <m> parts are checked.`, with `n` such elements and `m` the parts that they stand for together (`1 element of set A has no shape of its own, so its <m> parts are checked.`; `1 part is`). They come first when the report has other hints.
  - Runs a `plumb_clash::ClashTest { name: "plumb", set_a, set_b, tolerance: spec.tolerance, clearance: spec.clearance, ignore_pairs }` with a `ClashEngine` built over those meshes.
  - `ignore_pairs` holds the pairs that belong together. Until v0.4.3 these were `index().fills_pairs()`, a door and the wall it sits in. (v0.5.0) To them come `index().joined_pairs()`, such as a pipe and its fitting: in Autodesk's plumbing sample 5,356 of 5,386 clashes were joints. Of two that are joined, the parts of an element without a mesh take its place. A door is left out against its wall and all parts of that wall, at any depth: its layers, or the panels of a curtain wall. When the opening is in a layer, the wall is the whole that the layer is a part of. And every element is left out against its own parts (IFCRELAGGREGATES), at any depth. Two parts of the same whole are checked. Much of what rvt-rs writes has no such relationships, so two kinds of pairs are recognised by the bounding boxes of the meshes (grown by a millimetre): (a) an IfcStair or IfcRamp that aggregates nothing, and an IfcStairFlight, IfcRampFlight or IfcSlab whose box lies inside of its box; (b) only in a model that rvt-rs wrote (the preprocessor in its FILE_NAME starts with `rvt-rs`), an IfcDoor or IfcWindow that had no `host` when the model was opened and has none now, and an IfcWall, IfcRoof, IfcSlab or IfcCurtainWall whose box contains the centre of its box, now and when the model was opened (each of the two has moved since then by as much as the origin of its placement). rvt-rs does not know every host: in the 74 projects of the corpus this leaves out 115 pairs, in 17 of them. In 105 the middle of the door is inside of the solid wall or roof, and the other 10 are skylights that touch the edge of their hole. A door that has a host and loses its opening while the model is open, or one without a host that is moved into another wall, is in a solid wall, which is a clash; once the model is saved and opened again, it is one of those without a host. (Type names stand for their groups, see `type_matches`.)
  - `ClashReport`: `set_a`/`set_b` are the set sizes; `total` is the number of clashes, that is every clash the engine finds before `spec.limit` is applied (v0.4.2); `clashes` is the engine's output, worst first (v0.5.0), truncated to `spec.limit` when given, each id turned into its `ElementRow`; `truncated` (v0.4.2) is `true` exactly when `spec.limit` is `Some(l)` and `l < total`, and `false` otherwise. This is the rule of `search_page` (`count > elements.len()`), so the two agree: `limit 0` with any match gives `truncated: true`.
  - (v0.5.0) Worst first: the hard clashes before the clearance violations; among each, those without a box shape before those with one, because the boxes of two trees overlap by more metres than a pipe and a beam ever do; then by `overlap`, largest first, or by `distance`, smallest first. Both are rounded to a micrometre for this, so clashes that differ only by rounding errors are equals, and equals stay in the engine's order (`a`, then `b`). So a limit keeps the clashes that matter most. `ClashRow::overlap` is the engine's `overlap` for a hard clash; it is `None`, and not serialized, for a clearance violation.
- Parts (v0.5.0): a curtain wall or an assembled stair often has no shape of its own, because its parts are drawn. An entry of `elements()` without a mesh *stands for its parts*: the entries of `elements()` that an IFCRELAGGREGATES (4 RelatingObject, 5 RelatedObjects) relates to it and that have a mesh, and in place of a part without a mesh, that part's own parts, to any depth (a loop in the file ends the walk). This holds for `set_a` and `set_b` of `clash`, whose sizes count the parts, and for `highlight`, `focus` and `clash` of `render`. An element that has a mesh never stands for its parts. A room (an entry of `spatial()`) that has a mesh can be framed with `focus`, as before. An element without a mesh and without such parts counts for nothing, as before.
- (v0.5.0) `details(id).bounds` of an entry without a mesh is the box of the parts that stand for it, and `details(id).parts` their number.
- (v0.5.0) In JSON, metres are rounded to a micrometre and a zero has no sign, so that `0.3` is not written as `0.2999999999999998`: `bounds` (also those that the `query` tool adds to rows), `overlap`, `distance`, `point`, `elevation`, `size` and `thickness`. The Rust values are exact.
- `render(spec)`:
  - Items: every entry of `elements()` that has a mesh, in `elements()` order, coloured with `color_for_type(ifc_type)`, highlighted when its id is in the resolved `highlight` list. (v0.5.0) An element that is a box shape (see plumb-ifc) and is not highlighted is drawn see-through: it goes to `boxes` of `plumb_render::render_with_boxes`, in `elements()` order. Without `focus` and `clash`, and when the model has scenery (see plumb-ifc) and anything else with a mesh, `RenderOptions::focus` is the union of the mesh AABBs of everything that is not scenery.
  - View names map to `View`. Width and height must be in 1..=4096. An unknown view, a size out of range or a reference that does not resolve -> `CoreError::Invalid`.
  - `focus`: when non-empty, `RenderOptions::focus` = the union of the mesh AABBs of the focused elements, or of the parts that stand for them (v0.5.0), inflated by 0.5 m. `Invalid` if none of them has a mesh.
  - `clash` (v0.5.0) draws a picture of two elements where they meet, instead of `highlight` and `focus`: `Invalid("give clash, or highlight and focus, not both")` when one of these is not empty. The first element (or the parts that stand for it) is highlighted in `HIGHLIGHT`, the second in `HIGHLIGHT_B` (`own_highlight`); one that is both is the first. An element of the two without geometry is `Invalid("element '<reference>' has no geometry")`. The picture is framed on the place where they meet: of all pairs of a mesh AABB of the first and one of the second, the pair with the largest overlap (the smallest extent of the intersection, as in plumb-clash) gives its intersection; when no pair intersects, the pair with the smallest distance gives the box between them (on each axis the common interval, or the gap). `RenderOptions::focus` is that box inflated by half of its largest extent, but at least by 1 m.
  - (v0.5.0) When `highlight` is not empty and none of its elements, or of the parts that stand for them, has a mesh: `Invalid("none of the highlighted elements has geometry")`.
  - `dim_others` defaults to `!highlight.is_empty()`, and to true with `clash`, so a highlighted element that other elements hide still shows (v0.5.0, see plumb-render). Every other render option keeps its default.
- `apply(ops)` = `Editor::apply`, errors as `CoreError::Edit`. (v0.5.0) Only the `delta` of a `Move` differs: here it is in metres along the axes of the model, as everything else that plumb takes and gives. It is turned into the frame of the placement that the element's own is relative to, and into the unit of the file. A component that is below 1e-12 of the largest one of `delta` after that is 0. When `delta` is finite and the turned and scaled one is not, the edit is refused with `Invalid("moving #<id> by <delta> goes beyond the range of numbers")` and nothing changes. When that placement cannot be read or has no inverse, `delta` is only turned into the unit. `undo`/`redo` = the editor's. `undo_depth`/`redo_depth` = `undo_len`/`redo_len`.
- `save(path)` never writes a Revit file: it calls `check_write_target(path)` first (v0.4.1; this refuses every case v0.4 refused and more) and returns its error unchanged, and then nothing is written. Then (v0.4.2) it writes the session's pristine bytes when it has them and it is unedited, and otherwise `file()` as `StepFile::write` writes it, as before, and it returns the number of bytes it wrote (also for a target that is not a regular file, such as `/dev/null`, whose length stays 0). It does not change `path()`. (v0.4.3, unix) Both branches open the target the same way: for writing, created and truncated, with `O_NONBLOCK` and `O_NOCTTY`. plumb-core forbids unsafe code, so `O_NONBLOCK` is not cleared with `fcntl`; instead every write goes through a writer that retries a write failing with `WouldBlock` (a FIFO whose reader is slower than plumb, or a full terminal) after sleeping 1 ms, so the bytes and the count are as before. A FIFO that no process has open for reading is therefore an error at once instead of a wait that never ends: the open fails with `ENXIO`, and when the target is a FIFO `save` returns `CoreError::Io` whose message is `'<path>' is a FIFO that no process is reading, so nothing was written` (any other open error is returned unchanged). A FIFO with a reader, a device and a regular file are written as before.
- (v0.4.2) Pristine bytes. `open` and `from_bytes` keep the bytes they parsed, for the life of the session, edits included: for a Revit file the STEP text of the import (`RevitImport::step`, byte for byte what `SOURCE_DATE_EPOCH=0 rvt-ifc <file>` writes); for an IFC file the input bytes exactly as read. `from_file` keeps none. A session is *unedited* when its undo stack is empty (`undo_depth() == 0`): a new session, a session whose edits were all undone (whatever `redo_depth()` is), and a session whose transactions all changed nothing (plumb-edit records no transaction for them, v0.4.2). A redo makes it edited again. A session whose edits restore the original text by other edits is edited, and is re-serialized.
- `check_write_target(path)` (v0.4.1; rules marked v0.4.2 are new) writes nothing and reads at most the first 8 bytes of one existing file. It is `Err(CoreError::Invalid(message))` when one of the rules below holds, taken in this order. The message (v0.4.2) is `plumb never writes Revit files: '<path>' <reason>, so nothing was written; write IFC instead`, where `<path>` is `path.display()` of the argument and `<reason>` is given with each rule; `<error>` is an `io::Error`'s `Display`.
  1. The last component of `path` is a *Revit name*. Reason: `is a Revit file name`. A name is a Revit name when one of its candidates has the extension `rvt`, `rfa`, `rte` or `rft`, or is exactly `.rvt`, `.rfa`, `.rte` or `.rft` (ASCII case-insensitive; `Path::extension` gives none for these names). The candidates (v0.4.2) are the name itself and, when it contains `:`, the part before the first `:` (an NTFS stream name), each with its trailing `.` and ` ` characters removed (Windows drops them). The rule is the same on every platform: `out.rvt.`, `out.rvt `, `out.RVT. .`, `out.rvt:x`, `out.rvt::$DATA` and `.rvt.` are Revit names; `out.rvt.ifc`, `a:b.ifc` and `out.ifc.` are not.
  2. `path` is a symbolic link (`std::fs::symlink_metadata`). Its target (`std::fs::read_link`; a relative target is resolved against the link's parent directory) is checked by rule 1, and while that target is itself a link, so is the next one. Reasons (v0.4.2): `is a link to the Revit file name '<target>'`, where `<target>` is the `display()` of the first resolved target that is a Revit name; `is a chain of more than 8 symbolic links or a loop` when a 9th link is met; `is a symbolic link that cannot be read (<error>)` when `read_link` fails. (v0.5.0) The last two, and `exists but its first bytes cannot be read (<error>)` of rule 3, say nothing about Revit, so their message is `'<path>' <reason>, so plumb cannot rule out that it is a Revit file, and nothing was written`.
  3. The path at the end of the chain names an existing regular file (`std::fs::metadata`, `is_file()`). It is opened read-only (v0.4.2: on Unix with `O_NONBLOCK | O_NOFOLLOW | O_NOCTTY` through `std::os::unix::fs::OpenOptionsExt::custom_flags`, so a file replaced by a FIFO, a link or a terminal after the first check neither blocks, nor is followed, nor becomes the controlling terminal), and when the open handle's own metadata (`File::metadata`) is a regular file, its first 8 bytes are read (fewer if it is shorter; that is not a failure). Reasons: `is an existing Revit file` when they are `plumb_rvt::CFB_MAGIC`; `exists but its first bytes cannot be read (<error>)` when the open or the read fails. When the open handle is not a regular file, nothing is read and the rule does not hold.
  Otherwise `Ok(())`: a new file name, an existing IFC or other file, a directory, a FIFO or a device (not read), or a path whose parent does not exist (the write itself then fails).

### MCP tools

`server_name()` is `"plumb"`, `server_version()` is the workspace version, such as `"0.5.0"` (v0.5.0; it was `"0.1.0"` until v0.4.3), and `instructions()` says in a few sentences that the server holds one open building model, read from a Revit file or an IFC file, and how the four tools relate; that an element can be referenced by `#id`, GlobalId or, for Revit models, `eid:<ElementId>`; and that edits stay in memory until saved, and are saved as IFC, never as a Revit file (v0.4). Tool and property descriptions say "model", not "IFC model", except where IFC is meant. Every tool returns its JSON as one `Text` item (compact `serde_json::to_string`). Invalid arguments, unresolved references and edit errors return `ToolResult::error(message)`; they never panic. (v0.4.3) A key a tool does not take is an invalid argument, at any depth: `query` takes `element`, `filter` and `properties`; `edit` takes `ops`, `undo`, `redo`, `save` and `preview`; `clash` and `render` take the fields of `ClashSpec` and `RenderSpec`; a filter (`filter`, `a`, `b`) takes the fields of `Query`, `property` those of `PropertyFilter`, and each op those of its variant. A filter, a clash set, a `property` and an op must each be a JSON object; an array is an invalid argument. The error message names the key, and nothing is applied, undone, redone or saved. Before v0.4.3 such keys were ignored, and arrays were read field by field, although the input schemas say `additionalProperties: false`: a misspelled `b` turned a clash test into a self-test of `a`, and a misspelled filter key matched every element.

| Tool | Arguments | Result |
|---|---|---|
| `query` | `{}`, or `{"element": ref}`, or `{"filter": Query, "properties": bool, "bounds": bool}` (`bounds`: v0.5.0) | `{}` -> `ModelSummary`. `element` -> `ElementDetails` (error if it does not resolve). `filter` -> `{"count": n, "truncated": bool, "elements": [...]}`, where `n` is the number of matches ignoring `filter.limit` (v0.4.2: the `count` of `Session::search_page` for the filter with `limit` = `filter.limit`, default 100), and `elements` holds the first `filter.limit` (default 100) `ElementRow`s (v0.4.2: `truncated` is `count > elements.len()`), each with an extra `"property_sets"` member when `properties` is true and an extra `"bounds"` member (as in `ElementDetails`, `null` without geometry) when `bounds` is true (v0.5.0). Giving both `element` and `filter` is an error. |
| `clash` | `ClashSpec` (`limit` default 100) | `ClashReport` |
| `render` | `RenderSpec` | Two items: an `Image` (`image/png`, standard base64 of `Image::to_png`) then a `Text` line `"<view> <width>x<height>, <n> elements, <h> highlighted"`, where `<view>` is the lowercase view name (`top`, `front`, `right` or `iso`), `<n>` the number of items drawn and `<h>` the number of them highlighted. |
| `edit` | exactly one of `{"ops": [EditOp, ...]}`, `{"undo": true}`, `{"redo": true}`, `{"save": path}`; plus optional `"preview": bool` (default true) | `ops`/`undo`/`redo` -> `{"changeset": Changeset, "undo_depth": n, "redo_depth": m}`, for `ops` with `"hints"` when there are any (v0.5.0, `Session::left_behind`); nothing to undo or redo is an error. An `ops` transaction whose changeset is empty is not an error (v0.4.2): it replies `{"changeset": {"added": [], "modified": [], "removed": []}, "undo_depth": n, "redo_depth": m}` with `n` and `m` unchanged, and it returns no preview image. When `preview` is true and at least one preview element has a mesh, a second item: an `Image` rendered like `render` with `view: "iso"`, `highlight` and `focus` = the preview elements (those of them that have meshes). Preview elements, none when the changeset is empty (v0.4.2), else those of `elements()` that (v0.5.0) an op names, or that are the element of an opening that an op names, whose shape changes with it; that the changeset adds or modifies; or whose chain of placements has one that the changeset adds or modifies, which are those that a move takes along: a storey is shown by everything on it. `undo` and `redo` show the same as the transaction that they undo or redo. (Until v0.4.3 a move of a storey, and an undo of a move or a property, had no image, because they change placements and property sets, not elements.) After a delete there is nothing to show, and no image. `save` -> `{"saved": path, "bytes": n}`, with `"hints"` for a Revit file that could be read only in part (v0.5.0). |

(v0.5.0) `instructions()` also says that a large model may still be loading, in which case the result says so and the tool should be called again; and that `box_shape` marks an element drawn as its bounding box, because its Revit shape could not be decoded, so that a clash with it is possible, not certain. The description of `clash` says the same about `box_shape`.

(v0.5.0) `query` with a `filter` replies with `hints` too, when there are any. When the Revit file could be read only in part (`partial`), the last hint of `query` with a `filter` and of `clash`, and the only one of a `save`, whose file no longer says so itself, is `Only a part of the Revit file could be read, so elements may be missing or wrong. The notes of its source say why: call query without arguments.` An unknown top-level argument of `query` that a filter takes (`types`, `name`, `global_ids`, `storey`, `description`, `property` or `limit`) is the error `unknown argument 'limit' for query; it belongs inside filter.` The description of `clash` also says that at tolerance 0 elements that only touch are reported, and that 0.01 leaves those out. When `edit` cannot save, the error text is `cannot write '<path>': <error>`, as in plumb-cli.

(v0.4.2) `edit` with `save` writes the file as `Session::save` does: the pristine bytes of an unedited model, otherwise the re-serialized model (see Session semantics); its `bytes` is the number of bytes written, the value `Session::save` returns.

Input schemas (`inputSchema`) are JSON Schema objects (`"type": "object"`) describing the arguments above, with a `description` on every property. (v0.5.0) The descriptions say how a filter matches (part of a name, case does not matter), what `tolerance` compares (the depth of the clash), which unit `move` uses and which values an operation takes.

### Acceptance checklist (plumb-core)

v0.4.3: a filter, a `property` filter, clash sets and an op given as arrays are error results that change nothing; `ClashSpec` and `RenderSpec` reject arrays; each tool names an unknown key in its error result (`query`: a top-level key, a filter key, a `property` key; `clash`: `bb`, a key of `a` or `b`, `tolerence`; `render`: `widht`, `zoom`; `edit`: `previw` beside `undo`, a key beside `redo` and beside `save`) and changes nothing (no undo or redo, no file saved, no transaction recorded); an op with `valeu`, an op without `value` and an op with an unknown key in a longer list change nothing; an explicit `null` still clears; `ClashSpec` and `RenderSpec` reject unknown keys and parse every field. (unix) `save` to a FIFO with no reader returns an error within 10 s, unedited and edited, and leaves the FIFO in place; `save` to a FIFO with a reader writes every byte; the MCP `edit` save to a FIFO with no reader is an error result and the tools keep working.

v0.4.2: `search_page` count, truncation and order; the clash report's `total` (every clash before the limit) and `truncated`; `save` returns the number of bytes written, for a file and (unix) for `/dev/null`, unedited and edited, and the MCP `edit` save reply carries that number.

v0.4.1: `check_write_target` on every Revit extension in mixed case, on the names `.rvt` and `.RFA`, on `x.ifc.rvt` (refused) and `x.rvt.ifc` (allowed); on existing files holding exactly `CFB_MAGIC`, a 7-byte prefix of it, 5 bytes, nothing, and IFC text; on a directory, a FIFO (returns at once), a missing parent; on links to a compound file, to a missing `.rvt` and to a missing `.ifc`, a chain ending in a missing `.rvt`, a chain of 8 links (allowed) and of 9 (refused), and a loop; the message; `save` refusing through it and writing nothing. v0.4.2: `check_write_target` refuses `out.rvt.`, `out.rvt `, `out.RVT. .`, `out.rvt:x`, `out.rvt::$DATA`, `family.rfa:Zone.Identifier` and `.rvt.` with the name message, and allows `out.rvt.ifc`, `a:b.ifc`, `out.ifc.`, `out.rvt2` and `...`; each message exactly: a Revit name, a link to a Revit name (naming the resolved target), a chain or loop, existing Revit content under an IFC name or behind a link, and (Linux) `/proc/self/mem`, whose first bytes cannot be read even by root; the name rule comes before the content rule.

Open, from_bytes and from_file; resolve by `#id`, bare id and GlobalId; rows and search; details with property sets and bounds; mesh caching dropped after an edit; bounds of a generated model equal to its extents; summary fields; clash on a `plumb-gen` model finds exactly `expected_duct_beam_clashes` duct/beam hard clashes (ducts in `a`, beams in `b`) and none between doors and their host walls; render size, highlight and invalid arguments; apply/undo/redo/save round trip (saved file re-opens with the edit applied); each MCP tool's success and error results; preview images. (v0.4.2) The pristine bytes of an unedited Revit file equal `fixtures/rvt/synthetic-2024.ifc`; an unedited IFC file (with a comment, CRLF line ends and trailing text) is saved as a byte copy; undo of every edit, and a transaction that changed nothing, leave the session unedited (save writes the input bytes); an edit still on the undo stack, and an edit pair that restores the text, save the re-serialized model; a session from a `StepFile` re-serializes.

v0.4: `open` and `from_bytes` of `fixtures/rvt/synthetic-2024.rvt` (`source()` and `summary().source` equal to the import's `source`, schema `IFC4`, no elements); an IFC file has no source and its summary JSON holds `"source":null`; `eid:` resolution (tag match, first match in `elements()` order, case-insensitive prefix, spaces trimmed, `eid:`, `eid:12a`, `eid:-1` and an unknown ElementId are `None`, an `eid:` reference is never taken as a GlobalId); `save` refuses `.rvt`, `.RFA`, `.rte` and `.rft` paths and an existing compound file under an `.ifc` name, leaving that file unchanged; a Revit file that does not import is `CoreError::Revit`; (v0.4.2) `open` of an empty file named `out.rvt`, of a file named `a.rfa` holding the fixture with its first byte zeroed, and of a file named `x.RVT.` holding `garbage` each return `CoreError::Revit(RvtError::Read(_))` with the message `cannot read the Revit file: it is not a compound file, and not IFC text either (<e>)`; IFC text named `model.rvt` still opens as IFC; an empty `model.ifc` keeps the plain STEP error; the MCP `query` tool resolves an `eid:` element.

---

## plumb-cli: the `plumb` binary (v0.2)

clap 4 (derive). Every subcommand that takes `<FILE>` opens it with `Session::open`, so `<FILE>` may be a Revit file or an IFC file (v0.4). Errors print `error: <message>` on stderr and exit with status 1. (v0.5.0) The message is one line, whatever it quotes: control characters and the like in it are escaped as in the text output (see below), also in what clap says about a wrong option. When stderr is closed the exit status still says it. (v0.5.0) When a Revit file could be read only in part (`partial`), every subcommand but `info`, which tells all about it, and `bench` prints `warning: only a part of '<FILE>' could be read, so elements may be missing or wrong; plumb info says why` on stderr and goes on; stdout and the exit status are as for any other file. (`mcp` prints nothing: its replies say it, see "MCP tools".) (v0.4.2) For a panic caught by the plumb-rvt guard, stderr holds that one `error:` line and nothing else, because `plumb` installs `quiet_guarded_panics` first thing in `main`. A panic outside the guard keeps Rust's default panic output and exit status 101, as in v0.4.1. With `--json`, stdout holds exactly one compact JSON document followed by `\n` (when `-o` names the standard output, that document goes to stderr, see Safe saves); without it the output is human-readable text (format free, but stable and informative). A closed stdout (for example `plumb search ... | head`) ends the command quietly: no message, status 0 (v0.3.3).

```
plumb --version                       prints "plumb " and the workspace version, such as "plumb 0.5.0" (v0.5.0)
plumb info <FILE> [--json]
plumb search <FILE> [--type T[,T]...]... [--name S] [--storey S] [--guid G]... [--prop [PSET.]NAME[=VALUE]] [--description TEXT] [--limit N] [--details] [--json]   (--details, --description, several types: v0.5.0)
plumb show <FILE> <REF>... [--json]                 (v0.5.0)
plumb clash <FILE> [--a TYPES] [--b TYPES] [--tolerance M] [--clearance M] [--limit N] [--fail-on-clash] [--json]
plumb render <FILE> -o <PNG> [--view top|front|right|iso] [--width W] [--height H] [--highlight REF]... [--focus REF]... [--clash REF REF]   (--clash: v0.5.0)
plumb edit <FILE> --ops <JSON_FILE> -o <OUT_IFC> [--json]
plumb gen -o <OUT_IFC> [--storeys N] [--bays-x N] [--bays-y N] [--bay-size M] [--storey-height M] [--ducts N] [--no-clash-ducts] [--metres] [--seed N] [--json]
plumb convert <FILE> -o <OUT_IFC> [--json]          (v0.4)
plumb mcp [<FILE>]                                  without a file, the client opens one (v0.5.0)
plumb bench <FILE> [--runs N] [--json]
```

- `info --json`: the `ModelSummary`. Without `--json`, `project: <name>` comes before the line `schema:` when there is one (v0.5.0), and a Revit file adds a line `source: Revit <version>, build <build>, read with <reader>` (`unknown` for a missing version or build), then `partial read: the model is incomplete; the notes below say why` when `partial` (v0.4.2; v0.4.1 printed `partial read: some streams were not read whole`), then one line `note: <note>` per note (v0.4). Each of the summary's hints is a line `hint: <hint>` directly after the `elements:` line (v0.5.0). The text does not show the depths of undo and redo, which are always 0 here (v0.5.0).
- `convert` (v0.4): opens `<FILE>` and writes it with `Session::save(-o)`, so a Revit path for `-o` is an error. `--json`: `{"source": RevitSource or null, "entities": n, "elements": m, "bytes": b}`, with `n` = `file().len()`, `m` = `index().elements().len()` and `b` the number of bytes written (v0.4.2: the value `Session::save` returns, not the length of the target afterwards). Without `--json`: `wrote '<OUT_IFC>' (<n> entities, <m> elements)`. (v0.4.2) An unedited model is written as its pristine bytes (plumb-core Session semantics): for a Revit file the STEP text of the import, byte for byte `SOURCE_DATE_EPOCH=0 rvt-ifc <FILE>`; for an IFC file a byte copy of `<FILE>`. `b` in `--json` is the size of what was written. (v0.5.0) When elements are drawn as their bounding box, summary hint 4 follows as a line `hint: <hint>`, or as `"hints": [...]` in `--json`.
- Help texts call `<FILE>` a Revit (.rvt, .rfa) or IFC file, and element references `#id, id, GlobalId or eid:ElementId` (v0.4). `about`: "Inspect, search, clash-check, render, edit and convert Revit and IFC building models".
- (v0.5.0) `plumb <FILE>` without a subcommand, when that file exists, is the error `say what to do with the file, for example 'plumb info FILE'; run 'plumb --help' for the list`.
- `search`: builds a `Query` (`--type`, a comma-separated list of names (v0.5.0), repeated -> `types`; a blank name in a list is an error, as in `clash`; `--description` -> `description`; an empty `--name`, `--storey` or `--description` is no condition; `--guid` repeated -> `global_ids`; `--prop` splits at the first `=` for the value and at the first `.` of the left part for the pset; with nothing after the `=` it asks for the entries without a value (v0.5.0)). `--json`: the `SearchPage` of `Session::search_page`, with `Query::limit` set from `--limit` (none: every match is listed), as `{"count": n, "truncated": bool, "elements": [ElementRow, ...]}` (v0.4.2). `count` is every match, not the number listed; `truncated` is as in `search_page`; the keys and their meaning are the same as the MCP `query` filter reply. Text output (v0.4.2): the first line is `<count> element(s)` when `truncated` is false, and `<count> element(s) (showing <listed>)` when it is true, where `<listed>` is the number of elements printed, as the clash line `clashes: <total> (showing <listed>)` does; then one line per listed element, as before. (v0.5.0) Each hint is a line `hint: <hint>` after the first line.
- `show` (v0.5.0): the details of one or more elements, as the MCP `query` tool gives them for `element`. Every reference is resolved before anything is printed; one that does not resolve, or that has no row, is the error `element reference '<REF>' does not resolve` (exit 1, nothing on stdout). `--json`: `{"elements": [ElementDetails, ...]}`, one entry per reference, in the order given. Text: for each element, the line that `search` prints for it, then these lines indented by two spaces: `description: <text>`, `object type: <text>` and `tag: <text>`, each only when the element has one; `materials: ` and its materials as `'<name>' 0.150 m` or `'<name>'`, separated by `, `; `size: 0.800 m wide, 2.100 m high`; `in: ` and its host as a clash line names an element, `#<id> <type> '<name>'` (these three only when there is one); `bounds: ` and the box in metres as `info` prints it, or `bounds: none`; when parts stand for it, `shape: none of its own; the bounds are those of its <n> parts` (`1 part`); for a box shape `shape: drawn as its bounding box, because rvt-rs could not decode its shape`; and for each property set its name (followed by ` (from the type)` when it comes from the type), with one line `<name> = <value>` per property indented by four spaces. A value is printed as text without quotes, as a number, as `true` or `false`, or as `-` when it is null. An empty line separates two elements.
- `search --details` (v0.5.0): in place of its line, each listed element is printed as `show` prints it, with an empty line between the count (and hints) and the first, and between two elements; with `--json`, `elements` holds `ElementDetails` instead of `ElementRow`s. So one command answers questions such as "how high is each wall".
- Text from a model never starts a new line of text output (v0.5.0): in names, descriptions, tags, types, storeys, materials, property names and values, notes and hints, a line feed is printed as `\n`, a carriage return as `\r`, a tab as `\t` and any other control character as `\u{7}` with its hexadecimal code. The line separators U+2028 and U+2029 and the marks that turn the direction of a text (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069) are escaped in the same way, and so are the paths and the errors that are printed. A name with a line break could otherwise look like a second element. JSON has its own escapes.
- (v0.5.0) An option that takes a length takes a number of metres. Anything else, such as `5cm` or `0,05`, is an error that ends in `a length is a number of metres, such as 0.05`. A negative number after an option that takes a number is its value, so the error names the option and the value: `--bay-size must be a finite number > 0, got -3`, `invalid value '-1' for '--limit <N>': ...`.
- Help (v0.5.0): `plumb --help` ends with an example of every command that a user needs and with the keys of the JSON output, so that plumb can be used without a second help page. The help of `edit` ends with one example of every operation, in the JSON form that `--ops` takes, and says what the ids and the lengths mean, what a move takes along and what a delete leaves.
- `clash`: `--a` and `--b` are comma-separated type names for `Query::types` (`--a` default: every element); a blank name, as in `IfcWall,`, is an error (v0.5.0). The first line of text is `set A: <n> element(s); set B: <m> element(s)`, or, without `--b`, `set A: <n> element(s), checked against each other` (v0.5.0). `--json`: the `ClashReport` (limit as given, default none), including `truncated` (v0.4.2). The text line `clashes: <total> (showing <listed>)` is unchanged; when `box_shapes > 0` the next line is `box shapes: <n> of these clashes involve an element drawn as its bounding box, so they are possible clashes`, and the line of such a clash ends with ` [box shape]`; then each hint is a line `hint: <hint>`, before the clashes (v0.5.0). A clash is a line `  <a> <-> <b>  Hard overlap 0.1500 m at (<x>, <y>, <z>)`, or `Clearance distance 0.0300 m` in the same place for a clearance violation (v0.5.0; both said `distance` until v0.4.3, which is 0 for every hard clash). A hard clash with a box shape says `Possible overlap` instead of `Hard overlap`, because it is the box that overlaps. `--fail-on-clash`: exit status 2 when `total > 0` (after printing); (v0.5.0) exit status 3 when it is 0 and nothing was checked, that is `set_a` is 0, or `--b` is given and `set_b` is 0: a misspelled type in a nightly job is not "no clash".
- `render`: calls `plumb_core::check_write_target(-o)` first (v0.4.1: on `Err`, exit 1 with `error: <message>` and nothing written), then writes the PNG of `Session::render`; prints the output path.
- `edit`: (v0.5.0) the ops file is UTF-8, with or without a byte order mark, or UTF-16 (little or big endian) that starts with one, which is what Windows PowerShell writes; text that is neither is the error `cannot read ops file '<path>': ...`. Reads a JSON array of `EditOp`, applies it as one transaction, writes `-o` with `Session::save` (v0.4.2: when the ops list is empty or changes nothing, no transaction is recorded, so the input is written as its pristine bytes). (v0.4.3) The array is read through the strict JSON form of `EditOp`: an op given as an array, a key an op does not take, or a set_* op without `value`, is an error (exit 1, one `error:` line, which names the key when there is one, nothing written). `--json`: `{"changeset": Changeset, "entities": n}` where `n` is the saved file's entity count. (v0.5.0) The hints of `Session::left_behind` follow as lines `hint: <hint>`, or as `"hints": [...]` in `--json`.
- `gen`: calls `plumb_core::check_write_target(-o)` first (v0.4.1, like `render`), then writes `plumb_gen::generate` output (defaults from `GenOptions::default()`; `--metres` sets `millimetres: false`; `--no-clash-ducts` sets `clash_ducts: false`). `--json`: the `GenSummary` as an object with its field names.
- `mcp`: `plumb_mcp::Server::new(LoadingTools::open(<FILE>)).serve(stdin.lock(), stdout)` (v0.5.0), so `initialize`, `ping` and `tools/list` are answered while the model is loading; without a file, `LoadingTools::empty()`. When the input ends it calls `outcome`: a file given on the command line that could not be opened gives exit status 1 and the one line `error: cannot open '<FILE>': <error>` on stderr, as for every other command.
- `bench`: times each stage `--runs` times (default 5) in-process and reports medians in milliseconds: `parse` (`StepFile::parse` from bytes already in memory), `index` (`IfcIndex::build`), `geometry` (`product_meshes_without_openings` over all elements), `clash` (single-set test over all elements with meshes, tolerance 0.0, `fills_pairs` ignored), `render` (Iso, 800x600, all elements), `write` (`to_step_string`). `--json`: `{"file": path, "bytes": n, "runs": r, "entities": e, "elements": m, "meshes": k, "clashes": c, "parse_ms": ..., "index_ms": ..., "geometry_ms": ..., "clash_ms": ..., "render_ms": ..., "write_ms": ..., "parse_mb_per_s": ...}`. `file` is the path exactly as given on the command line; `bytes` the file size; `entities` the parsed file's `len()`; `elements` the index's `elements().len()`; `meshes` the number of elements whose result is `Ok(Some(_))`; `clashes` the number of clashes the clash stage finds; `parse_mb_per_s` = `bytes / 1e6 / (parse_ms / 1000)`. Geometry uses `GeomOptions` with the index's length and angle scales, as `Session::mesh` does; render items are coloured with `color_for_type`, none highlighted. The CLI may depend on plumb-step, plumb-geom, plumb-clash and plumb-render directly for `bench`. Without `--json`, `bench` prints one line per stage with its median.
- `bench` on a Revit file (v0.4): an `import` stage runs first, `plumb_rvt::import_bytes` on the file's bytes already in memory, timed `--runs` times like the other stages; `parse` then parses the last import's STEP text, and the session the later stages use is built from that text (`StepFile::parse` and `Session::from_file`), so the file is imported exactly `runs` times. An IFC file has no import stage. `--json` gains `"source_format"` (`"revit"` or `"ifc"`), `"import_ms"` (the median, or `null` for IFC) and `"step_bytes"` (the length of the STEP text parsed; `bytes` for IFC); `bytes` stays the input file's size, and `parse_mb_per_s` becomes `step_bytes / 1e6 / (parse_ms / 1000)`. Without `--json`, an `import` line comes before `parse` for a Revit file.

### Acceptance checklist (plumb-cli)

v0.4.3: `edit --ops` with an op given as an array, an op key such as `valeu`, `junk` or `force` (also after a valid op), or a `set_tag` without `value`, exits 1 with one `error:` line naming the key and writes nothing; `null` still clears and known keys still apply.

v0.4.2: `convert --json` to `/dev/null` (unix) reports the bytes written; the `search` count, `truncated` and text line; the `clash` `truncated` flag; CLI `search` and MCP `query` agree; MCP `clash` agrees with the CLI. The v0.4.1 test `search_limit_zero_returns_nothing` (`crates/plumb-cli/tests/impl_search.rs`) pinned the old meaning of `count` under a limit and is updated to the v0.4.2 rule: every match counted, `truncated` true, no elements listed.

v0.4.1: no subcommand writes a Revit file. `render -o` and `gen -o` refuse a `.rvt` name (nothing created), an existing Revit file (unchanged), a compound file under another name (unchanged), the name `.rvt`, and a dangling link to a `.rvt` path (no file created behind it), each with exit 1 and one `error:` line that mentions Revit; they still write to ordinary paths. `convert` and `edit` refuse the name `.rvt` and a dangling link to a `.rvt` path through `Session::save`.

`--version`; each subcommand's `--json` output on a generated model (counts, clash totals equal to `expected_duct_beam_clashes`, edit round trip, gen summary); `--fail-on-clash` exit status; errors (missing file, bad ops JSON) exit 1 with `error:` on stderr; `render` writes a decodable PNG of the requested size; `mcp` answers `initialize`, `tools/list` (four tools) and a `query` call over stdin/stdout.

v0.4, on `fixtures/rvt/synthetic-2024.rvt`: `info --json` has `source.version` 2024 and `source.reader` "rvt-rs 0.29.0"; `info` text has the `source:` line; `convert -o x.ifc --json` (the written file re-opens as IFC with the same entity count) and `convert -o x.rvt` (exit 1, `error:`, nothing written); `bench --runs 1 --json` has `source_format` "revit", a numeric `import_ms` and `step_bytes` equal to the size of `fixtures/rvt/synthetic-2024.ifc`; on an IFC file `source_format` "ifc", `import_ms` null and `step_bytes` equal to `bytes`; `mcp` on the synthetic file answers a `query` summary with its `source`. (v0.4.2) `convert` of the synthetic Revit file equals `fixtures/rvt/synthetic-2024.ifc` byte for byte; `convert` of an unedited IFC file is a byte copy and `--json` `bytes` is its size; `edit` with `[]` writes the input bytes; `convert -o x.rvt` still fails and writes nothing.
