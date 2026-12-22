#!/usr/bin/env python3
"""Writes crates/plumb-ifc/src/schema.rs: every product type of IFC2X3, IFC4 and IFC4X3.

    python3 tools/ifc_products.py && cargo fmt

Run it with a Python that has IfcOpenShell (pip install ifcopenshell), whose schemas it reads. A type
is derived from what IFC4 and IFC4X3 say; IFC2X3 only counts for the types that they dropped.
"""
import os

import ifcopenshell

VERSIONS = ("IFC4", "IFC4X3_ADD2", "IFC2X3")
TARGET = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "plumb-ifc", "src", "schema.rs")

parents = {}
for version in VERSIONS:
    newer = set(parents) if version == "IFC2X3" else set()
    for declaration in ifcopenshell.ifcopenshell_wrapper.schema_by_name(version).declarations():
        entity = declaration.as_entity()
        line = []
        while entity is not None:
            line.append(entity.name())
            entity = entity.supertype()
        if "IfcProduct" in line[1:] and line[0] not in newer:
            parents.setdefault(line[0], set()).add(line[1])
# IFC4X3 gave IfcBuildingElement a new name. Both names stand for the same elements.
parents["IfcBuiltElement"].add("IfcBuildingElement")

rows = "".join(f'    ("{name}", &[{", ".join(repr(p) for p in sorted(ps))}]),\n'.replace("'", '"')
               for name, ps in sorted(parents.items()))
with open(TARGET, "w", encoding="utf-8") as out:
    out.write(f"""//! The product types of {", ".join(VERSIONS[:-1])} and {VERSIONS[-1]}. Made by tools/ifc_products.py: do not edit.

/// Every type derived from IfcProduct, with the types that it is derived from directly: two when
/// IFC4 and IFC4X3 differ, or when a type got a new name.
pub(crate) const PRODUCTS: &[(&str, &[&str])] = &[
{rows}];
""")
print(f"{len(parents)} types")
