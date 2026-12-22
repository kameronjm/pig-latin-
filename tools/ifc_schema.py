#!/usr/bin/env python3
"""Writes crates/plumb-ifc/src/schema.rs: what plumb knows of the types of IFC2X3, IFC4 and IFC4X3.

    python3 tools/ifc_schema.py && cargo fmt

Run it with a Python that has IfcOpenShell (pip install ifcopenshell), whose schemas it reads. A type
is derived from what IFC4 and IFC4X3 say. IFC2X3 counts for the types that they dropped; where it
derives another type from something else than they do, that is in a table of its own.
"""
import os

import ifcopenshell

VERSIONS = ("IFC4", "IFC4X3_ADD2", "IFC2X3")
TARGET = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "plumb-ifc", "src", "schema.rs")


def is_text(attribute):
    """Whether an attribute holds a text, by its own type or by the one that this is defined as."""
    declared = attribute.type_of_attribute()
    while declared.as_named_type() is not None:
        declaration = declared.as_named_type().declared_type().as_type_declaration()
        if declaration is None:
            return False
        declared = declaration.declared_type()
    simple = declared.as_simple_type()
    return simple is not None and simple.declared_type() == "string"


parents, old_parents, text_first = {}, {}, set()
for version in VERSIONS:
    newer = set(parents) if version == "IFC2X3" else set()
    for declaration in ifcopenshell.ifcopenshell_wrapper.schema_by_name(version).declarations():
        entity = declaration.as_entity()
        if entity is None:
            continue
        attributes = entity.all_attributes()
        line = []
        while entity is not None:
            line.append(entity.name())
            entity = entity.supertype()
        if "IfcProduct" in line[1:]:
            if line[0] not in newer:
                parents.setdefault(line[0], set()).add(line[1])
            elif line[1] not in parents[line[0]]:
                old_parents[line[0]] = {line[1]}
        if "IfcRoot" not in line and attributes and is_text(attributes[0]):
            text_first.add(line[0])
# IFC4X3 gave IfcBuildingElement a new name. Both names stand for the same elements.
parents["IfcBuiltElement"].add("IfcBuildingElement")


def row(name, more):
    listed = ", ".join('"' + m + '"' for m in sorted(more))
    return f'    ("{name}", &[{listed}]),\n'


products = "".join(row(name, more) for name, more in sorted(parents.items()))
old = "".join(row(name, more) for name, more in sorted(old_parents.items()))
texts = "".join(f'    "{name}",\n' for name in sorted(name.upper() for name in text_first))
with open(TARGET, "w", encoding="utf-8") as out:
    out.write(f"""//! Types of {", ".join(VERSIONS[:-1])} and {VERSIONS[-1]}. Made by tools/ifc_schema.py: do not edit.

/// Every type derived from IfcProduct, with the types that it is derived from directly: two when
/// IFC4 and IFC4X3 differ, or when a type got a new name.
pub(crate) const PRODUCTS: &[(&str, &[&str])] = &[
{products}];

/// The types that IFC2X3 derives from another type than PRODUCTS says.
pub(crate) const OLD_PARENTS: &[(&str, &[&str])] = &[
{old}];

/// The types whose first argument is a text that is no GlobalId, such as the name of a style.
/// Upper case, sorted.
pub(crate) const TEXT_FIRST: &[&str] = &[
{texts}];
""")
print(f"{len(parents)} products, {len(text_first)} types that start with a text")
