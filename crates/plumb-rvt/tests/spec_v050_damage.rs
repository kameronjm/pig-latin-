//! Acceptance tests for the damage check of contract v0.5.0 in plumb-rvt ("Damage check").
//! Files are built in memory: compound files whose streams are rows of gzip members, each
//! followed by its CRC-32 and length, a schema and a table of partitions as Revit writes them, and
//! at the end partitions with the markers around the members. No Revit file and no network.

use plumb_rvt::{import_bytes, RevitImport};

const FREE: u32 = 0xFFFF_FFFF;
const END: u32 = 0xFFFF_FFFE;

/// One gzip member as Revit writes it: a 10-byte gzip header, one stored DEFLATE block (BFINAL 1)
/// with the content, then the CRC-32 of the content and its length, 4 bytes each, little-endian.
/// The member is 23 bytes longer than its content: 10 + 5 + 8.
fn member(content: &[u8]) -> Vec<u8> {
    let n = u16::try_from(content.len()).expect("a stored block holds at most 65535 bytes");
    let mut out = vec![0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0, 0, 0xff, 0x01];
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&(!n).to_le_bytes());
    out.extend_from_slice(content);
    out.extend_from_slice(&crc32fast::hash(content).to_le_bytes());
    out.extend_from_slice(&u32::from(n).to_le_bytes());
    out
}

/// The sound case: members of 3000, 200, 300, 400 and 500 bytes of content, all whole. Each is 23
/// bytes longer than its content: 3023 + 223 + 323 + 423 + 523 = 4515 bytes.
fn sound_parts() -> Vec<Vec<u8>> {
    [
        (b'z', 3000),
        (b'a', 200),
        (b'b', 300),
        (b'c', 400),
        (b'd', 500),
    ]
    .iter()
    .map(|&(byte, n)| member(&vec![byte; n]))
    .collect()
}

/// The damage note of the contract for a stream in which `lost` of its `size` bytes are lost.
fn note(stream: &str, lost: usize, size: usize) -> String {
    format!(
        "{stream} is damaged: {lost} of its {size} bytes cannot be read, so elements may be \
         missing or wrong"
    )
}

/// The BasicFileInfo of a file of this release (UTF-16LE), padded with zeros to 4096 bytes.
fn basic_file_info(release: u32) -> Vec<u8> {
    let text = format!("{release}  20230101_0000(x64)");
    padded(text.encode_utf16().flat_map(u16::to_le_bytes).collect())
}

/// `data` with zeros behind it up to 4096 bytes: a shorter stream needs a mini FAT.
fn padded(mut data: Vec<u8>) -> Vec<u8> {
    data.resize(data.len().max(4096), 0);
    data
}

/// The classes of the markers in a partition, in the order of the schema below. It numbers its
/// classes from 12 on.
const CLASSES: [&str; 5] = [
    "SegmentMarker",
    "SegmentCheckback",
    "ContentMarker",
    "ContentKey",
    "SignatureMarker",
];
const FRONT: u16 = 12;
const BEHIND: u16 = 13;
const PART: u16 = 14;
const KEY: u16 = 15;
const SIGNATURE: u16 = 16;

/// `Formats/Latest` with these classes: for each 0 in 16 bits, the length of its name in 16 bits,
/// the name, 0 for no base class in 16 bits, then in 32 bits a version, 0 fields and 0 ids.
fn schema(classes: &[&str]) -> Vec<u8> {
    let mut content = Vec::new();
    for class in classes {
        content.extend([0, class.len() as u16].map(u16::to_le_bytes).concat());
        content.extend(class.bytes());
        content.extend([0; 2]);
        content.extend([1_u32, 0, 0].map(u32::to_le_bytes).concat());
    }
    content.extend([0; 8]);
    padded(member(&content))
}

/// What `Global/DocumentIncrementTable` holds when partition n has `elements[n]` elements: a tag,
/// then twice the number of rows and the rows, and 8 zeros. A row has a number of versions, each a
/// cause and how many elements there were, then a name and 77 bytes.
fn table(elements: &[u32]) -> Vec<u8> {
    let mut rows = (elements.len() as u32).to_le_bytes().to_vec();
    for &elements in elements {
        rows.extend(
            [2_u32, u32::MAX, 7, 5, elements, 2]
                .map(u32::to_le_bytes)
                .concat(),
        );
        rows.extend([b'a', 0, b'b', 0]);
        rows.extend([7; 77]);
    }
    [vec![0x5c, 0x01], rows.clone(), rows, vec![0; 8]].concat()
}

enum Node {
    Stream(String, Vec<u8>),
    Storage(String, Vec<Node>),
}

struct Entry {
    name: String,
    kind: u8,
    data: Vec<u8>,
    kids: Vec<usize>,
}

fn entry(name: &str, kind: u8, data: Vec<u8>) -> Entry {
    Entry {
        name: name.into(),
        kind,
        data,
        kids: Vec::new(),
    }
}

/// Puts `node` and its children into `entries` and returns the directory number of `node`.
fn add(node: Node, entries: &mut Vec<Entry>) -> usize {
    let id = entries.len();
    match node {
        Node::Stream(name, data) => entries.push(entry(&name, 2, data)),
        Node::Storage(name, children) => {
            entries.push(entry(&name, 1, Vec::new()));
            let kids = children.into_iter().map(|c| add(c, entries)).collect();
            entries[id].kids = kids;
        }
    }
    id
}

/// Appends `count` sectors to the FAT as one chain and returns the first one's number.
fn chain(fat: &mut Vec<u32>, count: usize) -> u32 {
    let first = fat.len();
    for j in 0..count {
        fat.push(if j + 1 < count {
            (first + j + 1) as u32
        } else {
            END
        });
    }
    first as u32
}

/// A compound file (version 3, 512-byte sectors, one FAT sector) with `root` under the root
/// entry. With `orphan`, the directory has one more stream that nothing refers to: entry 3 here.
fn compound(root: Vec<Node>, orphan: bool) -> Vec<u8> {
    let mut entries = vec![entry("Root Entry", 5, Vec::new())];
    let kids = root
        .into_iter()
        .map(|node| add(node, &mut entries))
        .collect();
    entries[0].kids = kids;
    if orphan {
        entries.push(entry("Orphan", 2, Vec::new()));
    }
    // Sector 0 holds the FAT, the directory follows it, then each stream in a run of sectors.
    let dir_sectors = entries.len().div_ceil(4);
    let mut fat = vec![0xFFFF_FFFD];
    chain(&mut fat, dir_sectors);
    let mut starts = Vec::new();
    for e in &entries {
        assert!(!(1..4096).contains(&e.data.len()), "a mini stream");
        let sectors = e.data.len().div_ceil(512);
        starts.push(if sectors > 0 {
            chain(&mut fat, sectors)
        } else {
            END
        });
    }
    assert!(fat.len() <= 128, "one FAT sector holds 128 sectors");
    fat.resize(128, FREE);
    // Links are (left sibling, right sibling, child). The children of an entry, sorted as CFB
    // sorts names, form a chain of right siblings.
    let mut links = vec![(FREE, FREE, FREE); entries.len()];
    for (i, e) in entries.iter().enumerate() {
        let mut kids = e.kids.clone();
        kids.sort_by_key(|&k| (entries[k].name.len(), entries[k].name.to_ascii_uppercase()));
        links[i].2 = kids.first().map_or(FREE, |&k| k as u32);
        for pair in kids.windows(2) {
            links[pair[0]].1 = pair[1] as u32;
        }
    }
    let mut directory = Vec::new();
    for slot in 0..dir_sectors * 4 {
        let mut record = [0u8; 128];
        record[68..80].copy_from_slice(&[0xFF; 12]);
        if let Some(e) = entries.get(slot) {
            let name: Vec<u8> = e.name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            record[..name.len()].copy_from_slice(&name);
            record[64..66].copy_from_slice(&(name.len() as u16 + 2).to_le_bytes());
            record[66] = e.kind;
            record[67] = 1;
            let (left, right, child) = links[slot];
            record[68..72].copy_from_slice(&left.to_le_bytes());
            record[72..76].copy_from_slice(&right.to_le_bytes());
            record[76..80].copy_from_slice(&child.to_le_bytes());
            record[116..120].copy_from_slice(&starts[slot].to_le_bytes());
            record[120..128].copy_from_slice(&(e.data.len() as u64).to_le_bytes());
        }
        directory.extend_from_slice(&record);
    }
    let mut header = vec![0u8; 512];
    header[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    // Minor version 0x3E, major 3, little-endian, sector shift 9, mini sector shift 6.
    header[24..34].copy_from_slice(&[0x3E, 0, 3, 0, 0xFE, 0xFF, 9, 0, 6, 0]);
    header[44..52].copy_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0]); // one FAT sector, directory at 1
    header[56..60].copy_from_slice(&0x1000_u32.to_le_bytes());
    header[60..64].copy_from_slice(&END.to_le_bytes()); // no mini FAT
    header[68..72].copy_from_slice(&END.to_le_bytes()); // no DIFAT sector
    for word in header[80..512].chunks_mut(4) {
        word.copy_from_slice(&FREE.to_le_bytes());
    }
    let mut body: Vec<u8> = fat.iter().flat_map(|&s| s.to_le_bytes()).collect();
    body.extend_from_slice(&directory);
    for e in &entries {
        body.extend_from_slice(&e.data);
        body.resize(body.len().next_multiple_of(512), 0);
    }
    [header, body].concat()
}

/// The streams of a sound file of Revit 2024 without partitions, by their paths.
fn streams() -> Vec<(String, Vec<u8>)> {
    let other = || padded(member(b"another stream"));
    let table = padded(member(&table(&[0, 0])));
    [
        ("BasicFileInfo", basic_file_info(2024)),
        ("Formats/Latest", schema(&CLASSES)),
        ("Global/ContentDocuments", other()),
        ("Global/DocumentIncrementTable", table),
        ("Global/ElemTable", other()),
        ("Global/History", other()),
        ("Global/Latest", other()),
        ("Global/PartitionTable", other()),
    ]
    .map(|(name, data)| (name.to_string(), data))
    .to_vec()
}

/// The file with these streams. Each path has at most one storage.
fn file(streams: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let mut root: Vec<Node> = Vec::new();
    for (path, data) in streams {
        let Some((storage, name)) = path.split_once('/') else {
            root.push(Node::Stream(path, data));
            continue;
        };
        let stream = Node::Stream(name.into(), data);
        let same = |node: &&mut Node| matches!(node, Node::Storage(name, _) if name == storage);
        match root.iter_mut().find(same) {
            Some(Node::Storage(_, children)) => children.push(stream),
            _ => root.push(Node::Storage(storage.into(), vec![stream])),
        }
    }
    compound(root, false)
}

/// The sound file with `data` in place of the stream `path`, or besides its other streams.
fn with(path: &str, data: Vec<u8>) -> Vec<(String, Vec<u8>)> {
    let mut streams = without(path);
    streams.push((path.into(), data));
    streams
}

/// The sound file without the stream `path`.
fn without(path: &str) -> Vec<(String, Vec<u8>)> {
    let mut streams = streams();
    streams.retain(|(name, _)| name != path);
    streams
}

/// The sound file with the streams `parts` under `Partitions`.
fn revit(parts: Vec<(&str, Vec<u8>)>) -> Vec<u8> {
    let mut streams = streams();
    let parts = parts.into_iter();
    streams.extend(parts.map(|(name, data)| (format!("Partitions/{name}"), data)));
    file(streams)
}

fn import_of(bytes: Vec<u8>) -> RevitImport {
    import_bytes(bytes).expect("the file imports")
}

fn damage_notes(import: &RevitImport) -> Vec<&str> {
    import
        .source
        .notes
        .iter()
        .map(String::as_str)
        .filter(|text| text.contains(" is damaged: "))
        .collect()
}

/// The notes that hold `text`, for a file that must be `partial` exactly when it has any.
fn notes_with(streams: Vec<(String, Vec<u8>)>, text: &str) -> Vec<String> {
    let RevitImport { source, .. } = import_of(file(streams));
    let mut notes = source.notes.clone();
    notes.retain(|note| note.contains(text));
    assert_eq!(source.partial, !notes.is_empty(), "{:?}", source.notes);
    notes
}

/// The notes on streams that the file has not.
fn missing(streams: Vec<(String, Vec<u8>)>) -> Vec<String> {
    notes_with(streams, " is missing ")
}

#[test]
fn a_sound_stream_gives_no_damage_note_and_is_not_partial() {
    let import = import_of(file(with("Global/Latest", sound_parts().concat())));
    assert!(
        damage_notes(&import).is_empty(),
        "{:?}",
        import.source.notes
    );
    assert!(!import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn one_changed_byte_in_a_member_loses_that_member() {
    // Member B is 15 bytes of header and block, 300 of content and 8 of trailer: 323 bytes.
    // Byte 22 of the stream's third member is its content byte 7.
    let mut parts = sound_parts();
    parts[2][22] ^= 0x01;
    let import = import_of(file(with("Global/Latest", parts.concat())));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 323, 4515)]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_changed_checksum_loses_its_member() {
    // The first byte of B's CRC-32 is 8 bytes before the end of B. The loss is B: 323 bytes.
    let mut parts = sound_parts();
    let crc = parts[2].len() - 8;
    parts[2][crc] ^= 0x01;
    let import = import_of(file(with("Global/Latest", parts.concat())));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 323, 4515)]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_changed_length_loses_its_member() {
    // The low byte of B's length is 4 bytes before the end of B: 300 becomes 301. B is lost.
    let mut parts = sound_parts();
    let length = parts[2].len() - 4;
    parts[2][length] ^= 0x01;
    let import = import_of(file(with("Global/Latest", parts.concat())));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 323, 4515)]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_member_cut_off_at_the_end_loses_everything_after_the_last_whole_one() {
    // Member 0 (123 bytes) is whole. Zeros run to byte 4,036, where member 1 is cut off after 60
    // bytes at the end of the 4,096-byte stream. Everything after member 0 is lost: 3,973 bytes.
    let mut stream = member(&[b'q'; 100]);
    stream.resize(4036, 0);
    stream.extend_from_slice(&member(&[b'r'; 100])[..60]);
    let import = import_of(file(with("Global/Latest", stream)));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 3973, 4096)]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn two_damaged_members_are_counted_together_and_a_whole_one_between_is_not() {
    // B (323 bytes) and D (523 bytes) are damaged. C (423 bytes) between them is whole and is not
    // counted: 323 + 523 = 846 of the 4515 bytes.
    let mut parts = sound_parts();
    parts[2][22] ^= 0x01;
    parts[4][22] ^= 0x01;
    let import = import_of(file(with("Global/Latest", parts.concat())));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 846, 4515)]
    );
}

#[test]
fn a_gzip_magic_inside_a_whole_member_is_not_a_member_of_its_own() {
    // The content of the last member D starts with the gzip magic 1F 8B 08: those bytes start
    // nothing. Were they taken for a member that is not whole, the 10 zero bytes after D would
    // be lost too.
    let mut content = vec![b'd'; 500];
    content[..3].copy_from_slice(&[0x1f, 0x8b, 0x08]);
    let mut parts = sound_parts();
    parts[4] = member(&content);
    parts.push(vec![0; 10]);
    let import = import_of(file(with("Global/Latest", parts.concat())));
    assert!(
        damage_notes(&import).is_empty(),
        "{:?}",
        import.source.notes
    );
    assert!(!import.source.partial, "{:?}", import.source.notes);
}

/// Four members of 1000 bytes of content and one of 100, none with a CRC-32 or a length: each is
/// its 15 bytes of header and block and its content, so 4 x 1015 + 115 = 4175 bytes.
fn bare_stream() -> Vec<u8> {
    let bare = |n: usize| member(&vec![b'x'; n])[..n + 15].to_vec();
    let mut parts: Vec<Vec<u8>> = (0..4).map(|_| bare(1000)).collect();
    parts.push(bare(100));
    parts.concat()
}

#[test]
fn a_stream_without_checksums_gives_no_note_when_no_stream_has_any() {
    let mut streams = streams_of_nothing();
    streams.push(("Partitions/1".into(), bare_stream()));
    let import = import_of(file(streams));
    assert!(
        damage_notes(&import).is_empty(),
        "{:?}",
        import.source.notes
    );
}

#[test]
fn a_stream_without_checksums_gives_a_note_when_another_stream_has_whole_members() {
    // The other streams have whole members, so the check is on, and all 4175 bytes are lost.
    let import = import_of(file(with("Global/Latest", bare_stream())));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 4175, 4175)]
    );
}

#[test]
fn every_stream_of_the_model_is_checked() {
    // Its third member is damaged: 323 of its 4515 bytes are lost. A stream without checksums is
    // not checked.
    let mut parts = sound_parts();
    parts[2][22] ^= 0x01;
    let mut paths: Vec<String> = streams().into_iter().map(|(path, _)| path).collect();
    paths.extend(["Partitions/0", "Partitions/12", "Contents", "PartAtom"].map(String::from));
    for path in &paths[1..] {
        let import = import_of(file(with(path, parts.concat())));
        let checked = !["Contents", "PartAtom"].contains(&path.as_str());
        let expected = checked.then(|| note(path, 323, 4515));
        assert_eq!(damage_notes(&import), expected.iter().collect::<Vec<_>>());
    }
}

/// The sound stream with a hole of `hole` zero bytes between members A and B.
fn with_hole(hole: usize) -> Vec<u8> {
    let mut parts = sound_parts();
    parts.insert(2, vec![0; hole]);
    parts.concat()
}

#[test]
fn a_hole_of_4096_bytes_between_whole_members_is_allowed() {
    // 4515 + 4096 = 8611 bytes. The hole is no longer than 4,096 bytes, so nothing is lost.
    let import = import_of(file(with("Global/Latest", with_hole(4096))));
    assert!(
        damage_notes(&import).is_empty(),
        "{:?}",
        import.source.notes
    );
    assert!(!import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_hole_of_4097_bytes_between_whole_members_is_lost() {
    // 4515 + 4097 = 8612 bytes. The whole hole of 4,097 bytes is lost.
    let import = import_of(file(with("Global/Latest", with_hole(4097))));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 4097, 8612)]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn the_damage_note_comes_after_the_import_notes_and_before_the_directory_notes() {
    // The file has no BasicFileInfo, so the import gives its note first. The damage note comes
    // next, and the directory note for the unreachable entry 3, "Orphan", comes last.
    let mut parts = sound_parts();
    parts[2][22] ^= 0x01;
    let partition = Node::Stream("1".into(), parts.concat());
    let root = vec![Node::Storage("Partitions".into(), vec![partition])];
    let import = import_of(compound(root, true));
    let notes = &import.source.notes;
    let at = |start: &str| {
        notes
            .iter()
            .position(|text| text.starts_with(start))
            .unwrap_or_else(|| panic!("no note starts with {start:?} in {notes:?}"))
    };
    let basic = at("BasicFileInfo could not be read (");
    let damage = at("Partitions/1 is damaged: ");
    // The directory note quotes the name as Rust's {:?} quotes a string.
    let directory = at("directory entry 3 \"Orphan\" (stream) ");
    assert!(basic < damage && damage < directory, "{notes:?}");
    assert_eq!(damage_notes(&import), vec![note("Partitions/1", 323, 4515)]);
}

/// A member of a partition, and what the marker in front of it says of it.
#[derive(Clone)]
struct Segment {
    /// 1: it goes on with the one before. 2: the next one goes on with it. The rest is never 0.
    flags: u32,
    /// How many records it holds, and how long their bodies are together.
    records: u32,
    bodies: u32,
    kind: u64,
    content: Vec<u8>,
}

/// A marker: its tag and its values.
fn marker(tag: u16, values: &[u32]) -> Vec<u8> {
    let values = values.iter().flat_map(|value| value.to_le_bytes());
    tag.to_le_bytes().into_iter().chain(values).collect()
}

/// Records with bodies of these lengths. Each has an id of `id` bytes, 4 more bytes unless it is of
/// the kind 101, the length of its body, the body, and the length once more.
fn records(id: usize, kind: u64, bodies: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    for (number, body) in (1..).zip(bodies) {
        out.resize(out.len() + id + if kind == 101 { 0 } else { 4 }, number);
        out.extend(body.to_le_bytes());
        out.resize(out.len() + *body as usize, b'b');
        out.extend(body.to_le_bytes());
    }
    out
}

/// A member with records of this kind, of which no other goes on.
fn segment(id: usize, kind: u64, bodies: &[u32]) -> Segment {
    Segment {
        flags: 4,
        records: bodies.len() as u32,
        bodies: bodies.iter().sum(),
        kind,
        content: records(id, kind, bodies),
    }
}

/// The two parts of a sound partition with ids of `id` bytes. The first has two elements, and its
/// members 1 and 2 are one group, whose second record begins in the one and ends in the other. The
/// second part has one element.
fn sound_partition(id: usize) -> [Vec<Segment>; 2] {
    let mut first = segment(id, 102, &[150, 400]);
    let mut second = first.clone();
    second.content = first.content.split_off(300);
    (first.flags, first.records, first.bodies) = (4 | 2, 1, 150);
    (second.flags, second.records, second.bodies) = (4 | 1, 1, 400);
    [
        vec![
            segment(id, 101, &[1200, 1800]),
            first,
            second,
            segment(id, 103, &[0, 900]),
        ],
        vec![
            segment(id, 101, &[60]),
            segment(id, 102, &[70]),
            segment(id, 103, &[80]),
        ],
    ]
}

/// The marker without a member that ends a part of a partition, and the signature after it.
fn end_of_part() -> Vec<u8> {
    let mut out = marker(FRONT, &[0; 4]);
    out.extend(marker(SIGNATURE, &[64]));
    out.extend([0xa5; 64]);
    out.extend(8_u32.to_le_bytes());
    out.extend("Autodesk".encode_utf16().flat_map(u16::to_le_bytes));
    out
}

/// A partition of these parts as Revit writes it, in pieces: what stands in front of the first
/// member, then each member and what stands behind it. Every part but the first has a key. After the
/// last one come the end marker and 40 more bytes.
fn pieces(parts: &[Vec<Segment>]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut hole = [9_u32, 0].map(u32::to_le_bytes).concat();
    for (number, part) in parts.iter().enumerate() {
        if number == 0 {
            hole.extend(marker(PART, &[0, 2]));
        } else {
            hole.extend(marker(PART, &[u32::MAX]));
            hole.extend(marker(KEY, &[1]));
            hole.extend([0x6b; 16]);
        }
        for segment in part {
            let stored = member(&segment.content);
            let length = stored.len() as u32 + 8;
            let (kind, zero) = (segment.kind as u32, (segment.kind >> 32) as u32);
            let values = [
                segment.flags,
                segment.records,
                length,
                segment.bodies,
                kind,
                zero,
            ];
            hole.extend(marker(FRONT, &values));
            out.extend([hole, stored]);
            hole = marker(BEHIND, &[length]);
        }
        hole.extend(end_of_part());
    }
    hole.extend(marker(PART, &[0, u32::MAX]));
    hole.extend([0x5a; 40]);
    out.push(hole);
    out
}

fn marked() -> Vec<Vec<u8>> {
    pieces(&sound_partition(8))
}

/// The damage notes of a file of this release with a partition of these pieces, which must be
/// `partial` exactly when it has any.
fn told_in(release: u32, pieces: &[Vec<u8>]) -> Vec<String> {
    let mut streams = with("BasicFileInfo", basic_file_info(release));
    streams.push(("Partitions/1".into(), pieces.concat()));
    notes_with(streams, " is damaged: ")
}

fn told(pieces: &[Vec<u8>]) -> Vec<String> {
    told_in(2024, pieces)
}

/// The note that this hole of a partition is lost: 0 is in front of the first member.
fn lost_hole(pieces: &[Vec<u8>], hole: usize) -> Vec<String> {
    let size = pieces.concat().len();
    vec![note("Partitions/1", pieces[2 * hole].len(), size)]
}

const NOTHING: Vec<String> = Vec::new();

#[test]
fn a_partition_with_its_markers_is_sound() {
    assert_eq!(told(&marked()), NOTHING);
}

#[test]
fn an_id_has_4_bytes_up_to_revit_2023() {
    // The records are told apart by the length of an id. With the wrong one hardly any group is
    // what its markers say, and then the check does not go by them, so one that is not shows.
    for (release, id) in [(2015, 4), (2023, 4), (2024, 8), (2027, 8)] {
        let mut parts = sound_partition(id);
        assert_eq!(told_in(release, &pieces(&parts)), NOTHING, "{release}");
        parts[1][1].records = 2;
        let damaged = pieces(&parts);
        let expected = lost_hole(&damaged, 5);
        assert_eq!(told_in(release, &damaged), expected, "{release}");
    }
}

#[test]
fn revit_up_to_2017_counts_4_bytes_more_for_each_body() {
    let mut parts = sound_partition(4);
    for segment in parts.iter_mut().flatten() {
        segment.bodies += 4 * segment.records;
    }
    assert_eq!(told_in(2017, &pieces(&parts)), NOTHING);
    // One that counts them for one record only is damaged.
    parts[0][3].bodies -= 4;
    let damaged = pieces(&parts);
    assert_eq!(told_in(2017, &damaged), lost_hole(&damaged, 3));
}

#[test]
fn a_member_that_cannot_be_known_for_one_is_missed_by_its_markers() {
    // Without its first byte, nothing says that the 323 bytes of the second member are one, and
    // the hole is far shorter than 4,096 bytes. But the marker in front of it announces it: lost is
    // what lies between the members around it, 6 + 26 + 323 + 6 + 26 = 387 bytes.
    let mut partition = marked();
    let size = partition.concat().len();
    let expected = vec![note("Partitions/1", 387, size)];
    partition[3][0] = 0;
    assert_eq!(told(&partition), expected);
    // The same when nothing is left of it.
    partition[3].fill(0);
    assert_eq!(told(&partition), expected);
    // And when its markers are gone too. The bytes behind the member before it are still there.
    partition[2][6..].fill(0);
    partition[4].fill(0);
    assert_eq!(told(&partition), expected);
}

#[test]
fn a_member_missing_at_the_start_or_at_the_end_is_missed_too() {
    let sound = marked();
    let size = sound.concat().len();
    // The first: 44 bytes in front of it, its 3,055 bytes (two records of 16 bytes and their
    // bodies, and 23 around them), and 6 + 26 behind it.
    let mut partition = sound.clone();
    partition[1][..3].fill(0);
    let first = 44 + 3055 + 32;
    assert_eq!(told(&partition), vec![note("Partitions/1", first, size)]);
    // The last: everything behind the member before it.
    let mut partition = sound.clone();
    partition[13][..3].fill(0);
    let last = partition[12..].concat().len();
    assert_eq!(told(&partition), vec![note("Partitions/1", last, size)]);
}

/// Asserts that the hole with this number is lost when its byte `at` has this value.
fn told_at(hole: usize, at: usize, value: u8) {
    let mut partition = marked();
    let byte = &mut partition[2 * hole][at];
    assert_ne!(*byte, value);
    *byte = value;
    let expected = lost_hole(&partition, hole);
    assert_eq!(told(&partition), expected, "hole {hole}, byte {at}");
}

#[test]
fn a_marker_that_is_out_of_order_is_told_although_every_member_is_whole() {
    // rvt-rs's readers stop at such a marker, so what comes after it is missing in the model.
    // Behind the first member: the tag and the length behind it, then the tag, the flags (the
    // second member would go on with the first one) and the length in front of the second.
    told_at(1, 0, 0x4d);
    told_at(1, 2, 0);
    told_at(1, 6, 0x4c);
    told_at(1, 8, 4 | 2 | 1);
    told_at(1, 16, 0);
    // Between two members of a group: the second would not go on with the first.
    told_at(2, 8, 4);
    // In front of the fourth member: flags of which none is set.
    told_at(3, 8, 0);
    // Behind the last one: the end marker, so that nothing says that the partition ends there.
    told_at(7, marked()[14].len() - 40 - 1, 0x7f);
}

#[test]
fn a_marker_that_ends_or_starts_a_part_is_told_when_it_is_out_of_order() {
    // Behind the last member of the first part stand 6 bytes, the marker without a member (18
    // bytes), the signature (2 and 4 bytes, 64, 4 and 16), and the marker of the second part: a tag
    // (2 bytes), 0xffffffff, the tag of the key, a count and 16 bytes. Then comes the next member's.
    let (empty, signature) = (6, 6 + 18);
    let part = signature + 6 + 64 + 4 + 16;
    let key = part + 2 + 4;
    assert_eq!(marked()[8].len(), key + 2 + 4 + 16 + 26);
    // The count of the marker without a member.
    told_at(4, empty + 6, 1);
    // The tags: another program would take the marker for one of another class.
    told_at(4, signature, SIGNATURE as u8 + 1);
    told_at(4, part, PART as u8 ^ 0x40);
    told_at(4, key, KEY as u8 ^ 0x10);
    // The lengths of the signature and of its text, and the first byte behind the part's tag.
    told_at(4, signature + 2, 63);
    told_at(4, signature + 6 + 64, 9);
    told_at(4, part + 2, 0xfe);
    // The marker of the first part.
    told_at(0, 8, PART as u8 + 1);
}

#[test]
fn a_member_starts_right_behind_its_marker() {
    let mut partition = marked();
    partition[6].push(0);
    assert_eq!(told(&partition), lost_hole(&partition, 3));
}

#[test]
fn a_partition_that_ends_in_front_of_a_member_is_told() {
    // rvt-rs reads no more behind the end marker, which the marker of the first part is here.
    let mut parts = sound_partition(8);
    let ended = |parts: &[Vec<Segment>]| {
        let mut partition = pieces(parts);
        partition[0][8 + 2 + 4..][..4].fill(0xff);
        partition
    };
    let partition = ended(&parts);
    assert_eq!(told(&partition), lost_hole(&partition, 0));
    // The same when the records have a layout that is not known.
    for segment in parts.iter_mut().flatten() {
        segment.content.fill(b'?');
    }
    let partition = ended(&parts);
    assert_eq!(told(&partition), lost_hole(&partition, 0));
}

#[test]
fn the_first_member_does_not_go_on_with_another() {
    // Neither behind the marker of a part nor without one.
    let mut partition = marked();
    let flags = partition[0].len() - 24;
    partition[0][flags] = 4 | 1;
    assert_eq!(told(&partition), lost_hole(&partition, 0));
    partition[0].drain(8..18);
    assert_eq!(told(&partition), lost_hole(&partition, 0));
}

#[test]
fn a_part_that_starts_inside_of_a_group_is_told() {
    // rvt-rs's readers stop at the marker of a part when a member before it goes on.
    let mut partition = marked();
    let part = marker(PART, &[0, 2]);
    partition[4].splice(6..6, part);
    assert_eq!(told(&partition), lost_hole(&partition, 2));
}

/// Asserts that a marker which does not say what its member holds is told, with the hole in front
/// of the member, or of the first one of its group.
fn told_when(change: impl Fn(&mut [Vec<Segment>; 2]), hole: usize) {
    let mut parts = sound_partition(8);
    change(&mut parts);
    let partition = pieces(&parts);
    assert_eq!(told(&partition), lost_hole(&partition, hole));
}

#[test]
fn a_marker_that_does_not_say_what_its_member_holds_is_told() {
    // rvt-rs's readers stop at such a member too. The number of the records:
    told_when(|parts| parts[0][0].records = 3, 0);
    told_when(|parts| parts[1][2].records = 0, 6);
    // How long their bodies are together, by one too much and one too little:
    told_when(|parts| parts[0][0].bodies += 1, 0);
    told_when(|parts| parts[1][2].bodies -= 1, 6);
    // The kind: one that there is not, and 101, whose records have shorter headers.
    told_when(|parts| parts[1][1].kind = 100, 5);
    told_when(|parts| parts[1][1].kind = 0, 5);
    told_when(|parts| parts[1][1].kind = 102 | 1 << 40, 5);
    told_when(|parts| parts[1][1].kind = 101, 5);
}

#[test]
fn a_group_is_compared_as_a_whole() {
    // Its markers may put the first record's body into the second member's marker: rvt-rs adds up.
    let mut parts = sound_partition(8);
    (parts[0][1].bodies, parts[0][2].bodies) = (0, 550);
    (parts[0][1].records, parts[0][2].records) = (2, 0);
    assert_eq!(told(&pieces(&parts)), NOTHING);
    // What is wrong in the second member is told in front of the first.
    told_when(|parts| parts[0][2].records = 2, 1);
    told_when(|parts| parts[0][2].bodies += 1, 1);
    // But when the second is of another kind, its own marker is out of order.
    told_when(|parts| parts[0][2].kind = 103, 2);
    // Also when the next one goes on with a member that is a group of its own.
    told_when(|parts| parts[1][0].flags = 4 | 2, 5);
}

#[test]
fn a_record_gives_the_length_of_its_body_twice() {
    told_when(|parts| *parts[1][2].content.last_mut().unwrap() = 1, 6);
}

#[test]
fn a_kind_that_was_mistaken_for_another_one_is_told_at_the_start_of_its_part() {
    // The records of the kinds 102 and 103 look alike. But each element has one of each kind, so
    // the first part would have two too many of one kind, and two too few of the other.
    told_when(|parts| parts[0][3].kind = 102, 0);
    told_when(|parts| parts[1][1].kind = 103, 4);
    // The same when it has no records of one kind.
    for kind in 0..3 {
        told_when(|parts| drop(parts[1].remove(kind)), 4);
    }
}

#[test]
fn a_part_that_has_lost_something_is_not_told_twice() {
    // The third member of the second part is damaged: with it, a record of the kind 103 is lost.
    let mut partition = marked();
    partition[13][30] ^= 1;
    let lost = partition[12].len() + partition[13].len() + partition[14].len();
    let size = partition.concat().len();
    assert_eq!(told(&partition), vec![note("Partitions/1", lost, size)]);
}

#[test]
fn a_group_whose_start_is_lost_is_not_told_twice() {
    // The first member of the group is damaged. What is left of the group is not compared, and the
    // rest of the part is not either; but the second part is.
    let mut parts = sound_partition(8);
    parts[1][0].records = 5;
    let mut partition = pieces(&parts);
    partition[3][30] ^= 1;
    let lost = 387 + partition[8].len();
    let size = partition.concat().len();
    assert_eq!(told(&partition), vec![note("Partitions/1", lost, size)]);
}

#[test]
fn what_does_not_change_the_model_is_not_compared() {
    // The two numbers at the start, how many elements the parts have, the key, the signature with
    // its text, and what follows the end.
    let mut partition = marked();
    partition[0][0] ^= 1;
    partition[0][4] ^= 1;
    partition[0][14] ^= 1;
    let part = 6 + 18 + 6 + 64 + 4 + 16;
    for at in [6 + 18 + 6 + 9, part - 3, part + 8, part + 12 + 7] {
        partition[8][at] ^= 1;
    }
    let end = partition[14].len();
    partition[14][end - 20] ^= 1;
    assert_eq!(told(&partition), NOTHING);
}

#[test]
fn records_of_a_layout_that_is_not_known_are_not_compared() {
    let mut parts = sound_partition(8);
    // Two of the six groups are not what their markers say: this is damage.
    parts[1][1].content.fill(b'?');
    parts[1][2].content.fill(b'?');
    let damaged = pieces(&parts);
    let (lost, size) = (
        damaged[10].len() + damaged[12].len(),
        damaged.concat().len(),
    );
    assert_eq!(told(&damaged), vec![note("Partitions/1", lost, size)]);
    // Three of six: it is another layout.
    parts[1][0].content.fill(b'?');
    assert_eq!(told(&pieces(&parts)), NOTHING);
    // A marker that is out of order is one nevertheless.
    let mut partition = pieces(&parts);
    partition[2][2] ^= 1;
    assert_eq!(told(&partition), lost_hole(&partition, 1));
}

#[test]
fn markers_are_not_looked_into_when_the_schema_does_not_name_them() {
    // Then rvt-rs reads none of the partitions. The first four classes are needed. 2015 to 2017
    // have no class for a signature, and write none.
    for class in 0..5 {
        let classes = [&CLASSES[..class], &CLASSES[class + 1..]].concat();
        let mut partition = marked();
        partition[2][2] ^= 1;
        let mut streams = with("Formats/Latest", schema(&classes));
        streams.push(("Partitions/1".into(), partition.concat()));
        let import = import_of(file(streams));
        let sound = damage_notes(&import).is_empty();
        assert_eq!(sound, class < 4, "without {}", CLASSES[class]);
    }
    let without_signatures = |pieces: &mut Vec<Vec<u8>>| {
        for hole in [8, 14] {
            pieces[hole].drain(6 + 18..6 + 18 + 6 + 64 + 4 + 16);
        }
    };
    let mut partition = marked();
    without_signatures(&mut partition);
    let mut streams = with("Formats/Latest", schema(&CLASSES[..4]));
    streams.push(("Partitions/1".into(), partition.concat()));
    let import = import_of(file(streams));
    assert!(!import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_short_stream_whose_only_member_is_not_whole_is_lost() {
    // Global/Latest is one member. With its first byte gone, 4,096 bytes are no longer than the
    // longest hole, but a stream without any whole member is none of the model.
    let mut latest = [5_u32, 0].map(u32::to_le_bytes).concat();
    latest.extend(member(&[b'l'; 4000]));
    latest.resize(4096, 0);
    let import = import_of(file(with("Global/Latest", latest.clone())));
    assert!(!import.source.partial, "{:?}", import.source.notes);
    latest[8] = 0;
    let import = import_of(file(with("Global/Latest", latest)));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 4096, 4096)]
    );
}

#[test]
fn a_stream_that_the_file_has_not_all_of_is_damaged() {
    // The partition is the last thing in the file, and half of its last sector is cut off.
    let mut file = revit(vec![("1", marked().concat())]);
    file.truncate(file.len() - 256);
    let import = import_of(file);
    assert_eq!(
        damage_notes(&import),
        vec!["Partitions/1 is damaged: it cannot be read, so elements may be missing or wrong"]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_partition_that_ends_behind_a_whole_member_is_told() {
    // Nothing is left of what is missing, not even the marker behind the member.
    let missing =
        "Partitions/1 is damaged: a part of it is missing, so elements may be missing or \
                   wrong";
    let sound = marked();
    // Fewer than four are shorter than 4,096 bytes and would need a mini FAT.
    for members in 4..=7 {
        assert_eq!(told(&sound[..2 * members]), vec![missing], "{members}");
    }
    // Of the marker behind it, there is something to count.
    let mut partition = sound[..9].to_vec();
    partition[8].truncate(4);
    assert_eq!(told(&partition), lost_hole(&partition, 4));
}

/// The same file with the last sector of its directory at the end: it changes places with the last
/// sector of the file, which is one of a stream.
fn with_directory_at_the_end(file: Vec<u8>) -> Vec<u8> {
    let word = |file: &[u8], at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
    // The FAT is sector 0, at 512, and the directory starts at sector 1.
    let mut old = 1;
    while word(&file, 512 + 4 * old) != END {
        old = word(&file, 512 + 4 * old) as usize;
    }
    let new = file.len() / 512 - 2;
    let other = |sector: u32| match sector as usize {
        s if s == old => new as u32,
        s if s == new => old as u32,
        _ => sector,
    };
    let mut out = file.clone();
    for (from, to) in [(old, new), (new, old)] {
        out[512 * (to + 1)..][..512].copy_from_slice(&file[512 * (from + 1)..][..512]);
        out[512 + 4 * to..][..4].copy_from_slice(&file[512 + 4 * from..][..4]);
    }
    for at in (0..128).map(|sector| 512 + 4 * sector) {
        let next = other(word(&out, at));
        out[at..at + 4].copy_from_slice(&next.to_le_bytes());
    }
    out
}

#[test]
fn a_file_that_was_cut_off_is_not_opened_and_the_error_says_so() {
    let whole = revit(vec![("1", marked().concat())]);
    let length = whole.len();
    for cut in [512, 513, 1024, 5000, length - 1024] {
        let error = import_bytes(whole[..length - cut].to_vec()).unwrap_err();
        let text = error.to_string();
        let start = format!(
            "cannot read the Revit file: the file is not complete: it has {} bytes, but should \
             have {length} or more; copy or download it again (",
            length - cut
        );
        assert!(text.starts_with(&start), "{cut}: {text}");
        assert!(text.ends_with(')'), "{cut}: {text}");
    }
    // The last byte is missing, and the last sector is one of the directory.
    let mut whole = with_directory_at_the_end(whole);
    import_bytes(whole.clone()).expect("the file imports");
    whole.pop();
    let text = import_bytes(whole.clone()).unwrap_err().to_string();
    let expected = format!(
        "it has {} bytes, but should have {length} or more;",
        length - 1
    );
    assert!(text.contains(&expected), "{text}");
    // One that is as long as it should be is damaged in another way.
    let mut damaged = whole.clone();
    damaged.push(0);
    damaged[512..1024].fill(0);
    let text = import_bytes(damaged).unwrap_err().to_string();
    assert!(!text.contains("not complete"), "{text}");
}

/// The note of the contract for a stream that the file has not.
fn missing_note(stream: &str) -> String {
    format!("{stream} is missing from the file, so elements may be missing or wrong")
}

#[test]
fn a_stream_that_every_file_has_is_missed() {
    let sound = streams();
    assert_eq!(missing(sound.clone()), NOTHING);
    for (path, _) in &sound[1..] {
        assert_eq!(missing(without(path)), vec![missing_note(path)]);
    }
    // All seven, in the order in which the contract names them.
    let all = sound[1..].iter().map(|(path, _)| missing_note(path));
    assert_eq!(missing(sound[..1].to_vec()), all.collect::<Vec<_>>());
}

#[test]
fn a_stream_with_another_name_is_missed_too() {
    let mut renamed = streams();
    renamed[4].0 = "Global/ElemTablf".into();
    assert_eq!(missing(renamed), vec![missing_note("Global/ElemTable")]);
}

#[test]
fn an_empty_stream_is_missed_too_when_the_file_has_a_model() {
    // Damage to the size in the directory can leave a stream with nothing in it.
    let empty = |name: &str| format!("{name} is empty, so elements may be missing or wrong");
    let partition = || ("Partitions/1".to_string(), marked().concat());
    for (path, _) in &streams()[1..] {
        let mut streams = with(path, Vec::new());
        streams.push(partition());
        assert_eq!(notes_with(streams, " is empty"), vec![empty(path)]);
    }
    // The only partition, of which the table says that it has elements.
    let mut streams = with_partitions(table(&[0, 3]), &[]);
    streams.push(("Partitions/1".into(), Vec::new()));
    assert_eq!(
        notes_with(streams, " is empty"),
        vec![empty("Partitions/1")]
    );
    // Another one, of which the table says nothing: Revit writes markers into it all the same.
    for number in [0, 2] {
        let path = format!("Partitions/{number}");
        let mut streams = with_partitions(table(&[0, 3]), &[1]);
        streams.push((path.clone(), Vec::new()));
        assert_eq!(notes_with(streams, " is empty"), vec![empty(&path)]);
    }
    // A file without a model.
    let mut nothing = streams_of_nothing();
    assert_eq!(notes_with(nothing.clone(), " is empty"), NOTHING);
    nothing.push(("Partitions/67".into(), Vec::new()));
    assert_eq!(notes_with(nothing, " is empty"), NOTHING);
}

/// The streams of a file, all without content but the first.
fn streams_of_nothing() -> Vec<(String, Vec<u8>)> {
    let mut streams = streams();
    for (_, data) in &mut streams[1..] {
        data.clear();
    }
    streams
}

/// The streams of a file whose table holds `table`, with these partitions.
fn with_partitions(table: Vec<u8>, partitions: &[u32]) -> Vec<(String, Vec<u8>)> {
    let table = padded(member(&table));
    let mut streams = with("Global/DocumentIncrementTable", table);
    let partition = |number| (format!("Partitions/{number}"), marked().concat());
    streams.extend(partitions.iter().map(partition));
    streams
}

#[test]
fn a_partition_with_elements_is_missed_and_one_without_is_not() {
    let elements = table(&[0, 3, 0, 1, 2]);
    let missing = |partitions: &[u32]| missing(with_partitions(elements.clone(), partitions));
    let notes = |partitions: &[u32]| -> Vec<String> {
        let paths = partitions.iter().map(|n| format!("Partitions/{n}"));
        paths.map(|path| missing_note(&path)).collect()
    };
    assert_eq!(missing(&[1, 3, 4]), NOTHING);
    // One that is there without elements, or that the table does not know, is no loss.
    assert_eq!(missing(&[0, 1, 3, 4, 77]), NOTHING);
    assert_eq!(missing(&[1, 4]), notes(&[3]));
    assert_eq!(missing(&[1, 5, 4]), notes(&[3]));
    assert_eq!(missing(&[]), notes(&[1, 3, 4]));
}

#[test]
fn a_table_that_does_not_say_the_same_twice_says_nothing() {
    let sound = table(&[0, 3]);
    assert_eq!(missing(with_partitions(sound.clone(), &[])).len(), 1);
    // The rows have 4 bytes in front of them and 105 bytes each: the first row's elements of its
    // last version stand 16 bytes behind its start. In the second copy they are others.
    let (row, last) = (4 + 24 + 77, 2 + 4 + 16);
    let mut other = sound.clone();
    other[last + 4 + 2 * row] = 9;
    assert_eq!(missing(with_partitions(other, &[])), NOTHING);
    // Cut off, or something else.
    let cut = sound[..sound.len() - 10].to_vec();
    assert_eq!(missing(with_partitions(cut, &[])), NOTHING);
    assert_eq!(missing(with_partitions(vec![0xff; 300], &[])), NOTHING);
    assert_eq!(missing(with_partitions(vec![], &[])), NOTHING);
}

#[test]
fn a_stream_is_not_missed_in_a_file_older_than_revit_2015() {
    for (release, notes) in [(2014, 0), (2015, 7), (2028, 7)] {
        let only = vec![("BasicFileInfo".to_string(), basic_file_info(release))];
        let import = import_of(file(only));
        let missing = |note: &&String| note.contains(" is missing ");
        let count = import.source.notes.iter().filter(missing).count();
        assert_eq!(count, notes, "{release}: {:?}", import.source.notes);
    }
}
