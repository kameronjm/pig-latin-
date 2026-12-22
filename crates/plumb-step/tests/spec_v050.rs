//! Acceptance tests for the v0.5.0 number tables of plumb-step (docs/ARCHITECTURE.md, "Number
//! tables").

use plumb_step::{Entity, NumberTable, StepError, StepFile, Value, MIN_TABLE_ROWS};

/// A one-instance file whose single argument is `list`.
fn file_with(list: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX({list});\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

/// The first argument of instance #1 of `file_with(list)`.
fn parsed(list: &str) -> Value {
    let file = StepFile::parse(file_with(list).as_bytes()).expect("the file parses");
    file.get(1).expect("#1").arg(0).expect("argument").clone()
}

/// `n` rows, each `row(i)`, joined into a list.
fn rows(n: usize, row: impl Fn(usize) -> String) -> String {
    let items: Vec<String> = (0..n).map(row).collect();
    format!("({})", items.join(","))
}

fn real_rows(n: usize) -> String {
    rows(n, |i| format!("({i}.5,-{i}.,1.E-{:02})", i % 90))
}

fn int_rows(n: usize) -> String {
    rows(n, |i| format!("({},{},{})", i + 1, i + 2, -(i as i64)))
}

/// The value with every table replaced by the list of its rows, at any depth.
fn expanded(value: &Value) -> Value {
    match value {
        Value::Table(table) => Value::List(table.to_rows()),
        Value::List(items) => Value::List(items.iter().map(expanded).collect()),
        Value::Typed(name, inner) => Value::Typed(name.clone(), Box::new(expanded(inner))),
        other => other.clone(),
    }
}

fn has_table(value: &Value) -> bool {
    match value {
        Value::Table(_) => true,
        Value::List(items) => items.iter().any(has_table),
        Value::Typed(_, inner) => has_table(inner),
        _ => false,
    }
}

#[test]
fn a_long_list_of_real_rows_is_a_table() {
    let value = parsed(&real_rows(MIN_TABLE_ROWS));
    let table = value.as_table().expect("a table");
    assert!(matches!(value, Value::Table(_)));
    assert_eq!((table.len(), table.width()), (MIN_TABLE_ROWS, 3));
    assert!(!table.is_empty());
    assert!(table.integers().is_none());
    let reals = table.reals().expect("reals");
    assert_eq!(reals.len(), 3 * MIN_TABLE_ROWS);
    assert_eq!(&reals[..6], &[0.5, -0.0, 1.0, 1.5, -1.0, 0.1]);
    assert!(reals[1].is_sign_negative(), "-0. keeps its sign");
    assert!(value.as_list().is_none(), "as_list gives None for a table");
    assert!(!value.is_null());
}

#[test]
fn a_long_list_of_integer_rows_is_a_table() {
    let value = parsed(&int_rows(40));
    let table = value.as_table().expect("a table");
    assert_eq!((table.len(), table.width()), (40, 3));
    assert!(table.reals().is_none());
    let integers = table.integers().expect("integers");
    assert_eq!(&integers[..6], &[1, 2, 0, 2, 3, -1]);
    assert_eq!(&integers[117..], &[40, 41, -39]);
}

#[test]
fn the_row_threshold_is_exact() {
    assert_eq!(MIN_TABLE_ROWS, 16);
    assert!(matches!(parsed(&real_rows(15)), Value::List(ref items) if items.len() == 15));
    assert!(matches!(parsed(&real_rows(16)), Value::Table(_)));
    assert!(matches!(parsed(&int_rows(15)), Value::List(_)));
    assert!(matches!(parsed(&int_rows(16)), Value::Table(_)));
}

#[test]
fn every_row_width_makes_a_table() {
    for width in [1usize, 2, 3, 4, 9] {
        let list = rows(20, |i| {
            let items: Vec<String> = (0..width).map(|k| format!("{}.", i * 10 + k)).collect();
            format!("({})", items.join(","))
        });
        let value = parsed(&list);
        let table = value.as_table().unwrap_or_else(|| panic!("width {width}"));
        assert_eq!((table.len(), table.width()), (20, width));
        assert_eq!(table.reals().unwrap()[width], 10.0);
    }
}

/// Lists of 20 rows that are not tabular.
fn not_tabular() -> Vec<(&'static str, String)> {
    let odd = |at: usize, special: &'static str| {
        rows(20, move |i| {
            if i == at {
                special.to_string()
            } else {
                format!("({i}.,2.,3.)")
            }
        })
    };
    vec![
        ("an integer among reals, first row", odd(0, "(1,2.,3.)")),
        ("an integer among reals, last row", odd(19, "(1.,2.,3)")),
        ("a row of integers among reals", odd(7, "(1,2,3)")),
        ("a shorter row", odd(12, "(1.,2.)")),
        ("a longer row", odd(12, "(1.,2.,3.,4.)")),
        ("a shorter last row", odd(19, "(1.,2.)")),
        ("a longer last row", odd(19, "(1.,2.,3.,4.)")),
        ("an empty row", odd(5, "()")),
        ("a null", odd(5, "(1.,$,3.)")),
        ("a derived value", odd(19, "(1.,2.,*)")),
        ("a reference", odd(19, "(1.,2.,#1)")),
        ("a string", odd(19, "(1.,2.,'x')")),
        ("a typed number", odd(19, "(1.,2.,IFCREAL(3.))")),
        ("a nested list", odd(19, "(1.,2.,(3.))")),
        ("a number instead of a row", odd(19, "4.")),
        ("only empty rows", rows(20, |_| "()".to_string())),
        ("numbers, not rows", rows(40, |i| format!("{i}."))),
        ("an integer beyond i32", {
            rows(20, |i| {
                if i == 9 {
                    "(1,2,2147483648)".to_string()
                } else {
                    format!("({i},2,3)")
                }
            })
        }),
        ("an integer below i32", {
            rows(20, |i| {
                if i == 9 {
                    "(1,2,-2147483649)".to_string()
                } else {
                    format!("({i},2,3)")
                }
            })
        }),
    ]
}

#[test]
fn lists_that_are_not_tabular_stay_lists() {
    for (what, text) in not_tabular() {
        let value = parsed(&text);
        let items = value
            .as_list()
            .unwrap_or_else(|| panic!("{what}: a list expected"));
        assert_eq!(items.len(), text_len(&text), "{what}");
        assert!(!has_table(&value), "{what}");
        // The text comes back exactly, whatever the representation.
        assert_eq!(reparsed_text(&text), text, "{what}");
    }
}

/// Number of top-level items of a list text without strings that hold commas.
fn text_len(text: &str) -> usize {
    let mut depth = 0;
    let mut n = 1;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 1 => n += 1,
            _ => {}
        }
    }
    n
}

/// The first argument of #1 as written by the writer.
fn reparsed_text(list: &str) -> String {
    let out = StepFile::parse(file_with(list).as_bytes())
        .expect("parses")
        .to_step_string();
    let line = out.lines().find(|l| l.starts_with("#1=")).expect("#1 line");
    line.strip_prefix("#1=IFCX(")
        .and_then(|l| l.strip_suffix(");"))
        .expect("instance text")
        .to_string()
}

#[test]
fn the_limits_of_i32_are_inside_a_table() {
    let text = rows(16, |i| {
        if i == 3 {
            "(-2147483648,2147483647)".to_string()
        } else {
            "(1,2)".to_string()
        }
    });
    let value = parsed(&text);
    let integers = value.as_table().expect("a table").integers().unwrap();
    assert_eq!(&integers[6..8], &[i32::MIN, i32::MAX]);
    assert_eq!(reparsed_text(&text), text);
}

#[test]
fn an_integer_beyond_i64_counts_as_a_real() {
    // The parser reads 9223372036854775808 as a Real, so a row of it and a real is tabular.
    let text = rows(16, |_| "(9223372036854775808,1.)".to_string());
    let value = parsed(&text);
    let reals = value.as_table().expect("a table").reals().unwrap();
    assert_eq!(&reals[..2], &[9223372036854775808.0, 1.0]);
}

#[test]
fn whitespace_and_comments_inside_a_table_do_not_matter() {
    let plain = int_rows(18);
    // Parentheses first: the text put in for a comma holds some of its own.
    let mut spaced = plain
        .replace('(', "( /*(*/")
        .replace(',', " ,/* c,),( */\r\n\t");
    spaced.insert_str(0, "/* before */ ");
    let value = parsed(&spaced);
    assert!(matches!(value, Value::Table(_)));
    assert_eq!(value, parsed(&plain));
    assert_eq!(reparsed_text(&spaced), plain);
}

#[test]
fn a_table_equals_the_list_of_its_rows() {
    for text in [real_rows(33), int_rows(33)] {
        let table = parsed(&text);
        let list = expanded(&table);
        assert!(matches!(table, Value::Table(_)) && matches!(list, Value::List(_)));
        assert_eq!(table, list);
        assert_eq!(list, table);
        assert_eq!(table, table.clone());
        // One different number, one row less, one row more, and another width are different.
        let Value::List(items) = &list else {
            unreachable!()
        };
        let mut changed = items.clone();
        changed[32] = Value::List(vec![Value::Real(9.0), Value::Real(9.0), Value::Real(9.0)]);
        assert_ne!(table, Value::List(changed));
        assert_ne!(table, Value::List(items[..32].to_vec()));
        let mut more = items.clone();
        more.push(items[0].clone());
        assert_ne!(Value::List(more), table);
        let mut wide = items.clone();
        wide[0] = Value::List(vec![Value::Real(0.5)]);
        assert_ne!(Value::List(wide), table);
        assert_ne!(table, Value::Null);
    }
    // The kind counts, as it does for lists: 1 is not 1.
    assert_ne!(
        parsed(&rows(16, |_| "(1,2)".into())),
        parsed(&rows(16, |_| "(1.,2.)".into()))
    );
    // Two tables with the same numbers and another width are different.
    assert_ne!(
        parsed(&rows(16, |_| "(1.,1.)".into())),
        parsed(&rows(32, |_| "(1.)".into()))
    );
}

#[test]
fn a_table_is_written_as_the_list_of_its_rows() {
    let text = rows(17, |i| match i % 4 {
        0 => "(0.,-0.,1.E-5)".to_string(),
        1 => "(123456789.,-2.5,1.5E-7)".to_string(),
        2 => "(1.E21,0.1,-1.E300)".to_string(),
        _ => "(1.7976931348623157E308,5.E-324,3.)".to_string(),
    });
    assert!(matches!(parsed(&text), Value::Table(_)));
    assert_eq!(reparsed_text(&text), text);
    let ints = int_rows(50);
    assert_eq!(reparsed_text(&ints), ints);

    let source = file_with(&text);
    let file = StepFile::parse(source.as_bytes()).unwrap();
    let mut as_list = file.clone();
    let list = expanded(file.get(1).unwrap().arg(0).unwrap());
    as_list.replace(Entity::new(1, "IFCX", vec![list]));
    assert_eq!(as_list.to_step_string(), file.to_step_string());
    assert_eq!(as_list, file);
    let again = StepFile::parse(file.to_step_string().as_bytes()).unwrap();
    assert_eq!(again, file);
}

#[test]
fn nested_lists_are_judged_one_by_one() {
    let inner_a = real_rows(16);
    let inner_b = real_rows(4);
    let value = parsed(&format!("({inner_a},{inner_b},'x')"));
    let items = value.as_list().expect("the outer list is no table");
    assert!(matches!(items[0], Value::Table(_)));
    assert!(matches!(items[1], Value::List(_)));
    assert_eq!(items[2], Value::String("x".into()));
}

#[test]
fn tables_inside_typed_values_and_complex_instances() {
    let value = parsed(&format!("IFCTHING({})", int_rows(16)));
    let Value::Typed(name, inner) = &value else {
        panic!("typed expected")
    };
    assert_eq!(name, "IFCTHING");
    assert!(matches!(**inner, Value::Table(_)));
    assert!(value.as_table().is_none(), "as_table does not look through");

    let text = format!(
        "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;#1=(A({})B({},#2));#2=C(#1);ENDSEC;END-ISO-10303-21;",
        real_rows(16),
        int_rows(16)
    );
    let file = StepFile::parse(text.as_bytes()).unwrap();
    let entity = file.get(1).unwrap();
    assert!(matches!(entity.args[0], Value::Table(_)));
    assert!(matches!(entity.extra_parts[0].1[0], Value::Table(_)));
    assert_eq!(entity.refs(), vec![2]);
    assert_eq!(file.inverse_refs()[&2], vec![1]);
    assert!(entity.list_at(0).is_none());
}

#[test]
fn from_rows_accepts_exactly_the_tabular_lists() {
    let row = |items: Vec<Value>| Value::List(items);
    let one = vec![row(vec![Value::Real(1.5), Value::Real(-0.0)])];
    let table = NumberTable::from_rows(&one).expect("one row is enough");
    assert_eq!((table.len(), table.width()), (1, 2));
    assert_eq!(table.to_rows(), one);
    assert_eq!(Value::Table(Box::new(table)), Value::List(one));

    let ints = vec![row(vec![Value::Integer(7)]), row(vec![Value::Integer(-7)])];
    let table = NumberTable::from_rows(&ints).unwrap();
    assert_eq!(table.integers(), Some(&[7, -7][..]));
    assert_eq!(table.to_rows(), ints);

    assert!(NumberTable::from_rows(&[]).is_none());
    assert!(NumberTable::from_rows(&[row(vec![])]).is_none());
    assert!(NumberTable::from_rows(&[Value::Real(1.0)]).is_none());
    assert!(
        NumberTable::from_rows(&[row(vec![Value::Real(1.0)]), row(vec![Value::Integer(1)])])
            .is_none()
    );
    assert!(NumberTable::from_rows(&[
        row(vec![Value::Real(1.0)]),
        row(vec![Value::Real(1.0), Value::Real(2.0)])
    ])
    .is_none());
    assert!(
        NumberTable::from_rows(&[row(vec![Value::Integer(i64::from(i32::MAX) + 1)])]).is_none()
    );
    assert!(NumberTable::from_rows(&[row(vec![Value::Typed(
        "IFCREAL".into(),
        Box::new(Value::Real(1.0))
    )])])
    .is_none());
    for (what, text) in not_tabular() {
        let value = parsed(&text);
        assert!(
            NumberTable::from_rows(value.as_list().unwrap()).is_none(),
            "{what}"
        );
    }
}

#[test]
fn edited_values_are_kept_as_given() {
    let mut file = StepFile::parse(file_with(&real_rows(20)).as_bytes()).unwrap();
    let list = expanded(file.get(1).unwrap().arg(0).unwrap());
    let id = file.add("IFCY", vec![list.clone()]);
    assert!(matches!(file.get(id).unwrap().args[0], Value::List(_)));
    file.get_mut(1).unwrap().args[0] = list;
    assert!(matches!(file.get(1).unwrap().args[0], Value::List(_)));
    let table = NumberTable::from_rows(&[Value::List(vec![Value::Real(1.0)])]).unwrap();
    let id = file.add("IFCZ", vec![Value::Table(Box::new(table))]);
    assert!(matches!(file.get(id).unwrap().args[0], Value::Table(_)));
    assert!(file.to_step_string().contains("=IFCZ(((1.)));"));
}

#[test]
fn a_malformed_table_gives_the_error_of_the_list() {
    let faults = [
        "(1.,2.,3.",      // the row never ends
        "(1.,2.,3.)(",    // missing comma between rows
        "(1.,2.;3.)",     // unexpected token inside a row
        "(1.,2.,?)",      // unexpected character
        "(1.,2.,-)",      // invalid number
        "(1.,2.,.T)",     // invalid enumeration
        "(1.,2.,'x)",     // unterminated string
        "(1.,2.,#)",      // invalid id
        "(1.,2.,#0)",     // id 0
        "(1.,,2.)",       // empty item
        "(1.,2.,)",       // trailing comma
        "(1. 2.,3.)",     // missing comma between numbers
        "(1.,2.,3.)/*",   // unterminated comment
        "(1.,2.,NAME)",   // typed value without parentheses
        "(1.,2.,N(1,2))", // typed value with two arguments
        ")",              // a stray parenthesis
    ];
    let list = |n: usize, at: usize, fault: &str| {
        rows(n, |i| {
            if i == at {
                fault.to_string()
            } else {
                "(1.,2.,3.)".to_string()
            }
        })
    };
    for fault in faults {
        // A short list never becomes a table; in the long one the reader is inside a table when it
        // meets the fault. First a fault in the middle, then one in the last row.
        for ((short_rows, short_at), (long_rows, long_at)) in
            [((5, 2), (40, 17)), ((3, 2), (40, 39))]
        {
            let short = StepFile::parse(file_with(&list(short_rows, short_at, fault)).as_bytes());
            let long = StepFile::parse(file_with(&list(long_rows, long_at, fault)).as_bytes());
            let (short, long) = (
                short.expect_err("a fault in a short list"),
                long.expect_err("a fault in a long list"),
            );
            assert_eq!(
                long.to_string(),
                short.to_string(),
                "fault {fault:?} in row {long_at}"
            );
        }
    }
}

#[test]
fn the_error_line_is_the_line_of_the_instance() {
    let mut list = real_rows(30).replace("),(", "),\n(");
    list.truncate(list.len() - 2);
    list.push_str(",?))");
    match StepFile::parse(file_with(&list).as_bytes()).expect_err("a stray '?'") {
        StepError::Parse { line, .. } => assert_eq!(line, 6),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_nesting_limit_is_unchanged() {
    // Find the deepest list of 3 rows that parses, then check a table at the same depth.
    let nest =
        |depth: usize, inner: &str| format!("{}{}{}", "(".repeat(depth), inner, ")".repeat(depth));
    let parses = |text: &str| StepFile::parse(file_with(text).as_bytes()).is_ok();
    let small = real_rows(3);
    let large = real_rows(40);
    let mut deepest = 0;
    for depth in 0..2000 {
        if parses(&nest(depth, &small)) {
            deepest = depth;
        } else {
            break;
        }
    }
    assert!(deepest > 10, "nesting of {deepest}");
    for depth in [deepest - 1, deepest, deepest + 1, deepest + 2] {
        assert_eq!(
            parses(&nest(depth, &large)),
            parses(&nest(depth, &small)),
            "depth {depth}"
        );
    }
}

#[test]
fn a_value_stays_small() {
    assert!(std::mem::size_of::<Value>() <= 32);
}
