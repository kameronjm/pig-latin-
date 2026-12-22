//! Acceptance suite for contract v0.4.2 in plumb-edit: GlobalId errors and no-op transactions (edit_msgs).
//! Each item is one module. Tests named guard_* pin behaviour that must not change; every
//! other test fails on v0.4.1 and passes once v0.4.2 is implemented.

mod edit_msgs {
    //! Acceptance tests for contract v0.4.2, plumb-edit: the GlobalId length rule (`BadGlobalId`)
    //! and no-op transactions (a transaction whose changeset is empty records nothing).
    //! Every test quotes the contract sentence it pins; guards are named `guard_`.

    use plumb_edit::{Changeset, EditError, EditOp, Editor, PropertyValue};
    use plumb_step::{Entity, EntityId, StepFile, Value};

    const HDR: &str = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n";
    const FTR: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

    /// 22 characters: a valid IFC GlobalId.
    const GID22: &str = "0atkRQgbH5pHU9yAA3vjZd";
    /// 21 characters.
    const GID21: &str = "0atkRQgbH5pHU9yAA3vjZ";
    /// 23 characters.
    const GID23: &str = "0atkRQgbH5pHU9yAA3vjZdX";
    /// 22 characters: the GlobalId of a second wall.
    const GID22_B: &str = "1Zg3s8Hn1Z9Pw0p2y8O0aB";
    /// 22 characters: the GlobalId of a property set.
    const PSET_GID: &str = "2AltqadEmAigL70weLLI5n";
    /// 22 characters: the GlobalId of a relationship.
    const REL_GID: &str = "0UTN08UW0wDxYRIo3wj7EZ";
    /// 22 characters (U+00E9 as a STEP `\X2\` escape, then 21 ASCII letters): 23 bytes.
    const ACCENT22: &str = "\\X2\\00E9\\X0\\abcdefghijklmnopqrstu";

    fn model(data: &str) -> StepFile {
        let text = format!("{HDR}{data}{FTR}");
        StepFile::parse(text.as_bytes()).expect("test model must parse")
    }

    /// Placement #14 (axis #15 at the origin point #16) and wall #20 with GlobalId `gid`.
    fn wall(gid: &str) -> String {
        format!(
            "#14=IFCLOCALPLACEMENT($,#15);\n#15=IFCAXIS2PLACEMENT3D(#16,$,$);\n#16=IFCCARTESIANPOINT((0.0,0.0,0.0));\n#20=IFCWALL('{gid}',$,'Wall A',$,$,#14,$,$,$);\n"
        )
    }

    /// Placement #14 (2D axis #15 at point #16 = (1.0, 2.0)) and wall #20 with GlobalId `gid`.
    fn wall_2d(gid: &str) -> String {
        format!(
            "#14=IFCLOCALPLACEMENT($,#15);\n#15=IFCAXIS2PLACEMENT2D(#16,$);\n#16=IFCCARTESIANPOINT((1.0,2.0));\n#20=IFCWALL('{gid}',$,'Wall A',$,$,#14,$,$,$);\n"
        )
    }

    /// Walls #20 ('Wall A') and #21 ('Wall B') that share placement #14.
    fn two_walls(gid20: &str, gid21: &str) -> String {
        format!(
            "#14=IFCLOCALPLACEMENT($,#15);\n#15=IFCAXIS2PLACEMENT3D(#16,$,$);\n#16=IFCCARTESIANPOINT((0.0,0.0,0.0));\n#20=IFCWALL('{gid20}',$,'Wall A',$,$,#14,$,$,$);\n#21=IFCWALL('{gid21}',$,'Wall B',$,$,#14,$,$,$);\n"
        )
    }

    fn rename(id: EntityId, value: &str) -> EditOp {
        EditOp::SetName {
            id,
            value: Some(value.to_string()),
        }
    }

    fn wrong_length_message(len: usize) -> String {
        format!("entity #20 has a GlobalId of {len} characters; an IFC GlobalId has 22")
    }

    fn order(file: &StepFile) -> Vec<EntityId> {
        file.iter().map(|e| e.id).collect()
    }

    /// One op of every kind, all aimed at `id`.
    fn all_ops(id: EntityId) -> Vec<EditOp> {
        vec![
            EditOp::SetName {
                id,
                value: Some("x".to_string()),
            },
            EditOp::SetDescription { id, value: None },
            EditOp::SetObjectType {
                id,
                value: Some("x".to_string()),
            },
            EditOp::SetTag {
                id,
                value: Some("x".to_string()),
            },
            EditOp::Move {
                id,
                delta: [1.0, 0.0, 0.0],
            },
            EditOp::SetProperty {
                id,
                pset: "Pset_X".to_string(),
                name: "A".to_string(),
                value: PropertyValue::Int(1),
            },
            EditOp::RemoveProperty {
                id,
                pset: "Pset_X".to_string(),
                name: "A".to_string(),
            },
            EditOp::Delete { id },
        ]
    }

    // -----------------------------------------------------------------------------------------
    // E1: the GlobalId length rule
    // -----------------------------------------------------------------------------------------

    // Contract (v0.4.2): "Every op performs this check first, before any change, so a failing op
    // leaves the file and history unchanged." The first op is valid and must not stay applied; the
    // second op's 21-character GlobalId gives BadGlobalId(21, 21). Fails on the skeleton: the second op
    // gives NotRooted(21) (ops.rs:502-507). The file and history equality checks would pass there, so
    // the variant assertion is the one that fails.
    #[test]
    fn e1_failing_op_after_a_valid_op_leaves_file_and_history_unchanged() {
        let original = model(&two_walls(GID22, GID21));
        let mut ed = Editor::new(original.clone());
        let err = ed
            .apply(&[rename(20, "Renamed"), rename(21, "x")])
            .expect_err("the second op must be refused");
        assert!(
            matches!(err, EditError::BadGlobalId(21, 21)),
            "gave {err:?}, expected BadGlobalId(21, 21)"
        );
        assert_eq!(ed.file(), &original, "the first op must not stay applied");
        assert_eq!(
            ed.file().get(20).expect("#20 exists").str_at(2),
            Some("Wall A"),
            "name of #20 after the failed transaction"
        );
        assert_eq!(ed.undo_len(), 0, "a failed transaction records nothing");
    }

    // Contract (v0.4.2), plumb-edit Semantics: "An op's target `id` must exist (`NotFound`).
    // Argument 0 must be a String, otherwise `NotRooted` (for example `$` or a reference). A String
    // whose length in characters is not 22 is `BadGlobalId(id, len)` (v0.4.2). Display: `entity
    // #<id> has a GlobalId of <len> characters; an IFC GlobalId has 22`."
    // Fails on the skeleton: plumb-edit/src/ops.rs:502-507 (`check_rooted`) maps every
    // non-22-character String to `NotRooted(20)`, never to `BadGlobalId`.
    #[test]
    fn e1_wrong_length_global_id_is_bad_global_id_with_its_length() {
        for (gid, len) in [(GID21, 21_usize), (GID23, 23_usize)] {
            let original = model(&wall(gid));
            let mut ed = Editor::new(original.clone());
            let ops = [
                rename(20, "x"),
                EditOp::SetDescription {
                    id: 20,
                    value: Some("y".to_string()),
                },
                EditOp::Delete { id: 20 },
            ];
            for op in ops {
                let err = ed
                    .apply(std::slice::from_ref(&op))
                    .expect_err("a wrong-length GlobalId must be refused");
                assert!(
                    matches!(err, EditError::BadGlobalId(20, n) if n == len),
                    "op {op:?} with a {len}-character GlobalId gave {err:?}, expected BadGlobalId(20, {len})"
                );
                assert_eq!(
                    err.to_string(),
                    wrong_length_message(len),
                    "Display of the error for op {op:?}"
                );
            }
            assert_eq!(
                ed.file(),
                &original,
                "a refused op changes nothing ({len} characters)"
            );
            assert_eq!(
                ed.undo_len(),
                0,
                "a refused op records no undo step ({len} characters)"
            );
        }
    }

    // Contract (v0.4.2): "A String whose length in characters is not 22 is `BadGlobalId(id, len)`",
    // for every op kind: the same check runs first in all eight ops. Fails on the skeleton
    // (ops.rs:502-507 gives NotRooted(20) for every length other than 22).
    #[test]
    fn e1_global_id_of_wrong_length_is_bad_global_id_for_every_op() {
        for (gid, len) in [(GID21, 21_usize), (GID23, 23_usize), ("", 0_usize)] {
            let original = model(&wall(gid));
            for op in all_ops(20) {
                let mut ed = Editor::new(original.clone());
                let err = ed
                    .apply(std::slice::from_ref(&op))
                    .expect_err("a GlobalId of the wrong length must be refused");
                assert!(
                    matches!(err, EditError::BadGlobalId(20, n) if n == len),
                    "op {op:?} on a {len}-character GlobalId gave {err:?}, expected BadGlobalId(20, {len})"
                );
                assert_eq!(
                    err.to_string(),
                    wrong_length_message(len),
                    "Display for op {op:?}"
                );
                assert_eq!(ed.file(), &original, "op {op:?} changed the file");
                assert_eq!(ed.undo_len(), 0, "op {op:?} recorded an undo step");
            }
        }
    }

    // Contract (v0.4.2): "A String whose length in characters is not 22 is `BadGlobalId(id, len)`".
    // An empty String has length 0. Fails on the skeleton (ops.rs:502-507 gives NotRooted(20)).
    #[test]
    fn e1_empty_global_id_is_bad_global_id_with_length_zero() {
        let original = model(&wall(""));
        let mut ed = Editor::new(original.clone());
        let err = ed
            .apply(&[rename(20, "x")])
            .expect_err("an empty GlobalId must be refused");
        assert!(
            matches!(err, EditError::BadGlobalId(20, 0)),
            "empty GlobalId gave {err:?}, expected BadGlobalId(20, 0)"
        );
        assert_eq!(err.to_string(), wrong_length_message(0), "Display");
        assert_eq!(ed.file(), &original, "a refused op changes nothing");
    }

    // Contract (v0.4.2): "The length is counted in characters" (the contract's "length in
    // characters"). Twenty-one 'é' are 42 bytes but 21 characters: refused with 21, not 42.
    // Twenty-two 'é' are accepted. Fails on the skeleton for the 21-character case
    // (ops.rs:502-507 gives NotRooted(20)).
    #[test]
    fn e1_length_is_counted_in_characters_not_bytes() {
        let mut short = StepFile::new("IFC4");
        short
            .insert(Entity::new(
                20,
                "IFCWALL",
                vec![
                    Value::String("é".repeat(21)),
                    Value::Null,
                    Value::String("Wall A".to_string()),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                ],
            ))
            .expect("insert the wall");
        let original = short.clone();
        let mut ed = Editor::new(short);
        let err = ed
            .apply(&[rename(20, "x")])
            .expect_err("21 characters must be refused");
        assert!(
            matches!(err, EditError::BadGlobalId(20, 21)),
            "21 'é' (42 bytes) gave {err:?}, expected BadGlobalId(20, 21)"
        );
        assert_eq!(ed.file(), &original, "a refused op changes nothing");

        let mut long = StepFile::new("IFC4");
        long.insert(Entity::new(
            20,
            "IFCWALL",
            vec![
                Value::String("é".repeat(22)),
                Value::Null,
                Value::String("Wall A".to_string()),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
            ],
        ))
        .expect("insert the wall");
        let mut ok = Editor::new(long);
        let changes = ok
            .apply(&[rename(20, "Renamed")])
            .expect("22 characters are a valid GlobalId, whatever their byte length");
        assert_eq!(changes.modified, vec![20], "the rename changes entity #20");
    }

    // Contract (v0.4.2): "Every op performs this check first, before any change". For a 21-character
    // GlobalId, the wrong-length error must come before every other check of the op: the entity has
    // no argument 4 (SetObjectType would be `Invalid`), no placement (Move would be `NoPlacement`), the
    // delta is NaN (Move would be `Invalid`), and the real value is NaN (SetProperty would be `Invalid`).
    // Fails on the skeleton: check_rooted gives NotRooted(80) (ops.rs:502-507).
    #[test]
    fn e1_global_id_is_checked_first_by_every_op_kind() {
        let data = format!("#80=IFCTHING('{GID21}',$,'Short');\n");
        let original = model(&data);
        let mut ed = Editor::new(original.clone());
        let ops = [
            EditOp::SetObjectType {
                id: 80,
                value: Some("x".to_string()),
            },
            EditOp::Move {
                id: 80,
                delta: [f64::NAN, 0.0, 0.0],
            },
            EditOp::SetProperty {
                id: 80,
                pset: "Pset_X".to_string(),
                name: "A".to_string(),
                value: PropertyValue::Real(f64::NAN),
            },
            EditOp::Delete { id: 80 },
        ];
        for op in ops {
            let err = ed
                .apply(std::slice::from_ref(&op))
                .expect_err("a 21-character GlobalId must be refused");
            assert!(
                matches!(err, EditError::BadGlobalId(80, 21)),
                "op {op:?} gave {err:?}, expected BadGlobalId(80, 21) (the GlobalId is checked first)"
            );
        }
        assert_eq!(ed.file(), &original, "no refused op changes the file");
        assert_eq!(ed.undo_len(), 0, "no refused op records an undo step");
    }

    // Contract (v0.4.2), plumb-edit Semantics: "A String whose length in characters is not 22 is
    // `BadGlobalId(id, len)`" and "an op's target `id` must exist (`NotFound`)". Guard: the
    // target-existence check still comes first for an unknown id. Passes on the skeleton
    // (check_rooted returns NotFound at ops.rs:503).
    #[test]
    fn guard_unknown_target_stays_not_found() {
        let original = model(&wall(GID22));
        let mut ed = Editor::new(original.clone());
        let err = ed
            .apply(&[rename(999, "x")])
            .expect_err("an unknown target must be refused");
        assert!(
            matches!(err, EditError::NotFound(999)),
            "gave {err:?}, expected NotFound(999)"
        );
        assert_eq!(ed.file(), &original, "a refused op changes nothing");
    }

    // Guard (v0.4.2 keeps it): "A String whose length in characters is not 22" counts characters,
    // so a 22-character GlobalId with an accent (23 bytes) is still accepted. Passes now:
    // check_rooted counts chars() (ops.rs:505) and accepts 22. A byte-based check would reject it.
    #[test]
    fn guard_global_id_of_22_characters_with_an_accent_is_accepted() {
        let mut ed = Editor::new(model(&wall(ACCENT22)));
        let changes = ed
            .apply(&[rename(20, "x")])
            .expect("a 22-character GlobalId is valid");
        assert_eq!(changes.modified, vec![20], "changeset of the rename");
        assert_eq!(ed.undo_len(), 1, "the rename is one undo step");
    }

    // Guard (unchanged by v0.4.2): "Argument 0 must be a String, otherwise `NotRooted` (for example
    // `$` or a reference)." Passes now (ops.rs:505) and must keep passing.
    #[test]
    fn guard_non_string_argument_0_stays_not_rooted() {
        let mut ed = Editor::new(model("#20=IFCWALL($,$,'Wall A',$,$,$,$,$,$);\n"));
        let err = ed
            .apply(&[rename(20, "x")])
            .expect_err("a $ GlobalId must be refused");
        assert!(
            matches!(err, EditError::NotRooted(20)),
            "a $ GlobalId gave {err:?}, expected NotRooted(20)"
        );
        assert!(
            err.to_string().starts_with("entity #20 has no GlobalId"),
            "{err}"
        );
    }

    // Guard (unchanged by v0.4.2): a reference at argument 0 is `NotRooted` as well. Passes now
    // (ops.rs:505 maps a non-String to NotRooted).
    #[test]
    fn guard_reference_at_argument_0_stays_not_rooted() {
        let mut ed = Editor::new(model(
            "#14=IFCWALL(#20,$,'Wall A',$,$,$,$,$,$);\n#20=IFCWALL($,$,'B',$,$,$,$,$,$);\n",
        ));
        let err = ed
            .apply(&[rename(14, "x")])
            .expect_err("a reference at argument 0 must be refused");
        assert!(
            matches!(err, EditError::NotRooted(14)),
            "a reference at argument 0 gave {err:?}, expected NotRooted(14)"
        );
    }

    // Guard: "Every op performs this check first" also means a NotRooted target is reported before a
    // NaN delta is looked at (Move). Passes now: move_product calls check_rooted (ops.rs:140) before
    // the finiteness check (ops.rs:141).
    #[test]
    fn guard_move_checks_a_null_global_id_before_a_non_finite_delta() {
        let mut ed = Editor::new(model("#20=IFCWALL($,$,'Wall A',$,$,$,$,$,$);\n"));
        let err = ed
            .apply(&[EditOp::Move {
                id: 20,
                delta: [f64::NAN, 0.0, 0.0],
            }])
            .expect_err("a $ GlobalId must be refused before the delta is checked");
        assert!(
            matches!(err, EditError::NotRooted(20)),
            "gave {err:?}, expected NotRooted(20)"
        );
    }

    // -----------------------------------------------------------------------------------------
    // E2: a transaction whose changeset is empty records nothing
    // -----------------------------------------------------------------------------------------

    // Contract (v0.4.2), plumb-edit Semantics: "A transaction whose changeset is empty records nothing
    // (v0.4.2): every op was a no-op, for example a same-value `SetName` ... no undo step is pushed ...
    // and `apply` returns `Ok` with the empty `Changeset`." Fails on the skeleton: Editor::apply
    // (plumb-edit/src/lib.rs:153) pushes an undo entry for every Ok transaction, so undo_len() is 1.
    #[test]
    fn e2_same_value_rename_records_no_undo_step() {
        let original = model(&wall(GID22));
        let mut ed = Editor::new(original.clone());
        let changes = ed
            .apply(&[rename(20, "Wall A")])
            .expect("a same-value rename is Ok");
        assert_eq!(changes, Changeset::default(), "the changeset is empty");
        assert_eq!(
            ed.undo_len(),
            0,
            "an empty transaction records no undo step"
        );
        assert!(
            !ed.can_undo(),
            "nothing to undo after a no-op, can_undo() is {}",
            ed.can_undo()
        );
        assert_eq!(ed.file(), &original, "the file is unchanged");
    }

    // Contract (v0.4.2): "a null over a null `SetDescription`" is a no-op: no undo step, empty changeset.
    // Fails on the skeleton (lib.rs:153 records the transaction).
    #[test]
    fn e2_null_over_null_description_records_no_undo_step() {
        let original = model(&wall(GID22));
        let mut ed = Editor::new(original.clone());
        let changes = ed
            .apply(&[EditOp::SetDescription {
                id: 20,
                value: None,
            }])
            .expect("a null over a null description is Ok");
        assert_eq!(changes, Changeset::default(), "the changeset is empty");
        assert_eq!(
            ed.undo_len(),
            0,
            "an empty transaction records no undo step"
        );
        assert_eq!(ed.file(), &original, "the file is unchanged");
    }

    // Contract (v0.4.2), plumb-edit Semantics, Move: "A `delta` of `[0.0, 0.0, 0.0]` is a no-op (v0.4.2):
    // after the placement checks and the `delta[2]` check have passed, the op returns `Ok` without
    // changing the file or journaling anything, so its transaction is empty and records nothing."
    // Fails on the skeleton: move_product (ops.rs:139-170) allocates a new point and axis placement,
    // and Editor::apply records it (undo_len() is 1).
    #[test]
    fn e2_zero_move_records_no_undo_step() {
        let original = model(&wall(GID22));
        let mut ed = Editor::new(original.clone());
        let changes = ed
            .apply(&[EditOp::Move {
                id: 20,
                delta: [0.0, 0.0, 0.0],
            }])
            .expect("a zero move is Ok");
        assert_eq!(changes, Changeset::default(), "a zero move changes nothing");
        assert_eq!(ed.undo_len(), 0, "a zero move records no undo step");
        assert_eq!(
            ed.file(),
            &original,
            "a zero move leaves the file unchanged"
        );
    }

    // Same contract sentence as above, with a 2D placement (delta[2] = 0 passes the 2D check).
    // Fails on the skeleton (ops.rs:139-170 allocates a point and an axis placement).
    #[test]
    fn e2_zero_move_of_a_2d_placement_records_no_undo_step() {
        let original = model(&wall_2d(GID22));
        let mut ed = Editor::new(original.clone());
        let changes = ed
            .apply(&[EditOp::Move {
                id: 20,
                delta: [0.0, 0.0, 0.0],
            }])
            .expect("a zero move of a 2D placement is Ok");
        assert_eq!(changes, Changeset::default(), "a zero move changes nothing");
        assert_eq!(ed.undo_len(), 0, "a zero move records no undo step");
        assert_eq!(
            ed.file(),
            &original,
            "a zero move leaves the 2D placement unchanged"
        );
    }

    // Contract (v0.4.2), plumb-edit Semantics, Move: a zero move of a shared placement makes no
    // copy-on-write copy, so the file, including iter() order, is unchanged. Fails on the skeleton:
    // ops.rs:150-159 copies the shared placement (a new IFCLOCALPLACEMENT, point and axis) and records it.
    #[test]
    fn e2_zero_move_of_a_shared_placement_copies_nothing() {
        let original = model(&two_walls(GID22, GID22_B));
        let mut ed = Editor::new(original.clone());
        let changes = ed
            .apply(&[EditOp::Move {
                id: 20,
                delta: [0.0, 0.0, 0.0],
            }])
            .expect("a zero move of a shared placement is Ok");
        assert_eq!(changes, Changeset::default(), "a zero move changes nothing");
        assert_eq!(ed.undo_len(), 0, "a zero move records no undo step");
        assert_eq!(
            ed.file(),
            &original,
            "a zero move of a shared placement leaves the file unchanged"
        );
        assert_eq!(
            order(ed.file()),
            order(&original),
            "iter() order after a zero move of a shared placement"
        );
    }

    // Contract (v0.4.2): "A transaction whose changeset is empty records nothing ... for example a
    // same-value `SetName`, a null over a null `SetDescription`, or a `Move` by `[0.0, 0.0, 0.0]`". The
    // same rule covers a same-value SetProperty (the value keeps its type name and the set is not
    // privatized). Fails on the skeleton: undo_len() is 1 (lib.rs:153).
    #[test]
    fn e2_same_value_property_records_no_undo_step() {
        let data = format!(
            "{}#30=IFCPROPERTYSINGLEVALUE('LoadBearing',$,IFCBOOLEAN(.T.),$);\n#31=IFCPROPERTYSET('{PSET_GID}',$,'Pset_X',$,(#30));\n#32=IFCRELDEFINESBYPROPERTIES('{REL_GID}',$,$,$,(#20),#31);\n",
            wall(GID22)
        );
        let original = model(&data);
        let mut ed = Editor::new(original.clone());
        let changes = ed
            .apply(&[EditOp::SetProperty {
                id: 20,
                pset: "Pset_X".to_string(),
                name: "LoadBearing".to_string(),
                value: PropertyValue::Bool(true),
            }])
            .expect("a same-value property is Ok");
        assert_eq!(
            changes,
            Changeset::default(),
            "the changeset of a same-value property is empty"
        );
        assert_eq!(
            ed.undo_len(),
            0,
            "an empty transaction records no undo step"
        );
        assert_eq!(ed.file(), &original, "the file is unchanged");
    }

    // Contract (v0.4.2): "A transaction whose changeset is empty records nothing ... the redo stack
    // is kept". Fails on the skeleton: lib.rs:157 clears the redo stack on every Ok, so redo_len() is 0.
    #[test]
    fn e2_no_op_keeps_the_redo_stack() {
        let mut ed = Editor::new(model(&wall(GID22)));
        ed.apply(&[rename(20, "Renamed")]).expect("rename");
        ed.undo().expect("undo the rename");
        assert_eq!(ed.redo_len(), 1, "one redoable transaction after the undo");
        // The name is "Wall A" again, so this rename is a no-op.
        let changes = ed.apply(&[rename(20, "Wall A")]).expect("no-op rename");
        assert_eq!(changes, Changeset::default(), "the changeset is empty");
        assert_eq!(ed.redo_len(), 1, "a no-op keeps the redo stack");
        ed.redo().expect("redo is still available after the no-op");
        assert_eq!(
            ed.file().get(20).expect("#20 exists").str_at(2),
            Some("Renamed"),
            "the redo re-applies the rename"
        );
    }

    // Contract (v0.4.2): "no undo step is pushed". A no-op after a real edit must not add an undo step,
    // so one undo still reverts the real edit. Fails on the skeleton (undo_len is 2, not 1).
    #[test]
    fn e2_no_op_is_not_an_undo_step() {
        let mut ed = Editor::new(model(&wall(GID22)));
        ed.apply(&[rename(20, "Renamed")]).expect("rename");
        ed.apply(&[rename(20, "Renamed")]).expect("no-op rename");
        assert_eq!(ed.undo_len(), 1, "the no-op is not an undo step");
        let inverse = ed.undo().expect("the rename is still undoable");
        assert_eq!(inverse.modified, vec![20], "the undo changes entity #20");
        assert_eq!(
            ed.file().get(20).expect("#20 exists").str_at(2),
            Some("Wall A"),
            "one undo reverts the rename"
        );
    }

    // Guard (v0.4.2 keeps it): a transaction with at least one real change is recorded as exactly one
    // undo step, and a no-op op inside it does not change that. Passes on the skeleton.
    #[test]
    fn guard_batch_with_a_real_change_is_recorded_once() {
        let mut ed = Editor::new(model(&wall(GID22)));
        let changes = ed
            .apply(&[
                rename(20, "Renamed"),
                EditOp::SetDescription {
                    id: 20,
                    value: None,
                },
            ])
            .expect("batch");
        assert_eq!(changes.modified, vec![20], "one modified entity");
        assert_eq!(ed.undo_len(), 1, "one transaction, one undo step");
    }

    // Guard (v0.4.2 keeps it): a transaction with a no-op op and a real op records one step, the
    // changeset lists only the real change, and undo restores the file exactly. Passes now.
    #[test]
    fn guard_transaction_with_a_no_op_and_a_real_change_records_one_step() {
        let original = model(&two_walls(GID22, GID22_B));
        let mut ed = Editor::new(original.clone());
        let changes = ed
            .apply(&[rename(20, "Wall A"), rename(21, "Renamed")])
            .expect("the batch is Ok");
        assert_eq!(changes.modified, vec![21], "only the real change is listed");
        assert_eq!(ed.undo_len(), 1, "one undo step for the transaction");
        ed.undo().expect("undo the transaction");
        assert_eq!(ed.file(), &original, "undo restores the file");
    }

    // Guard (v0.4.2 keeps it): "An empty `ops` slice is the same case: `Ok` with the empty `Changeset`,
    // nothing recorded", and it keeps the redo stack. Passes now (apply returns early for an empty
    // slice, lib.rs:141-143).
    #[test]
    fn guard_empty_ops_slice_records_nothing_and_keeps_redo() {
        let mut ed = Editor::new(model(&wall(GID22)));
        ed.apply(&[rename(20, "Renamed")]).expect("rename");
        ed.undo().expect("undo");
        let changes = ed.apply(&[]).expect("an empty ops slice is Ok");
        assert_eq!(
            changes,
            Changeset::default(),
            "the changeset of an empty slice is empty"
        );
        assert_eq!(ed.undo_len(), 0, "an empty slice records nothing");
        assert_eq!(ed.redo_len(), 1, "an empty slice keeps the redo stack");
    }

    // Guard (v0.4.2 keeps it): the placement checks run before the zero-move no-op, so a zero move of
    // an element without a placement is still refused (NoPlacement) and records nothing. Passes now
    // (placement_chain, ops.rs:462, fails before any change).
    #[test]
    fn guard_zero_move_without_placement_is_no_placement() {
        let original = model(&format!("#20=IFCWALL('{GID22}',$,'Wall A',$,$,$,$,$,$);\n"));
        let mut ed = Editor::new(original.clone());
        let err = ed
            .apply(&[EditOp::Move {
                id: 20,
                delta: [0.0, 0.0, 0.0],
            }])
            .expect_err("a zero move without a placement must be refused");
        assert!(
            matches!(err, EditError::NoPlacement(20)),
            "gave {err:?}, expected NoPlacement(20)"
        );
        assert_eq!(ed.undo_len(), 0, "a refused move records no undo step");
        assert_eq!(ed.file(), &original, "a refused move changes nothing");
    }

    // Guard (v0.4.2 keeps it): the `delta[2]` check runs before the no-op rule, so a zero x/y move with
    // a non-zero z on a 2D placement is `Invalid` and records nothing. Passes now (ops.rs:145-149).
    #[test]
    fn guard_zero_xy_move_with_nonzero_z_on_2d_placement_is_invalid() {
        let original = model(&wall_2d(GID22));
        let mut ed = Editor::new(original.clone());
        let err = ed
            .apply(&[EditOp::Move {
                id: 20,
                delta: [0.0, 0.0, 1.0],
            }])
            .expect_err("delta[2] must be 0 on a 2D placement");
        assert!(
            matches!(err, EditError::Invalid(_)),
            "gave {err:?}, expected Invalid"
        );
        assert_eq!(ed.undo_len(), 0, "a refused move records no undo step");
        assert_eq!(ed.file(), &original, "a refused move changes nothing");
    }

    // Guard (v0.4.2 keeps it): a real change still records exactly one undo step. Passes now.
    #[test]
    fn guard_real_rename_still_records_one_undo_step() {
        let mut ed = Editor::new(model(&wall(GID22)));
        let changes = ed.apply(&[rename(20, "Renamed")]).expect("rename");
        assert_eq!(changes.modified, vec![20], "changeset of the rename");
        assert_eq!(ed.undo_len(), 1, "one undo step for a real change");
    }

    // Guard (v0.4.2 keeps it): a no-op does not advance the GlobalId counter, so the next new property
    // set gets the same GlobalIds as when the no-op was never applied. Passes now (a no-op draws no
    // GlobalId today).
    #[test]
    fn guard_no_op_leaves_the_next_global_id_unchanged() {
        let set_op = EditOp::SetProperty {
            id: 20,
            pset: "Pset_New".to_string(),
            name: "Mark".to_string(),
            value: PropertyValue::Int(1),
        };
        let mut plain = Editor::new(model(&wall(GID22)));
        plain
            .apply(std::slice::from_ref(&set_op))
            .expect("create set");

        let mut with_no_op = Editor::new(model(&wall(GID22)));
        with_no_op
            .apply(&[rename(20, "Wall A")])
            .expect("no-op rename");
        with_no_op
            .apply(std::slice::from_ref(&set_op))
            .expect("create set");

        assert_eq!(
            with_no_op.file(),
            plain.file(),
            "the new property set must carry the same GlobalIds with or without the no-op"
        );
    }

    // Contract (Move): "For a 2D location, `delta[2]` must be 0 (`Invalid` otherwise) and the new point
    // has 2 coordinates." The rule is older than v0.4.2; the v0.4.2 review found that a 2D axis over a
    // malformed 3-coordinate point kept all 3. A well-formed 2D point keeps its 2.
    #[test]
    fn a_moved_2d_location_gets_a_2_coordinate_point() {
        for point in ["(1.0,2.0)", "(1.0,2.0,7.0)"] {
            let data = format!(
                "#14=IFCLOCALPLACEMENT($,#15);\n#15=IFCAXIS2PLACEMENT2D(#16,$);\n#16=IFCCARTESIANPOINT({point});\n#20=IFCWALL('{GID22}',$,'Wall A',$,$,#14,$,$,$);\n"
            );
            let mut ed = Editor::new(model(&data));
            ed.apply(&[EditOp::Move {
                id: 20,
                delta: [1.5, -1.0, 0.0],
            }])
            .expect("move");
            let file = ed.file();
            let placement = file.get(20).and_then(|e| e.ref_at(5)).expect("placement");
            let axis = file.get(placement).and_then(|e| e.ref_at(1)).expect("axis");
            let moved = file.get(axis).and_then(|e| e.ref_at(0)).expect("point");
            let coords: Vec<f64> = file
                .get(moved)
                .and_then(|e| e.list_at(0))
                .expect("coordinates")
                .iter()
                .map(|v| v.as_f64().expect("a number"))
                .collect();
            assert_eq!(coords, vec![2.5, 1.0], "the point moved from {point}");
        }
    }
}
