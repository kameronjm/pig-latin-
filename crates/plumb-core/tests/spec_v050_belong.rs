//! Acceptance tests for what belongs together in `Session::clash` and for the order of its report
//! (v0.5.0, docs/ARCHITECTURE.md, plumb-core `clash(spec)`). Elements that the
//! file joins (ports, direct connections, paths, realizing elements), a door and the wall or
//! curtain wall it fills, and an element and its parts are not reported. Everything else is.

use plumb_core::{ClashKind, ClashReport, ClashSpec, Query, Session};

/// A STEP model written by the tests. Product `id` gets its geometry from `100000 + 20 * id` on,
/// and relations from 500001 on, so no two entities share an id.
#[derive(Default)]
struct Model {
    text: String,
    guids: u64,
    relations: u64,
}

/// A STEP real with a decimal point, to nine places: a micrometre offset survives it.
fn real(v: f64) -> String {
    format!("{v:.9}")
}

/// A STEP list of references, such as `(#1,#2)`.
fn list(ids: &[u64]) -> String {
    let refs: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", refs.join(","))
}

impl Model {
    fn push(&mut self, line: &str) {
        self.text.push_str(line);
        self.text.push('\n');
    }

    fn guid(&mut self) -> String {
        self.guids += 1;
        format!("{:022}", self.guids)
    }

    /// Writes an element with the attributes after its name (`tail`).
    fn element(&mut self, id: u64, ty: &str, tail: &str) {
        let g = self.guid();
        self.push(&format!("#{id}={ty}('{g}',$,'E{id}',{tail});"));
    }

    /// Writes a relation with the attributes after its GlobalId, owner history, name and
    /// description (`attrs`).
    fn relation(&mut self, ty: &str, attrs: &str) {
        self.relations += 1;
        let id = 500_000 + self.relations;
        let g = self.guid();
        self.push(&format!("#{id}={ty}('{g}',$,$,$,{attrs});"));
    }

    /// An element of IFC type `ty` whose shape is a box of `size` metres: x and y centred on
    /// `at`, z from `at[2]` upwards.
    fn solid(&mut self, id: u64, ty: &str, at: [f64; 3], size: [f64; 3]) {
        let base = 100_000 + 20 * id;
        let [x, y, z] = at;
        let [sx, sy, sz] = size;
        self.push(&format!(
            "#{base}=IFCCARTESIANPOINT(({},{},{}));",
            real(x),
            real(y),
            real(z)
        ));
        self.push(&format!("#{}=IFCAXIS2PLACEMENT3D(#{base},$,$);", base + 1));
        self.push(&format!(
            "#{}=IFCLOCALPLACEMENT($,#{});",
            base + 2,
            base + 1
        ));
        self.push(&format!(
            "#{}=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,{},{});",
            base + 3,
            real(sx),
            real(sy)
        ));
        self.push(&format!("#{}=IFCDIRECTION((0.,0.,1.));", base + 4));
        self.push(&format!(
            "#{}=IFCEXTRUDEDAREASOLID(#{},$,#{},{});",
            base + 5,
            base + 3,
            base + 4,
            real(sz)
        ));
        self.push(&format!(
            "#{}=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#{}));",
            base + 6,
            base + 5
        ));
        self.push(&format!(
            "#{}=IFCPRODUCTDEFINITIONSHAPE($,$,(#{}));",
            base + 7,
            base + 6
        ));
        self.element(id, ty, &format!("$,$,#{},#{},$,$", base + 2, base + 7));
    }

    /// Marks element `id` (already written by `solid`) as a box shape, the way rvt-rs does: the
    /// property set `RvtElementRecordGeometry` with the bounding box marker.
    fn mark_box(&mut self, id: u64) {
        let base = 100_000 + 20 * id;
        let g = self.guid();
        self.push(&format!(
            "#{}=IFCPROPERTYSINGLEVALUE('BodySource',$,IFCTEXT('partition_element_record_bbox'),$);",
            base + 8
        ));
        self.push(&format!(
            "#{}=IFCPROPERTYSET('{g}',$,'RvtElementRecordGeometry',$,(#{}));",
            base + 9,
            base + 8
        ));
        self.relation(
            "IFCRELDEFINESBYPROPERTIES",
            &format!("{},#{}", list(&[id]), base + 9),
        );
    }

    /// An element of type `ty` with no shape and no placement.
    fn plain(&mut self, id: u64, ty: &str) {
        self.element(id, ty, "$,$,$,$,$,$");
    }

    /// A port of an element or a distribution system, with no shape.
    fn port(&mut self, id: u64) {
        self.element(id, "IFCDISTRIBUTIONPORT", "$,$,$,$,$,$,$");
    }

    fn storey(&mut self, id: u64, elevation: f64) {
        let g = self.guid();
        self.push(&format!(
            "#{id}=IFCBUILDINGSTOREY('{g}',$,'L{id}',$,$,$,$,$,.ELEMENT.,{});",
            real(elevation)
        ));
    }

    fn nests(&mut self, owner: u64, parts: &[u64]) {
        self.relation("IFCRELNESTS", &format!("#{owner},{}", list(parts)));
    }

    fn aggregates(&mut self, parent: u64, parts: &[u64]) {
        self.relation("IFCRELAGGREGATES", &format!("#{parent},{}", list(parts)));
    }

    fn contained(&mut self, storey: u64, elements: &[u64]) {
        self.relation(
            "IFCRELCONTAINEDINSPATIALSTRUCTURE",
            &format!("{},#{storey}", list(elements)),
        );
    }

    fn voids(&mut self, host: u64, opening: u64) {
        self.relation("IFCRELVOIDSELEMENT", &format!("#{host},#{opening}"));
    }

    fn fills(&mut self, opening: u64, filler: u64) {
        self.relation("IFCRELFILLSELEMENT", &format!("#{opening},#{filler}"));
    }

    fn joins(&mut self, a: u64, b: u64) {
        self.relation("IFCRELCONNECTSELEMENTS", &format!("$,#{a},#{b}"));
    }

    fn joins_path(&mut self, a: u64, b: u64) {
        self.relation(
            "IFCRELCONNECTSPATHELEMENTS",
            &format!("$,#{a},#{b},$,$,$,$"),
        );
    }

    fn joins_realizing(&mut self, a: u64, b: u64, realizing: &[u64]) {
        self.relation(
            "IFCRELCONNECTSWITHREALIZINGELEMENTS",
            &format!("$,#{a},#{b},{},$", list(realizing)),
        );
    }

    /// Two ports joined, and the element that realizes the connection, if any.
    fn ports(&mut self, p1: u64, p2: u64, realizing: Option<u64>) {
        let r = realizing.map_or("$".to_string(), |r| format!("#{r}"));
        self.relation("IFCRELCONNECTSPORTS", &format!("#{p1},#{p2},{r}"));
    }

    fn port_to_element(&mut self, port: u64, element: u64) {
        self.relation(
            "IFCRELCONNECTSPORTTOELEMENT",
            &format!("#{port},#{element}"),
        );
    }

    fn session(self) -> Session {
        let text = format!(
            "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
            self.text
        );
        Session::from_bytes(text.as_bytes()).expect("the model opens")
    }
}

/// A 1 m cube of type `ty` whose x-range starts at `x - 0.5`.
fn cube(m: &mut Model, id: u64, ty: &str, x: f64) {
    m.solid(id, ty, [x, 0.0, 0.0], [1.0, 1.0, 1.0]);
}

/// Pipe #1001 and fitting #1002 (0.2 m overlap), joined by their ports #1011 and #1012. With
/// `loose`, fitting #1003 on the other side of the pipe has a port (#1013) that nothing joins.
fn pipes(loose: bool) -> Session {
    let mut m = Model::default();
    m.solid(1001, "IFCPIPESEGMENT", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.solid(1002, "IFCPIPEFITTING", [0.8, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.port(1011);
    m.port(1012);
    m.nests(1001, &[1011]);
    m.nests(1002, &[1012]);
    m.ports(1011, 1012, None);
    if loose {
        m.solid(1003, "IFCPIPEFITTING", [-0.8, 0.0, 0.0], [1.0, 1.0, 1.0]);
        m.port(1013);
        m.nests(1003, &[1013]);
    }
    m.session()
}

/// A stair #1002 with no shape of its own and its flight #1003 (a box), both on storey #1001.
fn stair_without_shape() -> Session {
    let mut m = Model::default();
    m.storey(1001, 0.0);
    m.plain(1002, "IFCSTAIR");
    m.solid(1003, "IFCSTAIRFLIGHT", [0.0, 0.0, 0.0], [1.0, 1.0, 3.0]);
    m.aggregates(1002, &[1003]);
    m.contained(1001, &[1002, 1003]);
    m.session()
}

fn all(session: &mut Session) -> ClashReport {
    session.clash(&ClashSpec::default())
}

fn between(session: &mut Session, a: &str, b: &str) -> ClashReport {
    let of_type = |t: &str| Query {
        types: vec![t.into()],
        ..Query::default()
    };
    session.clash(&ClashSpec {
        a: of_type(a),
        b: Some(of_type(b)),
        ..ClashSpec::default()
    })
}

fn with_clearance(session: &mut Session, clearance: f64) -> ClashReport {
    session.clash(&ClashSpec {
        clearance: Some(clearance),
        ..ClashSpec::default()
    })
}

/// The clashes as (smaller id, larger id), in the order of the report.
fn pairs(report: &ClashReport) -> Vec<(u64, u64)> {
    report
        .clashes
        .iter()
        .map(|c| (c.a.id.min(c.b.id), c.a.id.max(c.b.id)))
        .collect()
}

fn close(got: f64, want: f64) -> bool {
    (got - want).abs() < 1e-6
}

#[test]
fn a_pipe_and_its_fitting_joined_by_ports_are_not_a_clash() {
    let report = all(&mut pipes(false));
    assert_eq!((report.total, report.clashes.len()), (0, 0));
}

#[test]
fn a_fitting_that_no_port_joins_to_the_pipe_is_a_clash() {
    let report = all(&mut pipes(true));
    assert_eq!(pairs(&report), [(1001, 1003)]);
    assert_eq!(report.total, 1);
}

#[test]
fn a_realizing_element_joins_the_owners_of_both_ports() {
    let mut m = Model::default();
    m.solid(1001, "IFCPIPESEGMENT", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.solid(1002, "IFCPIPEFITTING", [0.8, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.solid(1003, "IFCFLOWSEGMENT", [0.4, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.port(1011);
    m.port(1012);
    m.nests(1001, &[1011]);
    m.nests(1002, &[1012]);
    m.ports(1011, 1012, Some(1003));
    assert_eq!(all(&mut m.session()).total, 0);
}

#[test]
fn a_port_owner_given_by_port_to_element_joins_too() {
    // Port #1011 belongs to the pipe only through IFCRELCONNECTSPORTTOELEMENT.
    let mut m = Model::default();
    m.solid(1001, "IFCPIPESEGMENT", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.solid(1002, "IFCPIPEFITTING", [0.8, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.port(1011);
    m.port(1012);
    m.port_to_element(1011, 1001);
    m.nests(1002, &[1012]);
    m.ports(1011, 1012, None);
    assert_eq!(all(&mut m.session()).total, 0);
}

#[test]
fn the_first_port_owner_in_the_file_is_the_owner() {
    // Port #1011 is nested in the pipe first, and later connected to fitting #1004. The pipe
    // counts as its owner, so the pipe and fitting #1002 are joined, and #1002 with #1004 clash.
    let mut m = Model::default();
    m.solid(1001, "IFCPIPESEGMENT", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.solid(1002, "IFCPIPEFITTING", [0.8, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.solid(1004, "IFCPIPEFITTING", [1.6, 0.0, 0.0], [1.0, 1.0, 1.0]);
    m.port(1011);
    m.port(1012);
    m.nests(1001, &[1011]);
    m.nests(1002, &[1012]);
    m.port_to_element(1011, 1004);
    m.ports(1011, 1012, None);
    assert_eq!(pairs(&all(&mut m.session())), [(1002, 1004)]);
}

#[test]
fn walls_joined_directly_are_not_a_clash_but_an_unjoined_one_is() {
    let mut m = Model::default();
    cube(&mut m, 1001, "IFCWALL", 0.0);
    cube(&mut m, 1002, "IFCWALL", 0.5);
    cube(&mut m, 1003, "IFCWALL", 1.4);
    m.joins(1001, 1002);
    assert_eq!(pairs(&all(&mut m.session())), [(1002, 1003)]);
}

#[test]
fn paths_and_realizing_elements_join_their_elements() {
    let mut m = Model::default();
    cube(&mut m, 1001, "IFCSLAB", 0.0);
    cube(&mut m, 1002, "IFCSLAB", 0.5);
    cube(&mut m, 1003, "IFCSLAB", 10.0);
    cube(&mut m, 1004, "IFCSLAB", 10.5);
    cube(&mut m, 1005, "IFCFLOWSEGMENT", 10.25);
    m.joins_path(1001, 1002);
    m.joins_realizing(1003, 1004, &[1005]);
    assert_eq!(all(&mut m.session()).total, 0);
}

#[test]
fn a_door_in_its_wall_is_not_a_clash() {
    let mut m = Model::default();
    m.solid(1001, "IFCWALL", [0.0, 0.0, 0.0], [4.0, 0.2, 3.0]);
    m.plain(1002, "IFCOPENINGELEMENT");
    m.solid(1003, "IFCDOOR", [0.0, 0.0, 0.0], [0.9, 0.2, 2.1]);
    m.voids(1001, 1002);
    m.fills(1002, 1003);
    assert_eq!(all(&mut m.session()).total, 0);
}

#[test]
fn a_door_that_only_reaches_into_a_wall_is_a_clash() {
    // The door names no wall, and its middle is not in this one.
    let mut m = Model::default();
    m.solid(1001, "IFCWALL", [0.0, 0.0, 0.0], [4.0, 0.2, 3.0]);
    m.solid(1003, "IFCDOOR", [0.0, 0.15, 0.0], [0.9, 0.2, 2.1]);
    assert_eq!(pairs(&all(&mut m.session())), [(1001, 1003)]);
}

/// Curtain wall #1001 has no shape; its panels #1002 (x = -1) and #1003 (x = 1) are its parts.
/// Door #1005 fills an opening #1006 in the curtain wall and lies in panel #1002. Column #1004
/// stands beside the door, not in the panel.
fn curtain_wall_with_a_door(m: &mut Model) {
    m.plain(1001, "IFCCURTAINWALL");
    m.solid(1002, "IFCPLATE", [-1.0, 0.0, 0.0], [1.0, 0.05, 3.0]);
    m.solid(1003, "IFCPLATE", [1.0, 0.0, 0.0], [1.0, 0.05, 3.0]);
    m.aggregates(1001, &[1002, 1003]);
    m.plain(1006, "IFCOPENINGELEMENT");
    m.voids(1001, 1006);
    m.solid(1005, "IFCDOOR", [-1.0, 0.0, 0.0], [0.9, 0.2, 2.1]);
    m.fills(1006, 1005);
    m.solid(1004, "IFCCOLUMN", [-1.0, 0.15, 0.0], [0.3, 0.2, 3.0]);
}

#[test]
fn a_door_in_a_curtain_wall_skips_the_curtain_wall_panels_only() {
    let mut m = Model::default();
    curtain_wall_with_a_door(&mut m);
    let mut session = m.session();
    assert_eq!(pairs(&all(&mut session)), [(1004, 1005)]);
}

#[test]
fn the_panels_of_a_curtain_wall_are_checked_against_each_other() {
    let mut m = Model::default();
    m.plain(1001, "IFCCURTAINWALL");
    m.solid(1002, "IFCPLATE", [0.0, 0.0, 0.0], [1.0, 0.05, 3.0]);
    m.solid(1003, "IFCPLATE", [0.8, 0.0, 0.0], [1.0, 0.05, 3.0]);
    m.aggregates(1001, &[1002, 1003]);
    let report = all(&mut m.session());
    assert_eq!(pairs(&report), [(1002, 1003)]);
    // The panels overlap 0.2 m along x and 0.05 m along y, so the smaller extent is 0.05 m.
    assert!(close(report.clashes[0].overlap.unwrap_or(-1.0), 0.05));
}

/// Stair #1002 and its flight #1003 at one storey, with the stair holding no shape.
#[test]
fn a_stair_and_its_flight_on_one_storey_are_not_a_clash() {
    let report = all(&mut stair_without_shape());
    assert_eq!((report.total, report.clashes.len()), (0, 0));
}

#[test]
fn a_stair_and_its_flight_on_two_storeys_are_not_a_clash() {
    // The stair is on the ground floor, its flight on the floor above; both have shapes.
    let mut m = Model::default();
    m.storey(1001, 0.0);
    m.storey(1004, 3.0);
    m.solid(1002, "IFCSTAIR", [0.0, 0.0, 0.0], [1.0, 1.0, 3.0]);
    m.solid(1003, "IFCSTAIRFLIGHT", [0.0, 0.0, 1.5], [1.0, 1.0, 3.0]);
    m.aggregates(1002, &[1003]);
    m.contained(1001, &[1002]);
    m.contained(1004, &[1003]);
    assert_eq!(all(&mut m.session()).total, 0);
}

#[test]
fn a_stair_and_its_flight_are_not_a_clash_in_two_sets_in_either_order() {
    let mut session = stair_without_shape();
    assert_eq!(between(&mut session, "IfcStair", "IfcStairFlight").total, 0);
    assert_eq!(between(&mut session, "IfcStairFlight", "IfcStair").total, 0);
}

/// Stair #1002 with a shape of 2 m by 1 m, its flight #1003 and the flight's landing #1004 (a
/// part of the flight, so a part at depth two of the stair), and column #1005 that stands in
/// the stair but not in the flight or the landing.
#[test]
fn a_stair_with_a_shape_skips_its_flight_and_landing_at_any_depth() {
    let mut m = Model::default();
    m.solid(1002, "IFCSTAIR", [0.0, 0.0, 0.0], [2.0, 1.0, 3.0]);
    m.solid(1003, "IFCSTAIRFLIGHT", [0.0, 0.0, 0.0], [1.0, 1.0, 3.0]);
    m.solid(1004, "IFCSLAB", [0.0, 0.0, 0.0], [1.0, 1.0, 0.2]);
    m.solid(1005, "IFCCOLUMN", [0.8, 0.0, 0.0], [0.3, 0.2, 3.0]);
    m.aggregates(1002, &[1003]);
    m.aggregates(1003, &[1004]);
    assert_eq!(pairs(&all(&mut m.session())), [(1002, 1005)]);
}

#[test]
fn a_joined_pipe_and_fitting_are_not_a_clash_in_two_sets_in_either_order() {
    let mut session = pipes(false);
    assert_eq!(
        between(&mut session, "IfcPipeSegment", "IfcPipeFitting").total,
        0
    );
    assert_eq!(
        between(&mut session, "IfcPipeFitting", "IfcPipeSegment").total,
        0
    );
}

#[test]
fn an_unjoined_pipe_and_fitting_are_a_clash_in_two_sets_in_either_order() {
    let mut session = pipes(true);
    let forward = between(&mut session, "IfcPipeSegment", "IfcPipeFitting");
    assert_eq!(pairs(&forward), [(1001, 1003)]);
    assert_eq!(forward.clashes[0].a.id, 1001);
    let backward = between(&mut session, "IfcPipeFitting", "IfcPipeSegment");
    assert_eq!(backward.clashes.len(), 1);
    assert_eq!(
        (backward.clashes[0].a.id, backward.clashes[0].b.id),
        (1003, 1001)
    );
}

#[test]
fn in_one_set_each_unjoined_pair_is_listed_once() {
    // #1001 and #1002 are joined; #1003 overlaps both and is joined to neither.
    let mut m = Model::default();
    cube(&mut m, 1001, "IFCWALL", 0.0);
    cube(&mut m, 1002, "IFCWALL", 0.5);
    cube(&mut m, 1003, "IFCWALL", 0.25);
    m.joins(1001, 1002);
    let report = all(&mut m.session());
    let mut got = pairs(&report);
    got.sort();
    assert_eq!((report.total, got), (2, vec![(1001, 1003), (1002, 1003)]));
}

#[test]
fn the_total_and_the_limit_count_only_the_clashes_left() {
    let mut session = pipes(true);
    let one = session.clash(&ClashSpec {
        limit: Some(1),
        ..ClashSpec::default()
    });
    assert_eq!((one.total, one.clashes.len(), one.truncated), (1, 1, false));
    let none = session.clash(&ClashSpec {
        limit: Some(0),
        ..ClashSpec::default()
    });
    assert_eq!(
        (none.total, none.clashes.len(), none.truncated),
        (1, 0, true)
    );
}

#[test]
fn hard_clashes_come_before_clearance_violations_whatever_their_size() {
    let mut m = Model::default();
    cube(&mut m, 2001, "IFCWALL", 0.0);
    cube(&mut m, 2002, "IFCWALL", 0.99);
    cube(&mut m, 1001, "IFCWALL", 10.0);
    cube(&mut m, 1002, "IFCWALL", 11.01);
    let report = with_clearance(&mut m.session(), 0.5);
    let kinds: Vec<ClashKind> = report.clashes.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ClashKind::Hard, ClashKind::Clearance]);
    assert_eq!(pairs(&report), [(2001, 2002), (1001, 1002)]);
}

#[test]
fn hard_clashes_are_ordered_by_overlap_largest_first() {
    let mut m = Model::default();
    cube(&mut m, 1001, "IFCWALL", 0.0);
    cube(&mut m, 1002, "IFCWALL", 0.9);
    cube(&mut m, 2001, "IFCWALL", 10.0);
    cube(&mut m, 2002, "IFCWALL", 10.7);
    cube(&mut m, 3001, "IFCWALL", 20.0);
    cube(&mut m, 3002, "IFCWALL", 20.8);
    let report = all(&mut m.session());
    assert_eq!(pairs(&report), [(2001, 2002), (3001, 3002), (1001, 1002)]);
    let overlaps: Vec<f64> = report
        .clashes
        .iter()
        .map(|c| c.overlap.unwrap_or(-1.0))
        .collect();
    assert!(close(overlaps[0], 0.3) && close(overlaps[1], 0.2) && close(overlaps[2], 0.1));
}

#[test]
fn clearance_violations_are_ordered_by_distance_smallest_first() {
    let mut m = Model::default();
    cube(&mut m, 1001, "IFCWALL", 0.0);
    cube(&mut m, 1002, "IFCWALL", 1.4);
    cube(&mut m, 2001, "IFCWALL", 10.0);
    cube(&mut m, 2002, "IFCWALL", 11.1);
    cube(&mut m, 3001, "IFCWALL", 20.0);
    cube(&mut m, 3002, "IFCWALL", 21.25);
    let report = with_clearance(&mut m.session(), 0.5);
    assert_eq!(pairs(&report), [(2001, 2002), (3001, 3002), (1001, 1002)]);
    let distances: Vec<f64> = report.clashes.iter().map(|c| c.distance).collect();
    assert!(close(distances[0], 0.1) && close(distances[1], 0.25) && close(distances[2], 0.4));
}

#[test]
fn within_each_kind_clashes_with_a_box_shape_come_after_the_others() {
    let mut m = Model::default();
    cube(&mut m, 1001, "IFCWALL", 0.0);
    cube(&mut m, 1002, "IFCWALL", 0.5);
    m.mark_box(1002);
    cube(&mut m, 2001, "IFCWALL", 10.0);
    cube(&mut m, 2002, "IFCWALL", 10.95);
    cube(&mut m, 3001, "IFCWALL", 20.0);
    cube(&mut m, 3002, "IFCWALL", 21.05);
    m.mark_box(3002);
    cube(&mut m, 4001, "IFCWALL", 30.0);
    cube(&mut m, 4002, "IFCWALL", 31.3);
    let report = with_clearance(&mut m.session(), 0.5);
    assert_eq!(
        pairs(&report),
        [(2001, 2002), (1001, 1002), (4001, 4002), (3001, 3002)]
    );
    let boxed: Vec<bool> = report.clashes.iter().map(|c| c.box_shape).collect();
    assert_eq!(boxed, [false, true, false, true]);
    assert_eq!(report.box_shapes, 2);
}

#[test]
fn overlaps_equal_to_a_micrometre_are_ties_ordered_by_their_ids() {
    // Overlaps 0.2 and 0.2 - 1e-7 are equal to a micrometre, so the lower ids come first, even
    // though the larger raw overlap is the pair with the higher ids. Distances 0.3 + 2e-7 and
    // 0.3 are equal too.
    let mut m = Model::default();
    cube(&mut m, 2001, "IFCWALL", 10.0);
    cube(&mut m, 2002, "IFCWALL", 10.8);
    cube(&mut m, 1001, "IFCWALL", 0.0);
    cube(&mut m, 1002, "IFCWALL", 0.8 + 1e-7);
    cube(&mut m, 3001, "IFCWALL", 20.0);
    cube(&mut m, 3002, "IFCWALL", 21.3 + 2e-7);
    cube(&mut m, 4001, "IFCWALL", 30.0);
    cube(&mut m, 4002, "IFCWALL", 31.3);
    let report = with_clearance(&mut m.session(), 0.5);
    assert_eq!(
        pairs(&report),
        [(1001, 1002), (2001, 2002), (3001, 3002), (4001, 4002)]
    );
}

#[test]
fn exactly_equal_clashes_in_two_sets_are_ordered_by_a_then_b() {
    // Walls #2001 and #1002 each overlap a slab by 0.2 m; the pair with the lower a comes first.
    let mut m = Model::default();
    cube(&mut m, 2001, "IFCWALL", 0.0);
    cube(&mut m, 1001, "IFCSLAB", 0.8);
    cube(&mut m, 1002, "IFCWALL", 10.0);
    cube(&mut m, 1003, "IFCSLAB", 10.8);
    let report = between(&mut m.session(), "IfcWall", "IfcSlab");
    let got: Vec<(u64, u64)> = report.clashes.iter().map(|c| (c.a.id, c.b.id)).collect();
    assert_eq!(got, [(1002, 1003), (2001, 1001)]);
}
