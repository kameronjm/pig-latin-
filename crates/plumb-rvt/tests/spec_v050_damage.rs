//! Acceptance tests for the damage check of contract v0.5.0 in plumb-rvt ("Damage check").
//! Files are built in memory: compound files whose streams are rows of gzip members, each
//! followed by its CRC-32 and length, and at the end partitions with the markers that Revit writes
//! around the members. No Revit file and no network.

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

/// The BasicFileInfo of a 2024 file (UTF-16LE), padded with zeros to 4096 bytes.
fn basic_file_info() -> Vec<u8> {
    let mut out: Vec<u8> = "2024  20230101_0000(x64)"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    out.resize(4096, 0);
    out
}

enum Node {
    Stream(&'static str, Vec<u8>),
    Storage(&'static str, Vec<Node>),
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
        Node::Stream(name, data) => entries.push(entry(name, 2, data)),
        Node::Storage(name, children) => {
            entries.push(entry(name, 1, Vec::new()));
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

/// A Revit file: BasicFileInfo, and the streams `parts` under `Partitions`, named "1", "2", ...
fn revit(parts: Vec<(&'static str, Vec<u8>)>) -> Vec<u8> {
    let partitions = parts
        .into_iter()
        .map(|(name, data)| Node::Stream(name, data))
        .collect();
    let root = vec![
        Node::Stream("BasicFileInfo", basic_file_info()),
        Node::Storage("Partitions", partitions),
    ];
    compound(root, false)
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

#[test]
fn a_sound_stream_gives_no_damage_note_and_is_not_partial() {
    let import = import_of(revit(vec![("1", sound_parts().concat())]));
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
    let import = import_of(revit(vec![("1", parts.concat())]));
    assert_eq!(damage_notes(&import), vec![note("Partitions/1", 323, 4515)]);
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_changed_checksum_loses_its_member() {
    // The first byte of B's CRC-32 is 8 bytes before the end of B. The loss is B: 323 bytes.
    let mut parts = sound_parts();
    let crc = parts[2].len() - 8;
    parts[2][crc] ^= 0x01;
    let import = import_of(revit(vec![("1", parts.concat())]));
    assert_eq!(damage_notes(&import), vec![note("Partitions/1", 323, 4515)]);
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_changed_length_loses_its_member() {
    // The low byte of B's length is 4 bytes before the end of B: 300 becomes 301. B is lost.
    let mut parts = sound_parts();
    let length = parts[2].len() - 4;
    parts[2][length] ^= 0x01;
    let import = import_of(revit(vec![("1", parts.concat())]));
    assert_eq!(damage_notes(&import), vec![note("Partitions/1", 323, 4515)]);
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn a_member_cut_off_at_the_end_loses_everything_after_the_last_whole_one() {
    // Member 0 (123 bytes) is whole. Zeros run to byte 4,036, where member 1 is cut off after 60
    // bytes at the end of the 4,096-byte stream. Everything after member 0 is lost: 3,973 bytes.
    let mut stream = member(&[b'q'; 100]);
    stream.resize(4036, 0);
    stream.extend_from_slice(&member(&[b'r'; 100])[..60]);
    let import = import_of(revit(vec![("1", stream)]));
    assert_eq!(
        damage_notes(&import),
        vec![note("Partitions/1", 3973, 4096)]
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
    let import = import_of(revit(vec![("1", parts.concat())]));
    assert_eq!(damage_notes(&import), vec![note("Partitions/1", 846, 4515)]);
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
    let import = import_of(revit(vec![("1", parts.concat())]));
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
    let import = import_of(revit(vec![("1", bare_stream())]));
    assert!(
        damage_notes(&import).is_empty(),
        "{:?}",
        import.source.notes
    );
}

#[test]
fn a_stream_without_checksums_gives_a_note_when_another_stream_has_whole_members() {
    // "1" has whole members, so the check is on, and all 4175 bytes of "2" are lost.
    let streams = vec![("1", sound_parts().concat()), ("2", bare_stream())];
    let import = import_of(revit(streams));
    assert_eq!(
        damage_notes(&import),
        vec![note("Partitions/2", 4175, 4175)]
    );
}

#[test]
fn a_damaged_global_stream_gets_its_note_too() {
    // The check covers every stream of checksummed pages, not only Partitions/<n>. Global/Latest
    // is one of them. Its member B is damaged: 323 of its 4515 bytes are lost.
    let mut parts = sound_parts();
    parts[2][22] ^= 0x01;
    let root = vec![
        Node::Stream("BasicFileInfo", basic_file_info()),
        Node::Storage("Global", vec![Node::Stream("Latest", parts.concat())]),
    ];
    let import = import_of(compound(root, false));
    assert_eq!(
        damage_notes(&import),
        vec![note("Global/Latest", 323, 4515)]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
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
    let import = import_of(revit(vec![("1", with_hole(4096))]));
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
    let import = import_of(revit(vec![("1", with_hole(4097))]));
    assert_eq!(
        damage_notes(&import),
        vec![note("Partitions/1", 4097, 8612)]
    );
    assert!(import.source.partial, "{:?}", import.source.notes);
}

#[test]
fn the_damage_note_comes_after_the_import_notes_and_before_the_directory_notes() {
    // The file has no BasicFileInfo, so the import gives its note first. The damage note comes
    // next, and the directory note for the unreachable entry 3, "Orphan", comes last.
    let mut parts = sound_parts();
    parts[2][22] ^= 0x01;
    let root = vec![Node::Storage(
        "Partitions",
        vec![Node::Stream("1", parts.concat())],
    )];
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

/// The tags of the markers, as Revit 2023 has them.
const PART: u16 = 0x0365;
const KEY: u16 = 0x0366;
const FRONT: u16 = 0x0e4e;
const BEHIND: u16 = 0x0e47;
const SIGNATURE: u16 = 0x0e61;

/// A marker: its tag and its values.
fn marker(tag: u16, values: &[u32]) -> Vec<u8> {
    let values = values.iter().flat_map(|value| value.to_le_bytes());
    tag.to_le_bytes().into_iter().chain(values).collect()
}

/// The marker in front of `member`: flags, how many objects, its length and 8, how long the content
/// is, and the kind of data in 8 bytes.
fn front(flags: u32, member: &[u8]) -> Vec<u8> {
    let length = member.len() as u32;
    marker(FRONT, &[flags, 12, length + 8, length - 23, 102, 0])
}

fn behind(member: &[u8]) -> Vec<u8> {
    marker(BEHIND, &[member.len() as u32 + 8])
}

/// The marker without a member that ends a part of a partition, and the signature after it.
fn end_of_part() -> Vec<u8> {
    let text: Vec<u8> = "Autodesk"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut out = marker(FRONT, &[0; 4]);
    out.extend(marker(SIGNATURE, &[64]));
    out.extend_from_slice(&[0xa5; 64]);
    out.extend_from_slice(&8_u32.to_le_bytes());
    out.extend(text);
    out
}

/// A partition as Revit writes it, in pieces: the start; then a member and what stands behind it,
/// five times. The members have 3000, 200, 300, 400 and 500 bytes of content. The second goes on in
/// the third, and the fourth is the first of a new part with a key. After the last one come the end
/// marker and 40 more bytes.
fn marked() -> Vec<Vec<u8>> {
    let members = sound_parts();
    let flags = [4, 4 | 2, 4 | 1, 4, 4];
    let mut start = [9_u32, 0].map(u32::to_le_bytes).concat();
    start.extend(marker(PART, &[0, 2520]));
    start.extend(front(flags[0], &members[0]));
    let mut out = vec![start];
    for (i, member) in members.iter().enumerate() {
        let mut after = behind(member);
        if i == 2 {
            after.extend(end_of_part());
            after.extend(marker(PART, &[u32::MAX]));
            after.extend(KEY.to_le_bytes());
            after.extend([[7; 4], [1; 4], [2; 4], [3; 4], [4; 4]].concat());
        }
        match members.get(i + 1) {
            Some(next) => after.extend(front(flags[i + 1], next)),
            None => {
                after.extend(end_of_part());
                after.extend(marker(PART, &[0, u32::MAX]));
                after.extend([0x5a; 40]);
            }
        }
        out.push(member.clone());
        out.push(after);
    }
    out
}

/// The damage notes of a file with this partition, which must be `partial` exactly when it has any.
fn told(partition: &[Vec<u8>]) -> Vec<String> {
    let import = import_of(revit(vec![("1", partition.concat())]));
    let notes: Vec<String> = damage_notes(&import)
        .into_iter()
        .map(String::from)
        .collect();
    let all = &import.source.notes;
    assert_eq!(import.source.partial, !notes.is_empty(), "{all:?}");
    notes
}

#[test]
fn a_partition_with_its_markers_is_sound() {
    assert_eq!(told(&marked()), Vec::<String>::new());
}

#[test]
fn a_member_that_cannot_be_known_for_one_is_missed_by_its_markers() {
    // Without its first byte, nothing says that the 223 bytes of the second member are one, and
    // the hole is far shorter than 4,096 bytes. But the marker in front of it announces it: lost is
    // what lies between the members around it, 6 + 26 + 223 + 6 + 26 = 287 bytes.
    let mut partition = marked();
    partition[3][0] = 0;
    let size = partition.concat().len();
    let expected = vec![note("Partitions/1", 287, size)];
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
    // The first: 44 bytes in front of it, 3,023 of its own, and 6 + 26 behind it.
    let mut partition = sound.clone();
    partition[1][..3].fill(0);
    let first = 44 + 3023 + 32;
    assert_eq!(told(&partition), vec![note("Partitions/1", first, size)]);
    // The last: everything behind the fourth member.
    let mut partition = sound.clone();
    partition[9][..3].fill(0);
    let last = partition[8..].concat().len();
    assert_eq!(told(&partition), vec![note("Partitions/1", last, size)]);
}

#[test]
fn a_marker_that_is_out_of_order_is_told_although_every_member_is_whole() {
    // rvt-rs's readers stop at such a marker, so what comes after it is missing in the model.
    let sound = marked();
    let size = sound.concat().len();
    let told_at = |piece: usize, at: usize, value: u8| {
        let mut partition = sound.clone();
        assert_ne!(partition[piece][at], value);
        partition[piece][at] = value;
        let expected = vec![note("Partitions/1", partition[piece].len(), size)];
        assert_eq!(told(&partition), expected, "piece {piece}, byte {at}");
    };
    // In the hole behind the first member: the tag and the length behind it, then the tag, the
    // flags (the second member would go on with the first one) and the length in front of the next.
    told_at(2, 0, 0x48);
    told_at(2, 2, 0);
    told_at(2, 6, 0x4f);
    told_at(2, 8, 4 | 2 | 1);
    told_at(2, 16, 0);
    // Behind the third member: the count of the marker without a member, the length of the
    // signature, and the first byte of the part marker.
    told_at(6, 12, 1);
    told_at(6, 26, 63);
    told_at(6, 6 + 18 + 6 + 64 + 4 + 16 + 2, 0xfe);
    // Behind the last one: the end marker, so that nothing says that the partition ends there.
    let end = sound[10].len() - 40;
    told_at(10, end - 1, 0x7f);
}

#[test]
fn a_short_stream_whose_only_member_is_not_whole_is_lost() {
    // Global/Latest is one member. With its first byte gone, 4,096 bytes are no longer than the
    // longest hole, but a stream without any whole member is none of the model.
    let mut latest = [5_u32, 0].map(u32::to_le_bytes).concat();
    latest.extend(member(&[b'l'; 4000]));
    latest.resize(4096, 0);
    let file = |latest: Vec<u8>| {
        import_of(compound(
            vec![
                Node::Stream("BasicFileInfo", basic_file_info()),
                Node::Storage("Global", vec![Node::Stream("Latest", latest)]),
                Node::Storage("Partitions", vec![Node::Stream("1", marked().concat())]),
            ],
            false,
        ))
    };
    assert!(damage_notes(&file(latest.clone())).is_empty());
    latest[8] = 0;
    assert_eq!(
        damage_notes(&file(latest)),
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
