//! Builds the IFC4 text of a generated building. The model is specified in
//! docs/ARCHITECTURE.md, section "plumb-gen: synthetic IFC4 building".

use crate::text::{list, quantize, real, Writer};
use crate::{GenOptions, GenSummary};

/// Multiplier that turns the building seed into the GlobalId seed base.
const GUID_SEED_MULT: u64 = 1_000_003;

/// Axis-aligned box in world coordinates, in metres.
#[derive(Clone, Copy)]
struct Bx {
    min: [f64; 3],
    max: [f64; 3],
}

impl Bx {
    fn new(x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> Bx {
        Bx {
            min: [x[0], y[0], z[0]],
            max: [x[1], y[1], z[1]],
        }
    }

    /// Whether two boxes overlap or touch.
    fn meets(&self, other: &Bx) -> bool {
        (0..3).all(|k| self.min[k] <= other.max[k] + 1e-9 && other.min[k] <= self.max[k] + 1e-9)
    }
}

/// Writer plus the shared constants every geometry entity refers to.
struct Ctx {
    w: Writer,
    /// Model units per metre (1000 in millimetres, 1 in metres).
    scale: f64,
    /// IfcAxis2Placement3D at the origin: world placement and solid positions.
    origin_axis: u64,
    /// IfcDirection (0,0,1): extrusion direction.
    dir_z: u64,
    /// IfcDirection (1,0) for 2D profile placements.
    dir_x2: u64,
    /// IfcGeometricRepresentationSubContext 'Body'.
    body: u64,
}

impl Ctx {
    /// A length in metres, written in model units as a STEP real.
    fn len(&self, metres: f64) -> String {
        real(quantize(metres * self.scale))
    }

    fn point3(&mut self, p: [f64; 3]) -> u64 {
        let s = format!(
            "IFCCARTESIANPOINT(({},{},{}))",
            self.len(p[0]),
            self.len(p[1]),
            self.len(p[2])
        );
        self.w.add(&s)
    }

    fn point2(&mut self, x: f64, y: f64) -> u64 {
        let s = format!("IFCCARTESIANPOINT(({},{}))", self.len(x), self.len(y));
        self.w.add(&s)
    }

    fn axis3(&mut self, origin: u64) -> u64 {
        self.w.add(&format!("IFCAXIS2PLACEMENT3D(#{origin},$,$)"))
    }

    fn placement(&mut self, rel: Option<u64>, axis: u64) -> u64 {
        let rel = match rel {
            Some(r) => format!("#{r}"),
            None => "$".to_string(),
        };
        self.w.add(&format!("IFCLOCALPLACEMENT({rel},#{axis})"))
    }

    /// Placement and shape of a box. The placement is relative to the storey placement `storey`
    /// (whose elevation is `zk` metres) and sits at the box's minimum corner.
    /// Returns `(placement, product definition shape)`.
    fn box_geometry(&mut self, storey: u64, zk: f64, b: &Bx) -> (u64, u64) {
        let local = [b.min[0], b.min[1], b.min[2] - zk];
        let origin_pt = self.point3(local);
        let axis = self.axis3(origin_pt);
        let placement = self.placement(Some(storey), axis);

        let dx = (b.max[0] - b.min[0]).max(0.0);
        let dy = (b.max[1] - b.min[1]).max(0.0);
        let dz = (b.max[2] - b.min[2]).max(0.0);
        let centre = self.point2(dx / 2.0, dy / 2.0);
        let profile_axis = self
            .w
            .add(&format!("IFCAXIS2PLACEMENT2D(#{centre},#{})", self.dir_x2));
        let (ldx, ldy, ldz) = (self.len(dx), self.len(dy), self.len(dz));
        let profile = self.w.add(&format!(
            "IFCRECTANGLEPROFILEDEF(.AREA.,$,#{profile_axis},{ldx},{ldy})"
        ));
        let solid = self.w.add(&format!(
            "IFCEXTRUDEDAREASOLID(#{profile},#{},#{},{ldz})",
            self.origin_axis, self.dir_z
        ));
        let shape = self.w.add(&format!(
            "IFCSHAPEREPRESENTATION(#{},'Body','SweptSolid',(#{solid}))",
            self.body
        ));
        let pds = self
            .w
            .add(&format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape}))"));
        (placement, pds)
    }

    /// A rooted element with the nine-attribute IfcElement layout and a box shape.
    fn element(
        &mut self,
        kind: &str,
        name: &str,
        storey: u64,
        zk: f64,
        b: &Bx,
        predef: &str,
    ) -> u64 {
        let (placement, shape) = self.box_geometry(storey, zk, b);
        self.w.add_rooted(|g| {
            format!("{kind}('{g}',$,'{name}',$,$,#{placement},#{shape},$,{predef})")
        })
    }

    /// Property set with single values, related to one element.
    fn pset(&mut self, elem: u64, name: &str, props: &[(&str, String)]) {
        let mut ids = Vec::with_capacity(props.len());
        for (prop_name, value) in props {
            let id = self.w.add(&format!(
                "IFCPROPERTYSINGLEVALUE('{prop_name}',$,{value},$)"
            ));
            ids.push(id);
        }
        let pset = self
            .w
            .add_rooted(|g| format!("IFCPROPERTYSET('{g}',$,'{name}',$,{})", list(&ids)));
        self.w.add_rooted(|g| {
            format!(
                "IFCRELDEFINESBYPROPERTIES('{g}',$,$,$,{},#{pset})",
                list(&[elem])
            )
        });
    }
}

/// Replaces non-finite lengths with zero so the output stays valid STEP.
fn sanitized(opts: &GenOptions) -> GenOptions {
    let mut o = opts.clone();
    if !o.bay_size.is_finite() {
        o.bay_size = 0.0;
    }
    if !o.storey_height.is_finite() {
        o.storey_height = 0.0;
    }
    o
}

/// Writes the shared units, geometric contexts, and spatial structure. Returns the ids the
/// rest of the file needs: the context and the shared constants in `Ctx`, and the building
/// placement.
fn setup(o: &GenOptions, ctx: &mut Ctx) -> (u64, u64, u64, u64) {
    // Units.
    let prefix = if o.millimetres { ".MILLI." } else { "$" };
    let length = ctx
        .w
        .add(&format!("IFCSIUNIT(*,.LENGTHUNIT.,{prefix},.METRE.)"));
    let area = ctx.w.add("IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.)");
    let volume = ctx.w.add("IFCSIUNIT(*,.VOLUMEUNIT.,$,.CUBIC_METRE.)");
    let units = ctx.w.add(&format!(
        "IFCUNITASSIGNMENT({})",
        list(&[length, area, volume])
    ));

    // Geometric contexts and shared directions.
    let origin_pt = ctx.w.add("IFCCARTESIANPOINT((0.,0.,0.))");
    ctx.origin_axis = ctx.w.add(&format!("IFCAXIS2PLACEMENT3D(#{origin_pt},$,$)"));
    ctx.dir_z = ctx.w.add("IFCDIRECTION((0.,0.,1.))");
    ctx.dir_x2 = ctx.w.add("IFCDIRECTION((1.,0.))");
    let model_ctx = ctx.w.add(&format!(
        "IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-5,#{},$)",
        ctx.origin_axis
    ));
    ctx.body = ctx.w.add(&format!(
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Body','Model',*,*,*,*,#{model_ctx},$,.MODEL_VIEW.,$)"
    ));

    // Spatial structure: project, site, building, with placements all at the origin.
    let project = ctx.w.add_rooted(|g| {
        format!(
            "IFCPROJECT('{g}',$,'Synthetic building',$,$,$,$,{},#{units})",
            list(&[model_ctx])
        )
    });
    let site_place = ctx.placement(None, ctx.origin_axis);
    let site = ctx.w.add_rooted(|g| {
        format!("IFCSITE('{g}',$,'Site',$,$,#{site_place},$,$,.ELEMENT.,$,$,$,$,$)")
    });
    let building_place = ctx.placement(Some(site_place), ctx.origin_axis);
    let building = ctx.w.add_rooted(|g| {
        format!("IFCBUILDING('{g}',$,'Building',$,$,#{building_place},$,$,.ELEMENT.,$,$,$)")
    });
    (project, site, building, building_place)
}

pub(crate) fn generate(opts: &GenOptions) -> (String, GenSummary) {
    let o = sanitized(opts);
    let scale = if o.millimetres { 1000.0 } else { 1.0 };
    let mut ctx = Ctx {
        w: Writer::new(o.seed.wrapping_mul(GUID_SEED_MULT)),
        scale,
        origin_axis: 0,
        dir_z: 0,
        dir_x2: 0,
        body: 0,
    };
    let (project, site, building, building_place) = setup(&o, &mut ctx);

    let bays_x = o.bays_x as usize;
    let bays_y = o.bays_y as usize;
    let bay = o.bay_size;
    let h = o.storey_height;
    let xs = bays_x as f64 * bay; // total X extent
    let ys = bays_y as f64 * bay; // total Y extent
    let ducts_per_storey = o.ducts_per_storey as usize;
    // Duct rows wrap over the bays; zero bays still needs a divisor.
    let duct_rows = bays_y.max(1);

    // (v0.5.0) The pairs of a duct and a beam that meet, counted by their boxes: many ducts in a
    // small grid also meet the beams along x, or miss some of those along y.
    let mut duct_clashes_per_storey = 0usize;
    let mut storey_ids = Vec::with_capacity(o.storeys as usize);
    for k in 0..o.storeys as usize {
        let level = k + 1;
        let zk = k as f64 * h;

        let elev_pt = ctx.point3([0.0, 0.0, zk]);
        let elev_axis = ctx.axis3(elev_pt);
        let sp = ctx.placement(Some(building_place), elev_axis);
        let elevation = ctx.len(zk);
        let storey = ctx.w.add_rooted(|g| {
            format!(
                "IFCBUILDINGSTOREY('{g}',$,'Level {level}',$,$,#{sp},$,$,.ELEMENT.,{elevation})"
            )
        });
        storey_ids.push(storey);
        let mut contained: Vec<u64> = Vec::new();

        // Slab.
        let slab = Bx::new([-0.4, xs + 0.4], [-0.4, ys + 0.4], [zk - 0.25, zk]);
        contained.push(ctx.element(
            "IFCSLAB",
            &format!("Slab L{level}"),
            sp,
            zk,
            &slab,
            ".FLOOR.",
        ));

        // Columns on every grid intersection.
        for i in 0..=bays_x {
            for j in 0..=bays_y {
                let (xc, yc) = (i as f64 * bay, j as f64 * bay);
                let b = Bx::new(
                    [xc - 0.2, xc + 0.2],
                    [yc - 0.2, yc + 0.2],
                    [zk, zk + h - 0.75],
                );
                let id = ctx.element("IFCCOLUMN", &format!("C-L{level}-{i}-{j}"), sp, zk, &b, "$");
                ctx.pset(
                    id,
                    "Pset_ColumnCommon",
                    &[("LoadBearing", "IFCBOOLEAN(.T.)".to_string())],
                );
                contained.push(id);
            }
        }

        // Beams: first along x on lines y_j, then along y on lines x_i.
        let beam_z = [zk + h - 0.75, zk + h - 0.25];
        let mut beams: Vec<Bx> = Vec::new();
        let mut n = 0usize;
        for j in 0..=bays_y {
            let yj = j as f64 * bay;
            for i in 0..bays_x {
                n += 1;
                let (x0, x1) = (i as f64 * bay + 0.2, (i + 1) as f64 * bay - 0.2);
                let b = Bx::new([x0, x1], [yj - 0.15, yj + 0.15], beam_z);
                beams.push(b);
                contained.push(ctx.element("IFCBEAM", &format!("B-L{level}-{n}"), sp, zk, &b, "$"));
            }
        }
        for i in 0..=bays_x {
            let xi = i as f64 * bay;
            for j in 0..bays_y {
                n += 1;
                let (y0, y1) = (j as f64 * bay + 0.2, (j + 1) as f64 * bay - 0.2);
                let b = Bx::new([xi - 0.15, xi + 0.15], [y0, y1], beam_z);
                beams.push(b);
                contained.push(ctx.element("IFCBEAM", &format!("B-L{level}-{n}"), sp, zk, &b, "$"));
            }
        }

        // Walls, with the south wall carrying the door opening.
        let wall_z = [zk, zk + h - 0.25];
        let walls = [
            ("S", Bx::new([-0.4, xs + 0.4], [-0.4, -0.2], wall_z)),
            ("N", Bx::new([-0.4, xs + 0.4], [ys + 0.2, ys + 0.4], wall_z)),
            ("W", Bx::new([-0.4, -0.2], [-0.2, ys + 0.2], wall_z)),
            ("E", Bx::new([xs + 0.2, xs + 0.4], [-0.2, ys + 0.2], wall_z)),
        ];
        let mut south_wall = 0;
        for (side, b) in walls {
            let id = ctx.element(
                "IFCWALL",
                &format!("W-L{level}-{side}"),
                sp,
                zk,
                &b,
                ".STANDARD.",
            );
            ctx.pset(
                id,
                "Pset_WallCommon",
                &[
                    ("IsExternal", "IFCBOOLEAN(.T.)".to_string()),
                    ("FireRating", "IFCLABEL('60')".to_string()),
                ],
            );
            contained.push(id);
            if side == "S" {
                south_wall = id;
            }
        }

        // Door in the south wall, with its opening.
        let door_box = Bx::new(
            [bay / 2.0 - 0.45, bay / 2.0 + 0.45],
            [-0.4, -0.2],
            [zk, zk + 2.1],
        );
        let (door_place, door_shape) = ctx.box_geometry(sp, zk, &door_box);
        let door_height = ctx.len(2.1);
        let door_width = ctx.len(0.9);
        let door = ctx.w.add_rooted(|g| {
            format!(
                "IFCDOOR('{g}',$,'D-L{level}',$,$,#{door_place},#{door_shape},$,{door_height},{door_width},.DOOR.,.SINGLE_SWING_LEFT.,$)"
            )
        });
        contained.push(door);
        let (open_place, open_shape) = ctx.box_geometry(sp, zk, &door_box);
        let opening = ctx.w.add_rooted(|g| {
            format!(
                "IFCOPENINGELEMENT('{g}',$,'Opening D-L{level}',$,$,#{open_place},#{open_shape},$,.OPENING.)"
            )
        });
        ctx.w
            .add_rooted(|g| format!("IFCRELVOIDSELEMENT('{g}',$,$,$,#{south_wall},#{opening})"));
        ctx.w
            .add_rooted(|g| format!("IFCRELFILLSELEMENT('{g}',$,$,$,#{opening},#{door})"));

        // Rigid duct segments.
        for d in 0..ducts_per_storey {
            let j = d % duct_rows;
            let offset = (d / duct_rows) as f64;
            let yc = (j as f64 + 0.5) * bay + 0.6 * offset;
            let clash = o.clash_ducts && d % 2 == 0;
            let z = if clash {
                [zk + h - 0.65, zk + h - 0.35]
            } else {
                [zk + h - 1.15, zk + h - 0.85]
            };
            let b = Bx::new([0.5, xs - 0.5], [yc - 0.2, yc + 0.2], z);
            if k == 0 && clash {
                duct_clashes_per_storey += beams.iter().filter(|beam| beam.meets(&b)).count();
            }
            let id = ctx.element(
                "IFCDUCTSEGMENT",
                &format!("Duct L{level}-{}", d + 1),
                sp,
                zk,
                &b,
                ".RIGIDSEGMENT.",
            );
            ctx.pset(
                id,
                "Pset_DuctSegmentCommon",
                &[(
                    "Reference",
                    format!("IFCIDENTIFIER('DUCT-L{level}-{}')", d + 1),
                )],
            );
            contained.push(id);
        }

        ctx.w.add_rooted(|g| {
            format!(
                "IFCRELCONTAINEDINSPATIALSTRUCTURE('{g}',$,$,$,{},#{storey})",
                list(&contained)
            )
        });
    }

    // Aggregation: project -> site -> building -> storeys.
    ctx.w
        .add_rooted(|g| format!("IFCRELAGGREGATES('{g}',$,$,$,#{project},{})", list(&[site])));
    ctx.w.add_rooted(|g| {
        format!(
            "IFCRELAGGREGATES('{g}',$,$,$,#{site},{})",
            list(&[building])
        )
    });
    if !storey_ids.is_empty() {
        ctx.w.add_rooted(|g| {
            format!(
                "IFCRELAGGREGATES('{g}',$,$,$,#{building},{})",
                list(&storey_ids)
            )
        });
    }

    let header = "ISO-10303-21;\n\
HEADER;\n\
FILE_DESCRIPTION(('ViewDefinition [DesignTransferView]'),'2;1');\n\
FILE_NAME('plumb-gen.ifc','',(''),(''),'plumb-gen','plumb-gen','');\n\
FILE_SCHEMA(('IFC4'));\n\
ENDSEC;\n\
DATA;\n";
    let text = format!("{header}{}ENDSEC;\nEND-ISO-10303-21;\n", ctx.w.text);

    let storeys = o.storeys as usize;
    // Counts saturate: huge grids must not overflow, even when no storey is written.
    let columns_per_storey = bays_x
        .saturating_add(1)
        .saturating_mul(bays_y.saturating_add(1));
    let beams_per_storey = bays_x
        .saturating_mul(bays_y.saturating_add(1))
        .saturating_add(bays_y.saturating_mul(bays_x.saturating_add(1)));
    let summary = GenSummary {
        storeys,
        columns: storeys.saturating_mul(columns_per_storey),
        beams: storeys.saturating_mul(beams_per_storey),
        slabs: storeys,
        walls: storeys.saturating_mul(4),
        doors: storeys,
        ducts: storeys.saturating_mul(ducts_per_storey),
        expected_duct_beam_clashes: storeys.saturating_mul(duct_clashes_per_storey),
        entities: ctx.w.count,
    };
    (text, summary)
}
