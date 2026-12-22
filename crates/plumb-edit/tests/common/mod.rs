#![allow(dead_code)]
//! Shared test model for plumb-edit tests (not a test target itself).

use plumb_step::{EntityId, StepFile};

/// A 22-character GlobalId made of digits: `n` padded with zeros.
pub fn gid(n: u32) -> String {
    format!("{n:0>22}")
}

/// Small model with two walls sharing a placement, a door with its own placement, a child placement,
/// a property set shared by two objects, a storey, a containment, and malformed corner cases.
pub fn model_text() -> String {
    let g = |n: u32| gid(n);
    format!(
        "ISO-10303-21;\n\
HEADER;\n\
FILE_DESCRIPTION((''),'2;1');\n\
FILE_NAME('','',(''),(''),'','','');\n\
FILE_SCHEMA(('IFC4'));\n\
ENDSEC;\n\
DATA;\n\
#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCLOCALPLACEMENT($,#2);\n\
#4=IFCCARTESIANPOINT((1000.,2000.,0.));\n\
#5=IFCAXIS2PLACEMENT3D(#4,$,$);\n\
#6=IFCLOCALPLACEMENT(#3,#5);\n\
#7=IFCCARTESIANPOINT((5.,6.));\n\
#8=IFCAXIS2PLACEMENT2D(#7,$);\n\
#9=IFCLOCALPLACEMENT($,#8);\n\
#20=IFCOWNERHISTORY($,$,$,$,$,$,$,$);\n\
#10=IFCWALL('{g10}',#20,'Wall A',$,$,#3,$,$);\n\
#11=IFCWALL('{g11}',#20,'Wall B',$,$,#3,$,$);\n\
#12=IFCDOOR('{g12}',#20,'Door',$,$,#6,$,$,$,$);\n\
#30=IFCPROPERTYSET('{g30}',#20,'Pset_WallCommon',$,(#31,#32));\n\
#31=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2HR'),$);\n\
#32=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.F.),$);\n\
#33=IFCRELDEFINESBYPROPERTIES('{g33}',#20,$,$,(#10,#11),#30);\n\
#34=IFCPROPERTYSET('{g34}',#20,'Pset_DoorCommon',$,(#31));\n\
#35=IFCRELDEFINESBYPROPERTIES('{g35}',#20,$,$,(#12),#34);\n\
#50=IFCRELCONTAINEDINSPATIALSTRUCTURE('{g50}',#20,$,$,(#10,#11,#12),#60);\n\
#60=IFCBUILDINGSTOREY('{g60}',#20,'Level 1',$,$,#3,$,$,.ELEMENT.,0.);\n\
#70=IFCWALL('{g70}',#20,'Flat',$,$,#9,$,$);\n\
#71=IFCWALL('{g71}',#20,'NoPlace',$,$,$,$,$);\n\
#80=IFCTHING('{g80}',#20,'Short');\n\
#91=IFCLOCALPLACEMENT(#6,#5);\n\
#37=IFCWALL('{g37}',#20,'Host',$,$,#3,#10,$);\n\
#38=IFCWALL('{g38}',#20,'CycA',$,$,$,#39,$);\n\
#39=IFCWALL('{g39}',#38,'CycB',$,$,$,$,$);\n\
ENDSEC;\n\
END-ISO-10303-21;\n",
        g10 = g(10),
        g11 = g(11),
        g12 = g(12),
        g30 = g(30),
        g33 = g(33),
        g34 = g(34),
        g35 = g(35),
        g50 = g(50),
        g60 = g(60),
        g70 = g(70),
        g71 = g(71),
        g80 = g(80),
        g37 = g(37),
        g38 = g(38),
        g39 = g(39),
    )
}

pub fn model() -> StepFile {
    StepFile::parse(model_text().as_bytes()).expect("test model parses")
}

/// Ids in the test model that are data entities.
pub fn all_ids(file: &StepFile) -> Vec<EntityId> {
    file.iter().map(|e| e.id).collect()
}
