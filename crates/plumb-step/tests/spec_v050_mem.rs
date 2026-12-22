//! Acceptance test for the memory rule of v0.5.0 number tables (docs/ARCHITECTURE.md, "Number
//! tables"): what `parse` keeps, and the most it holds while it reads. One test per file, because
//! the counters cover the whole process.

use plumb_step::{StepFile, Value};
use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    let now = NOW.fetch_add(by, Relaxed) + by;
    PEAK.fetch_max(now, Relaxed);
}

// SAFETY: every call is passed on to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        grew(layout.size());
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        System.dealloc(ptr, layout);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // A growing block may exist twice while it moves.
        grew(new_size);
        NOW.fetch_sub(layout.size(), Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// A face set with `points` coordinate rows and `triangles` index rows.
fn model(points: usize, triangles: usize) -> String {
    let mut s = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    s.push_str("#1=IFCCARTESIANPOINTLIST3D((");
    for i in 0..points {
        let comma = if i == 0 { "" } else { "," };
        let _ = write!(s, "{comma}({i}.125,-{}.5,0.25)", i % 977);
    }
    s.push_str("));\n#2=IFCTRIANGULATEDFACESET(#1,$,.T.,(");
    for i in 0..triangles {
        let comma = if i == 0 { "" } else { "," };
        let a = i % (points - 2);
        let _ = write!(s, "{comma}({},{},{})", a + 1, a + 2, a + 3);
    }
    s.push_str("),$);\nENDSEC;\nEND-ISO-10303-21;\n");
    s
}

#[test]
fn a_parsed_table_costs_8_bytes_per_real_and_4_per_integer() {
    let (points, triangles) = (200_000, 400_000);
    let text = model(points, triangles);
    let numbers = points * 3 * 8 + triangles * 3 * 4;

    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let file = StepFile::parse(text.as_bytes()).expect("the model parses");
    let kept = NOW.load(Relaxed) - before;
    let peak = PEAK.load(Relaxed) - before;

    let coordinates = file.get(1).unwrap().arg(0).unwrap();
    let triangles_value = file.get(2).unwrap().arg(3).unwrap();
    assert!(matches!(coordinates, Value::Table(_)));
    assert!(matches!(triangles_value, Value::Table(_)));

    // 64 KB covers the header, the two entities and the index.
    assert!(
        kept <= numbers + 64 * 1024,
        "kept {kept} bytes for {numbers} bytes of numbers"
    );
    // Reading the larger table may hold it twice (a growing array moves), plus the other table.
    // An allocator that doubles may briefly hold three quarters more.
    assert!(
        peak <= numbers * 5 / 2 + 64 * 1024,
        "peak {peak} bytes for {numbers} bytes of numbers"
    );
}
