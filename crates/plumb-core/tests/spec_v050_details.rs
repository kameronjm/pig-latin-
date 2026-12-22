//! Acceptance tests for the details, the summary, the clash hints and the rounded numbers of JSON
//! (v0.5.0, contract section B: ElementDetails, ModelSummary, ClashReport::hints, a door or window
//! in a curtain wall, and the rounding of metres in JSON; docs/ARCHITECTURE.md, plumb-core
//! "Details", "Parts", "Hints" and "Rounding").

use plumb_core::{ClashSpec, PlumbTools, Query, Session};
use plumb_mcp::{Content, ToolHandler};
use serde_json::{json, Value as Json};

/// A model written as STEP text, one entity per call. Ids start at 100; `#1` to `#6` are the
/// project, the units, the geometric context and the origin that every model needs.
struct Model {
    schema: &'static str,
    text: String,
    next: u64,
}

/// The placement and the product definition shape of a box, by their ids.
#[derive(Clone, Copy)]
struct Shape {
    placement: u64,
    definition: u64,
}

/// A 22-character GlobalId for entity `id`.
fn gid(id: u64) -> String {
    format!("{id:022}")
}

/// `#a,#b,...` for the ids given.
fn refs(ids: &[u64]) -> String {
    ids.iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Numbers in STEP form, as Rust's `{:?}` writes them (`1.0`, never `1`).
fn numbers(values: &[f64]) -> String {
    values
        .iter()
        .map(|v| format!("{v:?}"))
        .collect::<Vec<_>>()
        .join(",")
}

impl Model {
    /// A model of `schema` ("IFC4" or "IFC2X3") whose project is named `project` (`$` for none),
    /// with lengths in millimetres or in metres.
    fn new(schema: &'static str, project: Option<&str>, millimetres: bool) -> Model {
        let name = project.map_or_else(|| "$".to_string(), |p| format!("'{p}'"));
        let prefix = if millimetres { ".MILLI." } else { "$" };
        let text = format!(
            "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('{schema}'));\nENDSEC;\nDATA;\n\
             #1=IFCPROJECT('{}',$,{name},$,$,$,$,(#3),#2);\n\
             #2=IFCUNITASSIGNMENT((#4));\n\
             #3=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#5,$);\n\
             #4=IFCSIUNIT(*,.LENGTHUNIT.,{prefix},.METRE.);\n\
             #5=IFCAXIS2PLACEMENT3D(#6,$,$);\n\
             #6=IFCCARTESIANPOINT((0.,0.,0.));\n",
            gid(1)
        );
        Model {
            schema,
            text,
            next: 100,
        }
    }

    /// Appends `#id=text;` under the next id and returns that id.
    fn add(&mut self, text: String) -> u64 {
        let id = self.next;
        self.next += 1;
        self.text += &format!("#{id}={text};\n");
        id
    }

    /// The GlobalId that the next entity gets, so an entity can name itself.
    fn next_gid(&self) -> String {
        gid(self.next)
    }

    /// A box with its lowest corner at `at` and its sides `size` (both in model units): a
    /// placement and a product definition shape, whose body is the extrusion of a rectangle.
    fn cuboid(&mut self, at: [f64; 3], size: [f64; 3]) -> Shape {
        // The rectangle is centred on the placement, and the extrusion goes up from it.
        let centre = [at[0] + size[0] / 2.0, at[1] + size[1] / 2.0, at[2]];
        let point = self.add(format!("IFCCARTESIANPOINT(({}))", numbers(&centre)));
        let axis = self.add(format!("IFCAXIS2PLACEMENT3D(#{point},$,$)"));
        let placement = self.add(format!("IFCLOCALPLACEMENT($,#{axis})"));
        let rectangle = self.add(format!(
            "IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{:?},{:?})",
            size[0], size[1]
        ));
        let up = self.add("IFCDIRECTION((0.,0.,1.))".to_string());
        let solid = self.add(format!(
            "IFCEXTRUDEDAREASOLID(#{rectangle},$,#{up},{:?})",
            size[2]
        ));
        let body = self.add(format!(
            "IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#{solid}))"
        ));
        let definition = self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{body}))"));
        Shape {
            placement,
            definition,
        }
    }

    /// The attributes after the representation of an element that has no attribute of its own
    /// but the tag (and, in IFC4, the predefined type).
    fn plain_tail(&self) -> &'static str {
        if self.schema == "IFC4" {
            "$,$"
        } else {
            "$"
        }
    }

    /// An element of type `ty` named `name`, placed by `shape` when it has one, with the
    /// attributes after its representation given as `tail`.
    fn element(&mut self, ty: &str, name: &str, shape: Option<Shape>, tail: &str) -> u64 {
        let (placement, definition) = match shape {
            Some(s) => (format!("#{}", s.placement), format!("#{}", s.definition)),
            None => ("$".to_string(), "$".to_string()),
        };
        let g = self.next_gid();
        self.add(format!(
            "{ty}('{g}',$,'{name}',$,$,{placement},{definition},{tail})"
        ))
    }

    /// An element with no attribute of its own, such as a wall, a curtain wall, a member or a
    /// plate.
    fn plain(&mut self, ty: &str, name: &str, shape: Option<Shape>) -> u64 {
        let tail = self.plain_tail();
        self.element(ty, name, shape, tail)
    }

    /// A door or window whose overall height and width are the texts given (a number, or `$` and
    /// other text to test a missing or wrong argument).
    fn filler(
        &mut self,
        ty: &str,
        name: &str,
        shape: Option<Shape>,
        height: &str,
        width: &str,
    ) -> u64 {
        let tail = format!("$,{height},{width},$,$,$");
        self.element(ty, name, shape, &tail)
    }

    /// A relationship of type `ty` whose arguments after the four common ones are `args`.
    fn relate(&mut self, ty: &str, args: &str) -> u64 {
        let g = self.next_gid();
        self.add(format!("{ty}('{g}',$,$,$,{args})"))
    }

    /// Puts `filler` (a door or window) into an opening of `wall`.
    fn hosted(&mut self, wall: u64, filler: u64) {
        let tail = self.plain_tail();
        let opening = self.element("IFCOPENINGELEMENT", "Opening", None, tail);
        self.relate("IFCRELVOIDSELEMENT", &format!("#{wall},#{opening}"));
        self.relate("IFCRELFILLSELEMENT", &format!("#{opening},#{filler}"));
    }

    /// Makes `parts` the parts of `whole`.
    fn aggregate(&mut self, whole: u64, parts: &[u64]) {
        self.relate("IFCRELAGGREGATES", &format!("#{whole},({})", refs(parts)));
    }

    /// A material of the model's schema.
    fn material(&mut self, name: &str) -> u64 {
        let text = if self.schema == "IFC4" {
            format!("IFCMATERIAL('{name}',$,$)")
        } else {
            format!("IFCMATERIAL('{name}')")
        };
        self.add(text)
    }

    /// One material, with no layers, given to `objects`.
    fn material_of(&mut self, name: &str, objects: &[u64]) {
        let material = self.material(name);
        self.relate(
            "IFCRELASSOCIATESMATERIAL",
            &format!("({}),#{material}", refs(objects)),
        );
    }

    /// A layer set of `(material name, thickness text)`, in that order, given to `objects`.
    fn layered(&mut self, layers: &[(&str, &str)], objects: &[u64]) {
        let mut ids = Vec::new();
        for &(name, thickness) in layers {
            let material = self.material(name);
            let text = if self.schema == "IFC4" {
                format!("IFCMATERIALLAYER(#{material},{thickness},$,$,$,$,$)")
            } else {
                format!("IFCMATERIALLAYER(#{material},{thickness},$)")
            };
            ids.push(self.add(text));
        }
        let set = self.add(format!("IFCMATERIALLAYERSET(({}),'Layers',$)", refs(&ids)));
        let extent = if self.schema == "IFC4" { ",$" } else { "" };
        let usage = self.add(format!(
            "IFCMATERIALLAYERSETUSAGE(#{set},.AXIS2.,.POSITIVE.,0.0{extent})"
        ));
        self.relate(
            "IFCRELASSOCIATESMATERIAL",
            &format!("({}),#{usage}", refs(objects)),
        );
    }

    /// A wall type (IFC4 only) that the wall `objects` are of.
    fn wall_type(&mut self, name: &str, objects: &[u64]) -> u64 {
        let g = self.next_gid();
        let kind = self.add(format!(
            "IFCWALLTYPE('{g}',$,'{name}',$,$,$,$,$,$,.STANDARD.)"
        ));
        self.relate(
            "IFCRELDEFINESBYTYPE",
            &format!("({}),#{kind}", refs(objects)),
        );
        kind
    }

    /// The model as a session. The model must not be used after this.
    fn open(mut self) -> Session {
        self.text += "ENDSEC;\nEND-ISO-10303-21;\n";
        Session::from_bytes(self.text.as_bytes()).expect("the model opens")
    }
}

/// True when two metres agree to a nanometre; the model's own arithmetic is not exact.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn json_of(value: &impl serde::Serialize) -> Json {
    serde_json::to_value(value).expect("serializes")
}

/// A query for the types named.
fn types(names: &[&str]) -> Query {
    Query {
        types: names.iter().map(|n| (*n).to_string()).collect(),
        ..Query::default()
    }
}

/// The text of a successful tool call, read as JSON.
fn call(tools: &mut PlumbTools, name: &str, arguments: Json) -> Json {
    let result = tools.call(name, arguments);
    assert!(!result.is_error, "{result:?}");
    match &result.content[0] {
        Content::Text(text) => serde_json::from_str(text).expect("JSON"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn layers_in_millimetres_are_listed_in_metres() {
    let mut model = Model::new("IFC4", None, true);
    let shape = model.cuboid([0.0; 3], [3000.0, 200.0, 2800.0]);
    let wall = model.plain("IFCWALL", "Wall", Some(shape));
    model.layered(&[("Concrete", "200.0"), ("Insulation", "100.0")], &[wall]);
    let mut session = model.open();
    let details = session.details(wall).expect("the wall");
    let names: Vec<&str> = details.materials.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["Concrete", "Insulation"]);
    let thickness: Vec<f64> = details
        .materials
        .iter()
        .filter_map(|m| m.thickness)
        .collect();
    assert_eq!(thickness.len(), 2, "{thickness:?}");
    assert!(
        close(thickness[0], 0.2) && close(thickness[1], 0.1),
        "{thickness:?}"
    );
    assert_eq!(
        json_of(&details)["materials"],
        json!([
            {"name": "Concrete", "thickness": 0.2},
            {"name": "Insulation", "thickness": 0.1}
        ])
    );
}

#[test]
fn one_material_without_layers_has_no_thickness() {
    let mut model = Model::new("IFC4", None, false);
    let shape = model.cuboid([0.0; 3], [1.0; 3]);
    let pane = model.plain("IFCWALL", "Pane", Some(shape));
    model.material_of("Glass", &[pane]);
    let mut session = model.open();
    let details = session.details(pane).expect("the wall");
    assert_eq!(details.materials.len(), 1);
    assert_eq!(details.materials[0].name, "Glass");
    assert!(details.materials[0].thickness.is_none());
}

#[test]
fn an_element_without_materials_takes_those_of_its_type() {
    let mut model = Model::new("IFC4", None, false);
    let shape = model.cuboid([0.0; 3], [1.0; 3]);
    let wall = model.plain("IFCWALL", "Wall", Some(shape));
    // The layers belong to the type object, and the wall has none of its own.
    let kind = model.wall_type("Brick wall type", &[wall]);
    model.layered(&[("Brick", "0.1")], &[kind]);
    let mut session = model.open();
    let details = session.details(wall).expect("the wall");
    let names: Vec<&str> = details.materials.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["Brick"]);
    let thickness = details.materials[0].thickness.expect("a thickness");
    assert!(close(thickness, 0.1), "{thickness}");
}

#[test]
fn an_element_without_materials_has_no_materials_key() {
    let mut model = Model::new("IFC4", None, false);
    let shape = model.cuboid([0.0; 3], [1.0; 3]);
    let wall = model.plain("IFCWALL", "Bare wall", Some(shape));
    let mut session = model.open();
    let details = session.details(wall).expect("the wall");
    assert!(details.materials.is_empty());
    assert!(json_of(&details).get("materials").is_none());
}

#[test]
fn an_ifc2x3_layer_in_millimetres_is_a_quarter_metre() {
    let mut model = Model::new("IFC2X3", None, true);
    let shape = model.cuboid([0.0; 3], [3000.0, 250.0, 2800.0]);
    let wall = model.plain("IFCWALL", "Wall", Some(shape));
    model.layered(&[("Plaster", "250.0")], &[wall]);
    let mut session = model.open();
    let details = session.details(wall).expect("the wall");
    assert_eq!(details.materials.len(), 1);
    assert_eq!(details.materials[0].name, "Plaster");
    let thickness = details.materials[0].thickness.expect("a thickness");
    assert!(close(thickness, 0.25), "{thickness}");
    assert_eq!(json_of(&details)["materials"][0]["thickness"], json!(0.25));
}

#[test]
fn a_layer_without_a_thickness_has_none_and_is_still_listed() {
    let mut model = Model::new("IFC4", None, false);
    let shape = model.cuboid([0.0; 3], [1.0; 3]);
    let wall = model.plain("IFCWALL", "Wall", Some(shape));
    model.layered(&[("Concrete", "$")], &[wall]);
    let mut session = model.open();
    let details = session.details(wall).expect("the wall");
    assert_eq!(details.materials.len(), 1);
    assert_eq!(details.materials[0].name, "Concrete");
    assert!(details.materials[0].thickness.is_none());
}

#[test]
fn a_door_in_millimetres_states_its_size_in_metres() {
    let mut model = Model::new("IFC4", None, true);
    let shape = model.cuboid([0.0; 3], [900.0, 100.0, 2100.0]);
    let door = model.filler("IFCDOOR", "Door", Some(shape), "2100.0", "900.0");
    let mut session = model.open();
    let details = session.details(door).expect("the door");
    let size = details.size.expect("a size");
    assert!(
        close(size.width, 0.9) && close(size.height, 2.1),
        "{size:?}"
    );
    assert_eq!(
        json_of(&details)["size"],
        json!({"width": 0.9, "height": 2.1})
    );
}

#[test]
fn a_window_in_ifc2x3_states_its_size_and_the_wall_it_is_in() {
    let mut model = Model::new("IFC2X3", None, true);
    let wall_shape = model.cuboid([0.0; 3], [3000.0, 200.0, 2800.0]);
    let wall = model.plain("IFCWALL", "Wall A", Some(wall_shape));
    let window_shape = model.cuboid([500.0, 0.0, 900.0], [1200.0, 200.0, 1000.0]);
    let window = model.filler(
        "IFCWINDOW",
        "Window",
        Some(window_shape),
        "1000.0",
        "1200.0",
    );
    model.hosted(wall, window);
    let mut session = model.open();
    let details = session.details(window).expect("the window");
    let size = details.size.expect("a size");
    assert!(
        close(size.width, 1.2) && close(size.height, 1.0),
        "{size:?}"
    );
    let host = details.host.as_ref().expect("a host");
    assert_eq!(host.id, wall);
    assert_eq!(host.ifc_type, "IfcWall");
    assert_eq!(host.name.as_deref(), Some("Wall A"));
    let json = json_of(&details);
    assert_eq!(json["size"]["width"], json!(1.2));
    assert_eq!(json["host"]["id"], json!(wall));
}

#[test]
fn a_size_with_a_missing_or_text_argument_is_none() {
    let mut model = Model::new("IFC4", None, false);
    let first = model.cuboid([0.0, 0.0, 0.0], [0.9, 0.1, 2.1]);
    let no_height = model.filler("IFCDOOR", "No height", Some(first), "$", "0.9");
    let second = model.cuboid([2.0, 0.0, 0.0], [0.9, 0.1, 2.1]);
    let text_height = model.filler("IFCDOOR", "Text height", Some(second), "'2.1'", "0.9");
    let mut session = model.open();
    for id in [no_height, text_height] {
        let details = session.details(id).expect("the door");
        assert!(details.size.is_none(), "#{id}");
        assert!(json_of(&details).get("size").is_none(), "#{id}");
    }
}

#[test]
fn a_door_names_the_wall_it_sits_in_as_its_host() {
    let mut model = Model::new("IFC4", None, false);
    let wall_shape = model.cuboid([0.0; 3], [3.0, 0.2, 2.8]);
    let wall = model.plain("IFCWALL", "Wall A", Some(wall_shape));
    let door_shape = model.cuboid([0.5, 0.0, 0.0], [0.9, 0.2, 2.1]);
    let door = model.filler("IFCDOOR", "Door", Some(door_shape), "2.1", "0.9");
    model.hosted(wall, door);
    let mut session = model.open();
    let details = session.details(door).expect("the door");
    let host = details.host.expect("a host");
    assert_eq!(host.id, wall);
    assert_eq!(host.ifc_type, "IfcWall");
    assert_eq!(host.name.as_deref(), Some("Wall A"));
    // The wall has no host, so the key is left out.
    let wall_details = session.details(wall).expect("the wall");
    assert!(wall_details.host.is_none());
    assert!(json_of(&wall_details).get("host").is_none());
}

#[test]
fn a_curtain_wall_has_the_parts_and_the_bounds_of_its_parts() {
    let mut model = Model::new("IFC4", None, false);
    let curtain = model.plain("IFCCURTAINWALL", "Curtain", None);
    let first_shape = model.cuboid([0.0, 0.0, 0.0], [1.0, 0.1, 3.0]);
    let first = model.plain("IFCMEMBER", "Mullion 1", Some(first_shape));
    let second_shape = model.cuboid([2.0, 0.0, 0.0], [1.0, 0.1, 3.0]);
    let second = model.plain("IFCMEMBER", "Mullion 2", Some(second_shape));
    let third_shape = model.cuboid([1.2, 0.0, 0.5], [0.5, 0.1, 1.0]);
    let third = model.plain("IFCPLATE", "Plate", Some(third_shape));
    model.aggregate(curtain, &[first, second, third]);
    let mut session = model.open();
    let details = session.details(curtain).expect("the curtain wall");
    assert_eq!(details.parts, 3);
    let bounds = details.bounds.expect("the bounds of the parts");
    assert!(
        bounds.min.iter().all(|v| close(*v, 0.0))
            && close(bounds.max[0], 3.0)
            && close(bounds.max[1], 0.1)
            && close(bounds.max[2], 3.0),
        "{bounds:?}"
    );
    let json = json_of(&details);
    assert_eq!(json["parts"], json!(3));
    assert_eq!(
        json["bounds"],
        json!({"min": [0.0, 0.0, 0.0], "max": [3.0, 0.1, 3.0]})
    );
}

#[test]
fn a_curtain_wall_with_one_part_counts_one() {
    let mut model = Model::new("IFC4", None, false);
    let curtain = model.plain("IFCCURTAINWALL", "Curtain", None);
    let plate_shape = model.cuboid([5.0, 0.0, 0.0], [2.0, 0.2, 4.0]);
    let plate = model.plain("IFCPLATE", "Plate", Some(plate_shape));
    model.aggregate(curtain, &[plate]);
    let mut session = model.open();
    let details = session.details(curtain).expect("the curtain wall");
    assert_eq!(details.parts, 1);
    assert_eq!(json_of(&details)["parts"], json!(1));
    assert_eq!(
        json_of(&details)["bounds"],
        json!({"min": [5.0, 0.0, 0.0], "max": [7.0, 0.2, 4.0]})
    );
}

#[test]
fn parts_are_counted_only_for_an_element_without_its_own_shape() {
    let mut model = Model::new("IFC4", None, false);
    let curtain = model.plain("IFCCURTAINWALL", "Empty curtain", None);
    let wall_shape = model.cuboid([0.0; 3], [1.0; 3]);
    let wall = model.plain("IFCWALL", "Wall", Some(wall_shape));
    let part_shape = model.cuboid([2.0, 0.0, 0.0], [1.0; 3]);
    let part = model.plain("IFCPLATE", "Plate", Some(part_shape));
    model.aggregate(wall, &[part]);
    let mut session = model.open();
    let curtain_details = session.details(curtain).expect("the curtain wall");
    assert_eq!(curtain_details.parts, 0);
    assert!(curtain_details.bounds.is_none());
    assert!(json_of(&curtain_details).get("parts").is_none());
    let wall_details = session.details(wall).expect("the wall");
    assert_eq!(wall_details.parts, 0);
    assert!(json_of(&wall_details).get("parts").is_none());
}

#[test]
fn bounds_in_json_are_rounded_to_a_micrometre() {
    let mut model = Model::new("IFC4", None, false);
    let shape = model.cuboid([0.1234567, 0.0, 0.0], [1.0; 3]);
    let wall = model.plain("IFCWALL", "Wall", Some(shape));
    let mut session = model.open();
    let details = session.details(wall).expect("the wall");
    let bounds = details.bounds.expect("bounds");
    // The struct keeps the full value; only the JSON is rounded.
    assert!(
        close(bounds.min[0], 0.1234567) && close(bounds.max[0], 1.1234567),
        "{bounds:?}"
    );
    let json = json_of(&details);
    assert_eq!(json["bounds"]["min"][0], json!(0.123457));
    assert_eq!(json["bounds"]["max"][0], json!(1.123457));
}

#[test]
fn thickness_and_size_in_json_are_rounded_to_a_micrometre() {
    let mut model = Model::new("IFC4", None, false);
    let wall_shape = model.cuboid([0.0; 3], [1.0; 3]);
    let wall = model.plain("IFCWALL", "Wall", Some(wall_shape));
    model.layered(&[("Render", "0.1234567")], &[wall]);
    let door_shape = model.cuboid([3.0, 0.0, 0.0], [0.9876543, 0.1, 2.1234567]);
    let door = model.filler(
        "IFCDOOR",
        "Door",
        Some(door_shape),
        "2.1234567",
        "0.9876543",
    );
    let mut session = model.open();
    let json = json_of(&session.details(wall).expect("the wall"));
    assert_eq!(json["materials"][0]["thickness"], json!(0.123457));
    let json = json_of(&session.details(door).expect("the door"));
    assert_eq!(json["size"], json!({"width": 0.987654, "height": 2.123457}));
}

#[test]
fn overlap_and_point_in_json_are_rounded_to_a_micrometre() {
    let mut model = Model::new("IFC4", None, false);
    let first_shape = model.cuboid([0.0; 3], [1.0; 3]);
    model.plain("IFCWALL", "First", Some(first_shape));
    let second_shape = model.cuboid([0.8765433, 0.0, 0.0], [1.0; 3]);
    model.plain("IFCWALL", "Second", Some(second_shape));
    let mut session = model.open();
    let report = json_of(&session.clash(&ClashSpec::default()));
    // The boxes share x from 0.8765433 to 1.0 (overlap 0.1234567) and all of y and z.
    assert_eq!(report["clashes"][0]["overlap"], json!(0.123457));
    assert_eq!(report["clashes"][0]["point"], json!([0.938272, 0.5, 0.5]));
}

#[test]
fn the_summary_names_the_project() {
    let mut model = Model::new("IFC4", Some("Tower"), false);
    let shape = model.cuboid([0.0; 3], [1.0; 3]);
    model.plain("IFCWALL", "Wall", Some(shape));
    let mut session = model.open();
    let summary = session.summary();
    assert_eq!(summary.project.as_deref(), Some("Tower"));
    assert_eq!(json_of(&summary)["project"], json!("Tower"));
}

#[test]
fn a_project_without_a_name_is_left_out_of_the_summary() {
    let mut model = Model::new("IFC2X3", None, false);
    let shape = model.cuboid([0.0; 3], [1.0; 3]);
    model.plain("IFCWALL", "Wall", Some(shape));
    let mut session = model.open();
    let summary = session.summary();
    assert!(summary.project.is_none());
    assert!(json_of(&summary).get("project").is_none());
}

#[test]
fn one_element_without_a_shape_gives_a_singular_hint() {
    let mut model = Model::new("IFC4", None, false);
    let curtain = model.plain("IFCCURTAINWALL", "Curtain", None);
    let plate_shape = model.cuboid([0.0; 3], [1.0; 3]);
    let plate = model.plain("IFCPLATE", "Plate", Some(plate_shape));
    model.aggregate(curtain, &[plate]);
    let mut session = model.open();
    let spec = ClashSpec {
        a: types(&["IfcCurtainWall"]),
        ..ClashSpec::default()
    };
    let report = session.clash(&spec);
    assert_eq!(
        report.hints,
        ["1 element of set A has no shape of its own, so its 1 part is checked."]
    );
}

#[test]
fn many_elements_without_a_shape_give_a_plural_hint() {
    let mut model = Model::new("IFC4", None, false);
    let mut parts = Vec::new();
    for k in 0..5 {
        let shape = model.cuboid([f64::from(k) * 2.0, 0.0, 0.0], [1.0; 3]);
        parts.push(model.plain("IFCPLATE", "Plate", Some(shape)));
    }
    let first = model.plain("IFCCURTAINWALL", "Curtain 1", None);
    let second = model.plain("IFCCURTAINWALL", "Curtain 2", None);
    model.aggregate(first, &parts[..3]);
    model.aggregate(second, &parts[3..]);
    let mut session = model.open();
    let spec = ClashSpec {
        a: types(&["IfcCurtainWall"]),
        ..ClashSpec::default()
    };
    let report = session.clash(&spec);
    assert_eq!(
        report.hints,
        ["2 elements of set A have no shape of their own, so their 5 parts are checked."]
    );
}

#[test]
fn the_hint_for_set_a_comes_before_the_one_for_set_b() {
    let mut model = Model::new("IFC4", None, false);
    let curtain = model.plain("IFCCURTAINWALL", "Curtain", None);
    let plate_shape = model.cuboid([0.0; 3], [1.0; 3]);
    let plate = model.plain("IFCPLATE", "Plate", Some(plate_shape));
    model.aggregate(curtain, &[plate]);
    let wall = model.plain("IFCWALL", "Blank wall", None);
    let first_shape = model.cuboid([5.0, 0.0, 0.0], [1.0; 3]);
    let first = model.plain("IFCPLATE", "Plate 1", Some(first_shape));
    let second_shape = model.cuboid([7.0, 0.0, 0.0], [1.0; 3]);
    let second = model.plain("IFCPLATE", "Plate 2", Some(second_shape));
    model.aggregate(wall, &[first, second]);
    let mut session = model.open();
    let spec = ClashSpec {
        a: types(&["IfcCurtainWall"]),
        b: Some(types(&["IfcWall"])),
        ..ClashSpec::default()
    };
    let report = session.clash(&spec);
    assert_eq!(
        report.hints,
        [
            "1 element of set A has no shape of its own, so its 1 part is checked.",
            "1 element of set B has no shape of its own, so its 2 parts are checked.",
        ]
    );
}

#[test]
fn elements_with_a_shape_give_no_hint() {
    let mut model = Model::new("IFC4", None, false);
    let wall_shape = model.cuboid([0.0; 3], [1.0; 3]);
    let wall = model.plain("IFCWALL", "Wall", Some(wall_shape));
    let part_shape = model.cuboid([0.0, 0.0, 3.0], [1.0; 3]);
    let part = model.plain("IFCPLATE", "Plate", Some(part_shape));
    model.aggregate(wall, &[part]);
    let mut session = model.open();
    let spec = ClashSpec {
        a: types(&["IfcWall"]),
        ..ClashSpec::default()
    };
    let report = session.clash(&spec);
    assert!(report.hints.is_empty(), "{:?}", report.hints);
    assert!(json_of(&report).get("hints").is_none());
}

#[test]
fn there_is_no_hint_when_the_query_matches_every_part_itself() {
    let mut model = Model::new("IFC4", None, false);
    let curtain = model.plain("IFCCURTAINWALL", "Curtain", None);
    let member_shape = model.cuboid([0.0; 3], [1.0, 0.1, 3.0]);
    let member = model.plain("IFCMEMBER", "Mullion", Some(member_shape));
    let plate_shape = model.cuboid([2.0, 0.0, 0.0], [1.0, 0.1, 3.0]);
    let plate = model.plain("IFCPLATE", "Plate", Some(plate_shape));
    model.aggregate(curtain, &[member, plate]);
    let mut session = model.open();
    let mut hints = |names: &[&str]| {
        let report = session.clash(&ClashSpec {
            a: types(names),
            ..ClashSpec::default()
        });
        (report.set_a, report.hints)
    };
    // The plate is only in set A because it stands for the curtain wall.
    assert_eq!(
        hints(&["IfcCurtainWall", "IfcMember"]),
        (
            2,
            vec!["1 element of set A has no shape of its own, so its 2 parts are checked.".into()]
        )
    );
    assert_eq!(
        hints(&["IfcCurtainWall", "IfcMember", "IfcPlate"]),
        (2, vec![])
    );
}

#[test]
fn a_door_and_a_window_in_a_curtain_wall_are_not_checked_against_its_parts() {
    let mut model = Model::new("IFC4", None, false);
    let curtain = model.plain("IFCCURTAINWALL", "Curtain", None);
    let plate_shape = model.cuboid([0.0, 0.0, 0.0], [1.0, 0.1, 2.0]);
    let plate = model.plain("IFCPLATE", "Plate", Some(plate_shape));
    model.aggregate(curtain, &[plate]);
    let door_shape = model.cuboid([0.5, 0.0, 0.0], [1.0, 0.1, 2.0]);
    let door = model.filler("IFCDOOR", "Door", Some(door_shape), "2.0", "1.0");
    model.hosted(curtain, door);
    // A second curtain wall, whose window overlaps its plate and nothing else.
    let second_curtain = model.plain("IFCCURTAINWALL", "Curtain 2", None);
    let second_plate_shape = model.cuboid([5.5, 0.0, 0.0], [1.0, 0.1, 2.0]);
    let second_plate = model.plain("IFCPLATE", "Plate 2", Some(second_plate_shape));
    model.aggregate(second_curtain, &[second_plate]);
    let window_shape = model.cuboid([5.0, 0.0, 0.0], [1.0, 0.1, 2.0]);
    let window = model.filler("IFCWINDOW", "Window", Some(window_shape), "2.0", "1.0");
    model.hosted(second_curtain, window);
    // A wall with a shape of its own, which the door does overlap.
    let wall_shape = model.cuboid([1.2, 0.0, 0.0], [1.0, 0.1, 2.0]);
    let wall = model.plain("IFCWALL", "Wall", Some(wall_shape));
    let mut session = model.open();
    let report = session.clash(&ClashSpec::default());
    // Without the rule the door and the window would clash with their plates as well (3 in all).
    assert_eq!(report.total, 1, "{:?}", report.clashes);
    let pair = report.clashes.first().map(|c| {
        let mut ids = [c.a.id, c.b.id];
        ids.sort_unstable();
        ids
    });
    let mut want = [door, wall];
    want.sort_unstable();
    assert_eq!(pair, Some(want));
}

#[test]
fn the_tools_return_the_new_members_and_rounded_numbers() {
    let mut model = Model::new("IFC4", Some("Tower"), false);
    let wall_shape = model.cuboid([0.1234567, 0.0, 0.0], [3.0, 0.2, 2.8]);
    let wall = model.plain("IFCWALL", "Wall A", Some(wall_shape));
    let door_shape = model.cuboid([0.5, 0.0, 0.0], [0.9, 0.2, 2.1]);
    let door = model.filler("IFCDOOR", "Door", Some(door_shape), "2.1", "0.9");
    model.hosted(wall, door);
    let curtain = model.plain("IFCCURTAINWALL", "Curtain", None);
    let plate_shape = model.cuboid([10.0, 0.0, 0.0], [1.0, 0.1, 1.0]);
    let plate = model.plain("IFCPLATE", "Plate", Some(plate_shape));
    model.aggregate(curtain, &[plate]);
    let mut tools = PlumbTools::new(model.open());

    let summary = call(&mut tools, "query", json!({}));
    assert_eq!(summary["project"], json!("Tower"));

    let details = call(&mut tools, "query", json!({"element": format!("#{door}")}));
    assert_eq!(details["size"], json!({"width": 0.9, "height": 2.1}));
    assert_eq!(details["host"]["id"], json!(wall));

    let filtered = call(
        &mut tools,
        "query",
        json!({"filter": {"types": ["IfcWall"]}, "bounds": true}),
    );
    let rows = filtered["elements"].as_array().expect("rows");
    let row = rows
        .iter()
        .find(|e| e["name"] == "Wall A")
        .expect("the wall");
    assert_eq!(row["bounds"]["min"][0], json!(0.123457));
    assert_eq!(row["bounds"]["max"][0], json!(3.123457));

    let report = call(
        &mut tools,
        "clash",
        json!({"a": {"types": ["IfcCurtainWall"]}}),
    );
    assert_eq!(
        report["hints"],
        json!(["1 element of set A has no shape of its own, so its 1 part is checked."])
    );
}
