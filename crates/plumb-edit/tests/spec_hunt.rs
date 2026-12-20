//! Boss suite for the bug-hunt findings in plumb-edit (contract v0.3.3/v0.3.4): edits near the
//! top of the id range, and Delete of a reference wrapped in a typed parameter.

use plumb_edit::{EditOp, Editor};
use plumb_step::{StepFile, Value, MAX_ENTITY_ID};

fn file(data: &str) -> StepFile {
    let text = format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    );
    StepFile::parse(text.as_bytes()).expect("fixture parses")
}

/// Writes the file and parses it again.
fn reparse(f: &StepFile) -> StepFile {
    StepFile::parse(f.to_step_string().as_bytes()).expect("written file parses again")
}

#[test]
fn move_next_to_the_largest_id_stays_in_range_and_round_trips() {
    let top = MAX_ENTITY_ID - 1;
    let f = file(&format!(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n\
         #2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCLOCALPLACEMENT($,#2);\n\
         #10=IFCWALL('0000000000000000000010',$,'A',$,$,#3,$,$,$);\n\
         #{top}=IFCWALL('0000000000000000000011',$,'B',$,$,$,$,$,$);"
    ));
    let mut ed = Editor::new(f);
    ed.apply(&[EditOp::Move {
        id: 10,
        delta: [1.0, 0.0, 0.0],
    }])
    .expect("Move of a valid placement");
    assert!(ed.file().iter().all(|e| e.id <= MAX_ENTITY_ID));
    let again = reparse(ed.file());
    assert_eq!(again.len(), ed.file().len());
}

#[test]
fn delete_clears_typed_references_in_lists_and_arguments() {
    let f = file(
        "#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);\n\
         #10=IFCWALL('0000000000000000000010',$,'A',$,$,$,$,$,$);\n\
         #11=IFCWALL('0000000000000000000011',$,'B',$,$,$,$,$,$);\n\
         #20=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000000020',$,$,$,(IFCLABEL(#10),#11),#1);\n\
         #21=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000000021',$,$,$,(IFCLABEL(#10)),#1);\n\
         #30=IFCPROPERTYSINGLEVALUE('P',$,IFCLABEL(#10),$);",
    );
    let mut ed = Editor::new(f);
    ed.apply(&[EditOp::Delete { id: 10 }]).expect("Delete");
    let out = ed.file();
    assert!(
        out.iter().all(|e| !e.refs().contains(&10)),
        "no reference to #10 is left"
    );
    let kept = out.get(20).expect("#20 still relates #11");
    assert_eq!(kept.args[4], Value::List(vec![Value::Ref(11)]));
    assert!(out.get(21).is_none(), "#21 lost its only related object");
    assert_eq!(out.get(30).expect("#30 stays").args[2], Value::Null);
    reparse(out);
}
