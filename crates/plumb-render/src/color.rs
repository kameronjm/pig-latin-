//! Display colours for IFC type names.

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64-bit hash of `bytes`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV_OFFSET_BASIS, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(FNV_PRIME)
    })
}

/// Display colour for a canonical IFC type name (case-sensitive).
///
/// Names in the fixed table get their table colour. Any other name gets a
/// colour from the FNV-1a hash of its bytes, with each channel in `80..=200`.
pub fn color_for_type(ifc_type: &str) -> [u8; 3] {
    let fixed = match ifc_type {
        "IfcWall" | "IfcWallStandardCase" => Some([200, 200, 200]),
        "IfcSlab" => Some([170, 170, 170]),
        "IfcColumn" => Some([210, 180, 140]),
        "IfcBeam" => Some([205, 170, 125]),
        "IfcDoor" => Some([139, 90, 43]),
        "IfcWindow" => Some([135, 206, 235]),
        "IfcRoof" => Some([160, 82, 45]),
        "IfcStair" | "IfcStairFlight" => Some([190, 190, 160]),
        "IfcRailing" => Some([120, 120, 120]),
        "IfcDuctSegment" | "IfcDuctFitting" => Some([255, 165, 0]),
        "IfcPipeSegment" | "IfcPipeFitting" => Some([60, 179, 113]),
        "IfcCableCarrierSegment" => Some([218, 112, 214]),
        "IfcFurnishingElement" | "IfcFurniture" => Some([222, 184, 135]),
        "IfcSpace" => Some([173, 216, 230]),
        "IfcBuildingElementProxy" => Some([147, 112, 219]),
        "IfcCovering" => Some([220, 220, 200]),
        "IfcPlate" => Some([176, 196, 222]),
        "IfcMember" => Some([205, 133, 63]),
        _ => None,
    };
    if let Some(c) = fixed {
        return c;
    }
    let h = fnv1a(ifc_type.as_bytes());
    [
        (80 + h % 121) as u8,
        (80 + (h >> 8) % 121) as u8,
        (80 + (h >> 16) % 121) as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_table_entries() {
        assert_eq!(color_for_type("IfcWall"), [200, 200, 200]);
        assert_eq!(color_for_type("IfcWallStandardCase"), [200, 200, 200]);
        assert_eq!(color_for_type("IfcSlab"), [170, 170, 170]);
        assert_eq!(color_for_type("IfcColumn"), [210, 180, 140]);
        assert_eq!(color_for_type("IfcBeam"), [205, 170, 125]);
        assert_eq!(color_for_type("IfcDoor"), [139, 90, 43]);
        assert_eq!(color_for_type("IfcWindow"), [135, 206, 235]);
        assert_eq!(color_for_type("IfcRoof"), [160, 82, 45]);
        assert_eq!(color_for_type("IfcStair"), [190, 190, 160]);
        assert_eq!(color_for_type("IfcStairFlight"), [190, 190, 160]);
        assert_eq!(color_for_type("IfcRailing"), [120, 120, 120]);
        assert_eq!(color_for_type("IfcDuctSegment"), [255, 165, 0]);
        assert_eq!(color_for_type("IfcDuctFitting"), [255, 165, 0]);
        assert_eq!(color_for_type("IfcPipeSegment"), [60, 179, 113]);
        assert_eq!(color_for_type("IfcPipeFitting"), [60, 179, 113]);
        assert_eq!(color_for_type("IfcCableCarrierSegment"), [218, 112, 214]);
        assert_eq!(color_for_type("IfcFurnishingElement"), [222, 184, 135]);
        assert_eq!(color_for_type("IfcFurniture"), [222, 184, 135]);
        assert_eq!(color_for_type("IfcSpace"), [173, 216, 230]);
        assert_eq!(color_for_type("IfcBuildingElementProxy"), [147, 112, 219]);
        assert_eq!(color_for_type("IfcCovering"), [220, 220, 200]);
        assert_eq!(color_for_type("IfcPlate"), [176, 196, 222]);
        assert_eq!(color_for_type("IfcMember"), [205, 133, 63]);
    }

    #[test]
    fn fnv1a_known_values() {
        // Empty input is the offset basis.
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        // Published FNV-1a 64 test vector for "a".
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        // One step by hand: (basis ^ 0x61) * prime.
        let expected = (0xcbf2_9ce4_8422_2325u64 ^ 0x61).wrapping_mul(0x0000_0100_0000_01b3);
        assert_eq!(fnv1a(b"a"), expected);
    }

    #[test]
    fn fallback_uses_fnv_channels() {
        let name = "IfcThingUnknown";
        let h = fnv1a(name.as_bytes());
        let expected = [
            (80 + h % 121) as u8,
            (80 + (h >> 8) % 121) as u8,
            (80 + (h >> 16) % 121) as u8,
        ];
        assert_eq!(color_for_type(name), expected);
    }

    #[test]
    fn fallback_channels_in_range() {
        for name in ["", "IfcX", "IfcWall2", "ifcwall", "IfcWall ", "Zebra", "💥"] {
            let c = color_for_type(name);
            for v in c {
                assert!((80..=200).contains(&v), "{name}: {c:?}");
            }
        }
    }

    #[test]
    fn fixed_names_are_case_sensitive() {
        // Lower-case or padded names are not table entries, so they hash.
        let lower = color_for_type("ifcwall");
        assert_eq!(lower, {
            let h = fnv1a(b"ifcwall");
            [
                (80 + h % 121) as u8,
                (80 + (h >> 8) % 121) as u8,
                (80 + (h >> 16) % 121) as u8,
            ]
        });
        assert_ne!(color_for_type("IfcWall "), [200, 200, 200]);
    }

    #[test]
    fn fallback_is_deterministic() {
        assert_eq!(color_for_type("IfcFoo"), color_for_type("IfcFoo"));
    }
}
