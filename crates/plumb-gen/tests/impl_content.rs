//! Content checks: GlobalId formula, property sets, placements, profiles and the
//! containment of openings. Expected values come from docs/ARCHITECTURE.md.

#[allow(dead_code)]
mod common;

use common::*;
use plumb_gen::{generate, GenOptions};

fn pset_of(m: &Model, owner: u64) -> Vec<&Entity> {
    // IfcRelDefinesByProperties relating this element to a property set.
    let rel = m
        .of("IFCRELDEFINESBYPROPERTIES")
        .into_iter()
        .find(|e| refs(&e.args[4]) == vec![owner])
        .unwrap_or_else(|| panic!("no property relation for #{owner}"));
    let pset = m.get(r(&rel.args[5]));
    assert_eq!(pset.ty, "IFCPROPERTYSET");
    refs(&pset.args[4])
        .into_iter()
        .map(|id| m.get(id))
        .collect()
}

#[test]
fn global_ids_follow_the_contract_formula() {
    let o = GenOptions {
        seed: 7,
        ..GenOptions::default()
    };
    let (text, _) = generate(&o);
    let m = Model::new(&text);
    for e in &m.ents {
        if is_rooted(&e.ty) {
            let expected = plumb_ifc::new_global_id(7 * 1_000_003 + e.id);
            assert_eq!(unquote(&e.args[0]), expected, "{} #{}", e.ty, e.id);
        }
    }
}

#[test]
fn wall_property_sets() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let wall = named_entity(&m, "IFCWALL", "W-L2-N");
    let props = pset_of(&m, wall.id);
    assert_eq!(props.len(), 2);
    let is_external = props
        .iter()
        .find(|p| unquote(&p.args[0]) == "IsExternal")
        .unwrap();
    assert_eq!(is_external.args[2], "IFCBOOLEAN(.T.)");
    let fire = props
        .iter()
        .find(|p| unquote(&p.args[0]) == "FireRating")
        .unwrap();
    assert_eq!(fire.args[2], "IFCLABEL('60')");
    let wall_pset = m
        .of("IFCPROPERTYSET")
        .into_iter()
        .find(|p| refs(&p.args[4]).len() == 2 && name_of(p) == "Pset_WallCommon");
    assert!(wall_pset.is_some(), "wall pset named Pset_WallCommon");
    let names: Vec<String> = m.of("IFCPROPERTYSET").iter().map(|p| name_of(p)).collect();
    assert!(names.contains(&"Pset_WallCommon".to_string()));
    assert!(names.contains(&"Pset_ColumnCommon".to_string()));
    assert!(names.contains(&"Pset_DuctSegmentCommon".to_string()));
}

#[test]
fn column_and_duct_property_sets() {
    let (text, s) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let col = named_entity(&m, "IFCCOLUMN", "C-L3-2-1");
    let props = pset_of(&m, col.id);
    assert_eq!(props.len(), 1);
    assert_eq!(unquote(&props[0].args[0]), "LoadBearing");
    assert_eq!(props[0].args[2], "IFCBOOLEAN(.T.)");

    let duct = named_entity(&m, "IFCDUCTSEGMENT", "Duct L2-2");
    let props = pset_of(&m, duct.id);
    assert_eq!(props.len(), 1);
    assert_eq!(unquote(&props[0].args[0]), "Reference");
    assert_eq!(props[0].args[2], "IFCIDENTIFIER('DUCT-L2-2')");

    // Exactly one pset per column, wall and duct.
    assert_eq!(
        m.count("IFCRELDEFINESBYPROPERTIES"),
        s.columns + s.walls + s.ducts
    );
}

#[test]
fn placements_chain_to_the_origin_site() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let site = m.of("IFCSITE")[0];
    let site_place = m.get(r(&site.args[5]));
    assert_eq!(site_place.args[0], "$", "site placement is the root");
    let storey = named_entity(&m, "IFCBUILDINGSTOREY", "Level 2");
    // Storey origin sits at the storey elevation, reached through the building.
    let origin = placement_origin(&m, r(&storey.args[5]));
    assert_close(origin[0], 0.0, 1e-9, "storey x");
    assert_close(origin[1], 0.0, 1e-9, "storey y");
    assert_close(origin[2], 3500.0, 1e-9, "storey z");
    // The column's placement is relative to the storey placement and its world origin is
    // the storey origin plus the local minimum corner (z = 0 in the storey).
    let col = named_entity(&m, "IFCCOLUMN", "C-L2-0-0");
    let col_place = m.get(r(&col.args[5]));
    assert_eq!(r(&col_place.args[0]), r(&storey.args[5]));
    let col_origin = placement_origin(&m, r(&col.args[5]));
    assert_close(col_origin[0], -200.0, 1e-9, "column x");
    assert_close(col_origin[2], 3500.0, 1e-9, "column world z");
}

#[test]
fn rectangle_profiles_are_centred_and_extruded_along_z() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let wall = named_entity(&m, "IFCWALL", "W-L1-S");
    let pds = m.get(r(&wall.args[6]));
    let rep = m.get(refs(&pds.args[2])[0]);
    assert_eq!(rep.args[1], "'Body'");
    assert_eq!(rep.args[2], "'SweptSolid'");
    let solid = m.get(refs(&rep.args[3])[0]);
    assert_eq!(solid.ty, "IFCEXTRUDEDAREASOLID");
    let dir = m.get(r(&solid.args[2]));
    assert_eq!(point_dir(&dir.args[0]), [0.0, 0.0, 1.0]);
    let profile = m.get(r(&solid.args[0]));
    assert_eq!(profile.args[0], ".AREA.");
    let centre_axis = m.get(r(&profile.args[2]));
    let centre = point(&m, r(&centre_axis.args[0]));
    // South wall is 24400 mm long (X + 0.8 m) and 200 mm thick, so the centre is at half size.
    assert_close(num(&profile.args[3]), 24800.0, 1e-6, "xdim");
    assert_close(num(&profile.args[4]), 200.0, 1e-6, "ydim");
    assert_close(centre[0], 12400.0, 1e-6, "centre x");
    assert_close(centre[1], 100.0, 1e-6, "centre y");
    assert_close(num(&solid.args[3]), 3250.0, 1e-6, "depth");
}

/// Parses `(0.,0.,1.)`-style direction ratios.
fn point_dir(s: &str) -> [f64; 3] {
    let inner = s
        .strip_prefix('(')
        .and_then(|x| x.strip_suffix(')'))
        .unwrap();
    let v: Vec<f64> = split_top(inner).iter().map(|x| num(x)).collect();
    [v[0], v[1], v[2]]
}

fn named_entity<'a>(m: &'a Model, ty: &str, name: &str) -> &'a Entity {
    m.of(ty)
        .into_iter()
        .find(|e| name_of(e) == name)
        .unwrap_or_else(|| panic!("no {ty} named {name}"))
}

#[test]
fn aggregation_chain_and_storey_containment() {
    let (text, s) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let project = m.of("IFCPROJECT")[0];
    let site = m.of("IFCSITE")[0];
    let building = m.of("IFCBUILDING")[0];
    let aggs = m.of("IFCRELAGGREGATES");
    let project_to_site = aggs
        .iter()
        .any(|a| r(&a.args[4]) == project.id && refs(&a.args[5]) == vec![site.id]);
    let site_to_building = aggs
        .iter()
        .any(|a| r(&a.args[4]) == site.id && refs(&a.args[5]) == vec![building.id]);
    assert!(project_to_site);
    assert!(site_to_building);
    let storeys: Vec<u64> = m.of("IFCBUILDINGSTOREY").iter().map(|e| e.id).collect();
    let building_to_storeys = aggs
        .iter()
        .any(|a| r(&a.args[4]) == building.id && refs(&a.args[5]) == storeys);
    assert!(building_to_storeys);
    assert_eq!(s.storeys, 3);
    // The building's placement is relative to the site placement.
    let bp = m.get(r(&building.args[5]));
    assert_eq!(r(&bp.args[0]), r(&site.args[5]));
}

#[test]
fn openings_are_not_contained_in_storeys() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let opening_ids: Vec<u64> = m.of("IFCOPENINGELEMENT").iter().map(|e| e.id).collect();
    assert_eq!(opening_ids.len(), 3);
    for rel in m.of("IFCRELCONTAINEDINSPATIALSTRUCTURE") {
        for id in refs(&rel.args[4]) {
            assert!(!opening_ids.contains(&id));
        }
    }
}

#[test]
fn ducts_and_slabs_names_and_types() {
    let (text, _) = generate(&GenOptions::default());
    let m = Model::new(&text);
    let slab = named_entity(&m, "IFCSLAB", "Slab L3");
    assert_eq!(slab.args[8], ".FLOOR.");
    let wall = named_entity(&m, "IFCWALL", "W-L3-E");
    assert_eq!(wall.args[8], ".STANDARD.");
    let duct = named_entity(&m, "IFCDUCTSEGMENT", "Duct L1-2");
    assert_eq!(duct.args[8], ".RIGIDSEGMENT.");
    let column = named_entity(&m, "IFCCOLUMN", "C-L1-0-0");
    assert_eq!(column.args[8], "$");
}

#[test]
fn zero_ducts_per_storey_has_no_duct_psets() {
    let (text, s) = generate(&GenOptions {
        ducts_per_storey: 0,
        ..GenOptions::default()
    });
    let m = Model::new(&text);
    assert_eq!(s.ducts, 0);
    assert_eq!(m.count("IFCDUCTSEGMENT"), 0);
    assert_eq!(m.count("IFCRELDEFINESBYPROPERTIES"), s.columns + s.walls);
}

#[test]
fn clash_flag_off_puts_every_duct_low() {
    let (text, s) = generate(&GenOptions {
        clash_ducts: false,
        ..GenOptions::default()
    });
    assert_eq!(s.expected_duct_beam_clashes, 0);
    let m = Model::new(&text);
    for d in m.of("IFCDUCTSEGMENT") {
        let (lo, hi) = (element_box(&m, d.id).0[2], element_box(&m, d.id).1[2]);
        // Low band: 2350..2650 above the storey elevation (multiples of 3500 mm).
        let zk = (lo / 3500.0).floor() * 3500.0;
        assert_close(lo - zk, 2350.0, 1e-6, "low band min");
        assert_close(hi - zk, 2650.0, 1e-6, "low band max");
    }
}

#[test]
fn metre_mode_storey_elevations_are_metres() {
    let (text, _) = generate(&GenOptions {
        millimetres: false,
        storeys: 2,
        ..GenOptions::default()
    });
    let m = Model::new(&text);
    let storeys = m.of("IFCBUILDINGSTOREY");
    assert_close(num(&storeys[1].args[9]), 3.5, 1e-9, "elevation metres");
    let slab = named_entity(&m, "IFCSLAB", "Slab L2");
    assert_box(
        element_box(&m, slab.id),
        [[-0.4, -0.4, 3.25], [24.4, 18.4, 3.5]],
        "slab metres",
    );
}
