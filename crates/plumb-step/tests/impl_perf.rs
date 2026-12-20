//! Parse throughput check. Ignored by default; run with
//! `cargo test --release -p plumb-step --test impl_perf -- --ignored --nocapture`.

use plumb_step::StepFile;
use std::time::Instant;

const TARGET_BYTES: usize = 52 * 1024 * 1024;

/// Builds a realistic synthetic IFC body of at least `TARGET_BYTES` bytes and returns
/// the text together with the number of data instances it contains.
fn synthetic_ifc() -> (Vec<u8>, usize) {
    let mut out = String::with_capacity(TARGET_BYTES + 4096);
    out.push_str(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [CoordinationView]'),'2;1');\n",
    );
    out.push_str(
        "FILE_NAME('synthetic.ifc','2026-01-01T00:00:00',('Author'),('Org'),'plumb','1','');\n",
    );
    out.push_str("FILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    let mut id: u64 = 0;
    let mut count = 0usize;
    while out.len() < TARGET_BYTES {
        id += 1;
        let kind = id % 6;
        let line = match kind {
            0 => format!("#{id}=IFCCARTESIANPOINT((1.5,2.,3.E-2));\n"),
            1 => format!(
                "#{id}=IFCWALL('2O2Fr$t4X7Zf8NOew3FLOH',#2,'W\\X2\\00F6\\X0\\ll',$,$,#10,#20,'tag');\n"
            ),
            2 => format!("#{id}=IFCPOLYLOOP((#1,#2,#3,#4,#5,#6));\n"),
            3 => format!("#{id}=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('2HR'),$);\n"),
            4 => format!("#{id}=(IFCPROPERTYSET('x',$,$,$)IFCRELDEFINESBYPROPERTIES(#6,#5));\n"),
            _ => format!("#{id}=IFCLENGTHMEASURE(-0.001250E+3,.T.,*,$,\"0FF\",{id});\n"),
        };
        out.push_str(&line);
        count += 1;
    }
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    (out.into_bytes(), count)
}

#[test]
#[ignore = "performance measurement; run in release with --ignored --nocapture"]
fn parse_throughput_at_least_50_mb_per_s() {
    let (bytes, count) = synthetic_ifc();
    let mb = bytes.len() as f64 / (1024.0 * 1024.0);
    let start = Instant::now();
    let file = StepFile::parse(&bytes).expect("synthetic file parses");
    let elapsed = start.elapsed().as_secs_f64();
    let mbps = mb / elapsed;
    println!(
        "plumb-step parse: {:.1} MB, {} instances, {:.3} s, {:.1} MB/s",
        mb, count, elapsed, mbps
    );
    assert_eq!(file.len(), count);
    assert_eq!(file.get(1).unwrap().type_name, "IFCWALL");
    assert_eq!(file.get(1).unwrap().str_at(2), Some("W\u{f6}ll"));
    assert_eq!(file.get(6).unwrap().type_name, "IFCCARTESIANPOINT");
    if !cfg!(debug_assertions) {
        assert!(
            mbps >= 50.0,
            "parse throughput {mbps:.1} MB/s is below the 50 MB/s target"
        );
    }
}
