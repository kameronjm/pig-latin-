//! Whether all of a Revit file's model can be read (v0.5.0, contract "Damage check").
//!
//! The streams that hold the model are rows of gzip members, each followed by its CRC-32 and its
//! length. rvt-rs passes over a member that it cannot read, and some of its readers give up at the
//! first one, all without a word. So a file that lost a block on its way would come out as a
//! smaller model, and nobody would know. The same goes for a stream that is not there at all.
//!
//! In a partition, markers stand between the members, each a 16-bit tag and its values. The one in
//! front of a member says how long the member is and what it holds, and the one behind it repeats
//! the length. So a member is missed also when nothing of it is left that could be known for one.
//! rvt-rs describes the markers in its `research::native_segments`, whose readers stop at the first
//! that is out of order.

use rvt::compression::{
    find_gzip_offsets, is_checksum_paged_stream, prepare_stream_for_inflate, InflatedStream,
};
use rvt::streams::{
    FORMATS_LATEST, GLOBAL_CONTENT_DOCUMENTS, GLOBAL_DOC_INCREMENT_TABLE, GLOBAL_ELEM_TABLE,
    GLOBAL_HISTORY, GLOBAL_LATEST, GLOBAL_PARTITION_TABLE,
};
use rvt::RevitFile;
use std::borrow::Cow;

/// The streams that each file of Revit 2015 to 2027 has besides its partitions.
const ALWAYS: [&str; 7] = [
    FORMATS_LATEST,
    GLOBAL_CONTENT_DOCUMENTS,
    GLOBAL_DOC_INCREMENT_TABLE,
    GLOBAL_ELEM_TABLE,
    GLOBAL_HISTORY,
    GLOBAL_LATEST,
    GLOBAL_PARTITION_TABLE,
];

/// The longest hole (bytes) of a sound stream. 85 sample files have at most 220 bytes between two
/// members, 44 before the first and 988 after the last one.
const LONGEST_HOLE: usize = 4096;

/// How much more than its member the length in the markers counts: the last value of the marker.
const KIND: usize = 8;

/// The first of the three kinds of records.
const FIRST_KIND: u64 = 101;

/// The tags of the markers in the partitions: the numbers of their classes in the file's schema.
struct Tags {
    front: u16,
    behind: u16,
    part: u16,
    key: u16,
    /// The releases before 2018 have none.
    signature: Option<u16>,
}

/// The notes for the damaged streams of the model, each with the stream's name. rvt-rs keeps what
/// it inflates here for the export.
pub(crate) fn damaged_streams(file: &mut RevitFile) -> Vec<(String, String)> {
    let mut names = file.stream_names();
    names.retain(|name| is_checksum_paged_stream(name) && !is_partition(name));
    names.extend(file.partition_stream_names());
    let tags = Tags::of(file);
    // As rvt-rs reads the records of a partition: an id has 8 bytes from Revit 2024 on.
    let release = file.layout_release().ok();
    let id = release.map(|release| if release <= 2023 { 4 } else { 8 });
    let mut damaged = Vec::new();
    let mut looks = Vec::new();
    for name in names {
        match look_at(file, &name, tags.as_ref(), id) {
            // An empty one is not damaged but missing, see below.
            Ok(look) => looks.extend(look.filter(|look| look.size > 0).map(|look| (name, look))),
            Err(()) => damaged.push((name, "it cannot be read".to_string())),
        }
    }
    // When most of the groups are not what their markers say, the records have a layout that is
    // not known here, and nothing is damaged.
    let groups: usize = looks.iter().map(|(_, look)| look.groups).sum();
    let unlike: usize = looks.iter().map(|(_, look)| look.unlike.len()).sum();
    let known = 2 * unlike < groups;
    // Another program than Revit may leave the checksums out; then there is nothing to go by.
    if looks.iter().any(|(_, look)| look.any_whole()) {
        for (name, look) in looks {
            let size = look.size;
            let what = look.lost(known).map(|lost| match lost {
                0 => "a part of it is missing".to_string(),
                _ => format!("{lost} of its {size} bytes cannot be read"),
            });
            damaged.extend(what.map(|what| (name, what)));
        }
    }
    let note = |(name, what): (String, String)| {
        let note = format!("{name} is damaged: {what}, so elements may be missing or wrong");
        (name, note)
    };
    damaged.into_iter().map(note).collect()
}

/// The notes for the streams that the file must have and has not, and for those that hold nothing.
pub(crate) fn missing_streams(file: &mut RevitFile) -> Vec<String> {
    let release = file.layout_release();
    if !release.is_ok_and(|release| release >= 2015) {
        return Vec::new();
    }
    let table = file.inflated_partition(GLOBAL_DOC_INCREMENT_TABLE).ok();
    let table = table.as_ref().and_then(|table| table.chunks().next());
    let filled = table.and_then(filled_partitions).unwrap_or_default();
    let filled = filled.iter().map(|number| format!("Partitions/{number}"));
    let mut partitions: Vec<String> = filled.collect();
    let is_empty = |name: &String| file.stream_size(name) == Some(0);
    let others = file.partition_stream_names().into_iter();
    let others: Vec<String> = others.filter(|name| !partitions.contains(name)).collect();
    // A file without a model may have empty streams. In the others, a partition without elements
    // has markers.
    let any = !partitions.is_empty() || !others.iter().all(is_empty);
    partitions.extend(others);
    let needed = ALWAYS.map(String::from).into_iter().chain(partitions);
    let note = |name: String| {
        let what = match file.stream_size(&name) {
            None => "is missing from the file",
            Some(0) if any => "is empty",
            Some(_) => return None,
        };
        let note = format!("{name} {what}, so elements may be missing or wrong");
        Some(note)
    };
    needed.filter_map(note).collect()
}

/// The numbers of the partitions that hold elements, by the table of the times the file was saved.
/// It has a row for each partition, and all rows a second time.
fn filled_partitions(table: &[u8]) -> Option<Vec<usize>> {
    let mut table = Values(table);
    table.skip(2)?;
    let elements = elements_of_rows(&mut table)?;
    (elements_of_rows(&mut table)? == elements).then_some(())?;
    let filled = (0..elements.len()).filter(|&row| elements[row] > 0);
    Some(filled.collect())
}

/// How many elements each row of the table states: so many versions, each a cause and how many
/// elements there were, then a name of 16-bit units and 77 bytes more. The last version counts.
fn elements_of_rows(table: &mut Values) -> Option<Vec<u32>> {
    let rows = table.u32()?;
    let row = |_| {
        let mut elements = 0;
        for _ in 0..table.u32()? {
            table.skip(4)?;
            elements = table.u32()?;
        }
        table.text()?;
        table.skip(77)?;
        Some(elements)
    };
    (0..rows).map(row).collect()
}

fn is_partition(name: &str) -> bool {
    name.starts_with("Partitions/")
}

impl Tags {
    fn of(file: &mut RevitFile) -> Option<Tags> {
        let schema = file.schema_classes().ok()?;
        let tag = |name: &str| {
            let class = schema.classes.iter().find(|class| class.name == name);
            class.map(|class| class.tag)
        };
        Some(Tags {
            front: tag("SegmentMarker")?,
            behind: tag("SegmentCheckback")?,
            part: tag("ContentMarker")?,
            key: tag("ContentKey")?,
            signature: tag("SignatureMarker"),
        })
    }
}

/// What a look at one stream has found.
struct Look {
    /// How long it is, without the checksums of its pages.
    size: usize,
    /// The holes before, between and after its whole members.
    holes: Vec<Hole>,
    /// How many groups of members were compared with their markers.
    groups: usize,
    /// The holes in front of the groups and parts that are not what their markers say.
    unlike: Vec<usize>,
}

struct Hole {
    size: usize,
    /// It holds a member that is not whole, is too long, or has markers that are out of order.
    lost: bool,
}

impl Look {
    fn any_whole(&self) -> bool {
        self.holes.len() > 1
    }

    /// How many bytes of the stream are lost, or None. They are 0 when what is missing was cut out
    /// from the end of a member on.
    fn lost(mut self, known: bool) -> Option<usize> {
        if !self.any_whole() {
            return Some(self.size);
        }
        for &hole in self.unlike.iter().filter(|_| known) {
            self.holes[hole].lost = true;
        }
        let lost = self.holes.iter().filter(|hole| hole.lost);
        lost.map(|hole| hole.size).reduce(|sum, size| sum + size)
    }
}

/// Looks for the members of a stream. `Err` when the file has not all of it, and None when rvt-rs
/// cannot inflate it.
fn look_at(
    file: &mut RevitFile,
    name: &str,
    tags: Option<&Tags>,
    id: Option<usize>,
) -> Result<Option<Look>, ()> {
    let stored = file.read_stream(name).map_err(drop)?;
    let data = prepare_stream_for_inflate(name, &stored).into_owned();
    drop(stored);
    let Ok(members) = file.inflated_partition(name) else {
        return Ok(None);
    };
    let look = Look {
        size: data.len(),
        holes: Vec::new(),
        groups: 0,
        unlike: Vec::new(),
    };
    let mut walk = Walk {
        tags: tags.filter(|_| is_partition(name)),
        id,
        look,
        before: None,
        goes_on: Some(false),
        group: None,
        part: None,
    };
    let (mut end, mut broken) = (0, false);
    for start in find_gzip_offsets(&data) {
        // What starts inside of a member stands there by chance.
        if start < end {
            continue;
        }
        if let Some(member) = whole_member(&members, &data, start) {
            walk.pass(&data[end..start], broken, Some(member));
            (end, broken) = (start + member.size, false);
        } else {
            broken = true;
        }
    }
    walk.pass(&data[end..], broken, None);
    Ok(Some(walk.look))
}

/// A whole member: its length with the 8 bytes that follow it, and what it holds.
#[derive(Clone, Copy)]
struct Member<'a> {
    size: usize,
    content: &'a [u8],
}

/// The member at `start`, when the 8 bytes behind it are its CRC-32 and its length.
fn whole_member<'a>(members: &'a InflatedStream, data: &[u8], start: usize) -> Option<Member<'a>> {
    let (content, length) = members.member_at(start)?;
    let trailer = data.get(start + length..start + length + 8)?;
    let crc = crc32fast::hash(content).to_le_bytes();
    let size = (content.len() as u32).to_le_bytes();
    let member = Member {
        size: length + 8,
        content,
    };
    (trailer[..4] == crc && trailer[4..] == size).then_some(member)
}

/// Goes through a stream from hole to hole.
struct Walk<'a> {
    /// None in a stream without markers.
    tags: Option<&'a Tags>,
    /// The length of an id in the records, when the release is known.
    id: Option<usize>,
    look: Look,
    /// The length of the member before the hole.
    before: Option<usize>,
    /// Whether that member goes on in the next one; not known after a loss.
    goes_on: Option<bool>,
    /// The group of that member, when it goes on and nothing of it is lost.
    group: Option<Group<'a>>,
    /// The part of the partition that the hole is in or ends, when nothing of it is lost.
    part: Option<Part>,
}

/// Members that go on in each other: a row of records, and what the markers say of it.
struct Group<'a> {
    /// The hole in front of it.
    hole: usize,
    kind: u64,
    /// How many records it has, and how long their bodies are together.
    records: u64,
    bodies: u64,
    content: Cow<'a, [u8]>,
}

/// A part of a partition: the model itself, or a family in it.
struct Part {
    /// The hole that it starts in.
    hole: usize,
    /// How many records it has of the kinds 101, 102 and 103: one of each for an element.
    records: [u64; 3],
}

impl<'a> Walk<'a> {
    /// Passes the hole in front of `after`, or at the end of the stream. `broken` says that it
    /// holds a member which is not whole.
    fn pass(&mut self, hole: &[u8], broken: bool, after: Option<Member<'a>>) {
        let ordered = self.tags.is_none_or(|tags| self.follow(hole, tags, after));
        if !ordered {
            self.part = None;
        }
        self.look.holes.push(Hole {
            size: hole.len(),
            lost: broken || hole.len() > LONGEST_HOLE || !ordered,
        });
        self.before = after.map(|member| member.size);
    }

    /// Follows the markers in a hole. False when they are out of order.
    fn follow(&mut self, hole: &[u8], tags: &Tags, after: Option<Member<'a>>) -> bool {
        let number = self.look.holes.len();
        let (goes_on, group) = (self.goes_on.take(), self.group.take());
        let Some(between) = between(hole, tags, self.before, after.map(|after| after.size)) else {
            return false;
        };
        let flags = between.front.as_ref().map_or(0, |front| front.flags);
        self.goes_on = Some(flags & 2 != 0);
        let joined = flags & 1 != 0;
        // Nothing stands between two members of a group but their own markers.
        if goes_on.is_some_and(|on| on != joined) || joined && between.more {
            return false;
        }
        if between.part {
            self.end_part();
            let (hole, records) = (number, [0; 3]);
            self.part = Some(Part { hole, records });
        }
        let (Some(front), Some(after)) = (between.front, after) else {
            return true;
        };
        let group = if joined {
            group
        } else {
            Some(Group {
                hole: number,
                kind: front.kind,
                records: 0,
                bodies: 0,
                content: Cow::Borrowed(&[]),
            })
        };
        // None: it goes on with what is lost.
        let Some(mut group) = group else {
            return true;
        };
        if group.kind != front.kind {
            return false;
        }
        group.records += u64::from(front.records);
        group.bodies += u64::from(front.bodies);
        if group.content.is_empty() {
            group.content = Cow::Borrowed(after.content);
        } else {
            group.content.to_mut().extend_from_slice(after.content);
        }
        if self.goes_on == Some(true) {
            self.group = Some(group);
        } else {
            self.end_group(&group);
        }
        true
    }

    fn end_group(&mut self, group: &Group) {
        let Some(id) = self.id else {
            return;
        };
        self.look.groups += 1;
        if !group.is_like_its_markers(id) {
            self.look.unlike.push(group.hole);
            self.part = None;
        } else if let Some(part) = &mut self.part {
            part.records[(group.kind - FIRST_KIND) as usize] += group.records;
        }
    }

    fn end_part(&mut self) {
        if let Some(part) = self.part.take() {
            let [first, second, third] = part.records;
            if first != second || second != third {
                self.look.unlike.push(part.hole);
            }
        }
    }
}

impl Group<'_> {
    /// Whether it has as many records as its markers say, with bodies of that length. Revit up to
    /// 2017 counts 4 bytes more for each.
    fn is_like_its_markers(&self, id: usize) -> bool {
        let header = match self.kind {
            FIRST_KIND => id + 4,
            102 | 103 => id + 8,
            _ => return false,
        };
        records(&self.content, header).is_some_and(|(records, bodies)| {
            let more = [bodies, bodies + 4 * records];
            records == self.records && more.contains(&self.bodies)
        })
    }
}

/// How many records `content` is, and how long their bodies are together. Each has a header that
/// ends with the length of its body, then the body, and the length once more.
fn records(content: &[u8], header: usize) -> Option<(u64, u64)> {
    let (mut records, mut bodies) = (0, 0);
    let mut content = Values(content);
    while !content.0.is_empty() {
        content.skip(header - 4)?;
        let length = content.u32()?;
        content.skip(length as usize)?;
        (content.u32()? == length).then_some(())?;
        records += 1;
        bodies += u64::from(length);
    }
    Some((records, bodies))
}

/// What the markers in a hole say.
struct Between {
    /// Whether a part of the partition starts in it, or the partition ends.
    part: bool,
    /// Whether there are more than those around the members.
    more: bool,
    /// The marker in front of the next member. None at the end of the partition.
    front: Option<Front>,
}

/// The marker in front of a member.
struct Front {
    /// 1: it goes on with the member before it. 2: the next one goes on with it.
    flags: u32,
    records: u32,
    bodies: u32,
    kind: u64,
}

/// Goes through the markers in a hole between a member of the length `before` and one of the length
/// `after`; the first hole has no member before it and the last none after it. None when a marker
/// is out of order.
fn between(
    hole: &[u8],
    tags: &Tags,
    before: Option<usize>,
    after: Option<usize>,
) -> Option<Between> {
    let mut hole = Values(hole);
    if let Some(length) = before {
        let fits = hole.u16()? == tags.behind && hole.u32()? as usize == length + KIND;
        fits.then_some(())?;
    } else {
        // The stream starts with two numbers.
        hole.skip(8)?;
    }
    let (mut part, mut more) = (false, false);
    loop {
        let tag = hole.u16()?;
        if tag == tags.front {
            let (flags, records) = (hole.u32()?, hole.u32()?);
            let (length, bodies) = (hole.u32()? as usize, hole.u32()?);
            if length > 0 {
                let front = Some(Front {
                    flags,
                    records,
                    bodies,
                    kind: hole.u64()?,
                });
                let fits = hole.0.is_empty() && after.map(|after| after + KIND) == Some(length);
                return (fits && flags >> 2 != 0).then_some(Between { part, more, front });
            }
            // One without a member ends a part of the partition.
            (flags == 0 && records == 0 && bodies == 0).then_some(())?;
        } else if tag == tags.part {
            part = true;
            match hole.u32()? {
                // The partition ends. What follows is not looked at.
                0 if hole.u32()? == u32::MAX => {
                    let front = None;
                    return after.is_none().then_some(Between { part, more, front });
                }
                0 => {}
                // The part has a key: its tag, a count and 16 bytes.
                u32::MAX if hole.u16()? == tags.key => hole.skip(4 + 16)?,
                _ => return None,
            }
        } else if Some(tag) == tags.signature {
            let length = hole.u32()? as usize;
            hole.skip(length)?;
            hole.text()?;
        } else {
            return None;
        }
        more = true;
    }
}

/// What is left of a row of values, all little-endian.
struct Values<'a>(&'a [u8]);

impl Values<'_> {
    fn skip(&mut self, length: usize) -> Option<()> {
        self.0 = self.0.get(length..)?;
        Some(())
    }

    /// Skips a text: how many 16-bit units it has, and these.
    fn text(&mut self) -> Option<()> {
        let units = self.u32()? as usize;
        self.skip(units.checked_mul(2)?)
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (value, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*value)
    }

    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
}
