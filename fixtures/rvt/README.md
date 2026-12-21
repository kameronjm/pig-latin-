# Revit test fixtures

- `synthetic-2024.rvt` is a synthetic Revit-format file. It is an OLE compound file with the streams rvt-rs expects and hand-built contents, and it holds no building. The `gen-fixture plumb-synthetic` tool of rvt-rs 0.29.0 (Apache-2.0) wrote it. It does not come from Autodesk or Revit.
  sha256 `09283a306dac05e248ca56206b5926a5a3accb85b93010ebc81315c8748676c5`.
- `synthetic-2024.ifc` is what `SOURCE_DATE_EPOCH=0 rvt-ifc synthetic-2024.rvt -o synthetic-2024.ifc` (rvt-rs 0.29.0, no other options) writes for it. It is the expected output of `plumb_rvt::import_bytes`.
  sha256 `e87ffb3353d50cb8e2cf76e58b599795ff7655797d45d3398807a682892b3963`.

- `synthetic-2024-cut16448.ifc` (v0.4.1) is what `SOURCE_DATE_EPOCH=0 rvt-ifc` writes for the first 16448 bytes of `synthetic-2024.rvt`, a cut inside its BasicFileInfo stream. It is the expected STEP output of `plumb_rvt::import_bytes` for those bytes, which import with `partial == true` and no version or build.
  sha256 `850c95dad632111f54ebb8cb0c9f8d1e0eb1ce4508830e5183635c39c8dd28e6`.

Expected facts: BasicFileInfo version 2024, build `20230101_0000(x64)`. rvt-rs reports no notes and no partial read. The IFC is IFC4, with 24 entities, 2 spatial entries (a site and a building), no storeys and no elements.

The project's real-world checks use public Autodesk sample projects that are not in this repository.
