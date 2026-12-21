//! Acceptance test for reading number tables without building lists (v0.5.0, docs/ARCHITECTURE.md,
//! plumb-geom). One test per file, because the counters cover the whole process.

use plumb_geom::{item_mesh, GeomOptions};
use plumb_step::StepFile;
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

#[test]
fn a_mesh_from_tables_needs_little_more_than_the_mesh() {
    // A 400 x 500 height field: 200,000 points and 398,202 triangles.
    let (w, h) = (400usize, 500usize);
    let mut s = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
    s.push_str("#1=IFCCARTESIANPOINTLIST3D((");
    for i in 0..w * h {
        let comma = if i == 0 { "" } else { "," };
        let _ = write!(s, "{comma}({}.,{}.,{}.5)", i % w, i / w, (i * 7) % 5);
    }
    s.push_str("));\n#2=IFCTRIANGULATEDFACESET(#1,$,.F.,(");
    let mut first = true;
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let a = y * w + x + 1;
            let comma = if first { "" } else { "," };
            first = false;
            let _ = write!(
                s,
                "{comma}({a},{},{}),({a},{},{})",
                a + 1,
                a + w + 1,
                a + w + 1,
                a + w
            );
        }
    }
    s.push_str("),$);\nENDSEC;\nEND-ISO-10303-21;\n");
    let file = StepFile::parse(s.as_bytes()).expect("the model parses");

    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let mesh = item_mesh(&file, 2, &GeomOptions::default()).expect("a mesh");
    let peak = PEAK.load(Relaxed) - before;

    assert_eq!(mesh.positions.len(), w * h);
    assert_eq!(mesh.triangles.len(), 2 * (w - 1) * (h - 1));
    let size = mesh.positions.len() * 24 + mesh.triangles.len() * 12;
    // Building the lists of the rows first would need more than 80 MB; the mesh is 9.6 MB.
    assert!(
        peak <= 3 * size + 64 * 1024,
        "peak {peak} bytes for a mesh of {size} bytes"
    );
}
