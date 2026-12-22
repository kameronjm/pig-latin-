//! Whether all of a Revit file's model can be read (v0.5.0, contract "Damage check").
//!
//! The streams that hold the model are rows of gzip members, each followed by its CRC-32 and its
//! length. rvt-rs passes over a member that it cannot read, and some of its readers give up at the
//! first one, all without a word. So a file that lost a block on its way would come out as a
//! smaller model, and nobody would know.
//!
//! In a partition, markers stand between the members, each a 16-bit tag and its values. The one in
//! front of a member gives the member's length, and the one behind it repeats that. So a member is
//! missed also when nothing of it is left that could be known for one. rvt-rs describes the markers
//! in its `research::native_segments`, whose readers stop at the first that is out of order.

use rvt::compression::{
    find_gzip_offsets, is_checksum_paged_stream, prepare_stream_for_inflate, InflatedStream,
};
use rvt::{Error, RevitFile};
use std::collections::BTreeMap;

/// The longest hole (bytes) of a sound stream. 85 sample files have at most 220 bytes between two
/// members, 44 before the first and 988 after the last one.
const LONGEST_HOLE: usize = 4096;

/// The length of the marker in front of a member: its tag, flags, a count, the length of what
/// follows from its last value on, the length of the content, and what kind of data it is.
const IN_FRONT: usize = 2 + 4 * 4 + 8;

/// How much more than its member the length in the markers counts: the last value of the marker.
const KIND: usize = 8;

/// The tags of the markers around a member. They are the same in a whole file, and others in each
/// release of Revit.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Tags {
    front: u16,
    behind: u16,
}

/// What a look at one stream has found.
struct Look {
    name: String,
    /// The stream without the checksums of its pages.
    data: Vec<u8>,
    /// Where its whole members start and end.
    whole: Vec<(usize, usize)>,
    /// Which of the holes before, between and after them hold a member that is not whole.
    broken: Vec<bool>,
}

/// The damaged streams of the model, each with its note. rvt-rs keeps what it inflates here for
/// the export.
pub(crate) fn damaged_streams(file: &mut RevitFile) -> Vec<(String, String)> {
    let mut names = file.stream_names();
    names.retain(|name| is_checksum_paged_stream(name) && !name.starts_with("Partitions/"));
    names.extend(file.partition_stream_names());
    let mut damaged = Vec::new();
    let mut looks = Vec::new();
    for name in names {
        match look_at(file, &name) {
            Ok(look) => looks.extend(look),
            Err(()) => damaged.push((name, "it cannot be read".to_string())),
        }
    }
    let tags = most(looks.iter().flat_map(Look::tags));
    // Another program than Revit may leave the checksums out; then there is nothing to go by.
    if looks.iter().any(|look| !look.whole.is_empty()) {
        for look in looks {
            let (lost, size) = (look.lost(tags), look.data.len());
            if lost > 0 {
                let what = format!("{lost} of its {size} bytes cannot be read");
                damaged.push((look.name, what));
            }
        }
    }
    let note = |(name, what): (String, String)| {
        let note = format!("{name} is damaged: {what}, so elements may be missing or wrong");
        (name, note)
    };
    damaged.into_iter().map(note).collect()
}

/// The tags that most members have around them. One that is damaged must not speak for all.
fn most(tags: impl Iterator<Item = Tags>) -> Option<Tags> {
    let mut counts: BTreeMap<Tags, usize> = BTreeMap::new();
    for tags in tags {
        *counts.entry(tags).or_default() += 1;
    }
    let most = counts.into_iter().max_by_key(|&(_, count)| count);
    most.map(|(tags, _)| tags)
}

/// Looks for the members of a stream. `Err` when the file has not all of it, and None when a limit
/// keeps rvt-rs from reading it, which it reports itself.
fn look_at(file: &mut RevitFile, name: &str) -> Result<Option<Look>, ()> {
    let stored = match file.read_stream(name) {
        Ok(stored) => stored,
        Err(Error::TooLarge { .. }) => return Ok(None),
        Err(_) => return Err(()),
    };
    let data = prepare_stream_for_inflate(name, &stored).into_owned();
    drop(stored);
    let Ok(members) = file.inflated_partition(name) else {
        return Ok(None);
    };
    let (mut whole, mut broken) = (Vec::new(), vec![false]);
    let mut end = 0;
    for start in find_gzip_offsets(&data) {
        // What starts inside of a member stands there by chance.
        if start < end {
            continue;
        }
        if let Some(length) = whole_member(&members, &data, start) {
            end = start + length;
            whole.push((start, end));
            broken.push(false);
        } else if let Some(hole) = broken.last_mut() {
            *hole = true;
        }
    }
    Ok(Some(Look {
        name: name.to_string(),
        data,
        whole,
        broken,
    }))
}

/// The length of the member at `start` with the 8 bytes that follow it, when these are its CRC-32
/// and its length.
fn whole_member(members: &InflatedStream, data: &[u8], start: usize) -> Option<usize> {
    let (content, length) = members.member_at(start)?;
    let trailer = data.get(start + length..start + length + 8)?;
    let crc = crc32fast::hash(content).to_le_bytes();
    let size = (content.len() as u32).to_le_bytes();
    (trailer[..4] == crc && trailer[4..] == size).then_some(length + 8)
}

impl Look {
    fn is_partition(&self) -> bool {
        self.name.starts_with("Partitions/")
    }

    /// The tags around each member of a partition that has its length in both markers.
    fn tags(&self) -> impl Iterator<Item = Tags> + '_ {
        let whole = self.whole.iter().filter(|_| self.is_partition());
        whole.filter_map(|&(start, end)| {
            let mut front = Markers(self.data.get(start.checked_sub(IN_FRONT)?..start)?);
            let mut behind = Markers(self.data.get(end..)?);
            let tags = Tags {
                front: front.u16()?,
                behind: behind.u16()?,
            };
            // The flags and the count come before the length.
            front.skip(4 + 4)?;
            let length = end - start + KIND;
            let fits = front.u32()? as usize == length && behind.u32()? as usize == length;
            fits.then_some(tags)
        })
    }

    /// How many bytes of the stream are lost: the holes that hold a member which is not whole, that
    /// are too long, or whose markers are out of order, and all of a stream without a whole member.
    fn lost(&self, tags: Option<Tags>) -> usize {
        if self.whole.is_empty() {
            return self.data.len();
        }
        let tags = tags.filter(|_| self.is_partition());
        let mut lost = 0;
        // Whether the member before the hole goes on in the next one; not known after a loss.
        let mut goes_on = Some(false);
        for (i, &broken) in self.broken.iter().enumerate() {
            let before = i.checked_sub(1).and_then(|i| self.whole.get(i));
            let after = self.whole.get(i);
            let from = before.map_or(0, |&(_, end)| end);
            let to = after.map_or(self.data.len(), |&(start, _)| start);
            let hole = self.data.get(from..to).unwrap_or_default();
            let length = |member: Option<&(usize, usize)>| member.map(|&(start, end)| end - start);
            let flags = tags.map(|tags| in_order(hole, tags, length(before), length(after)));
            let unlike = |flags: u32| goes_on.is_some_and(|on| on != (flags & 1 != 0));
            let disordered = flags.is_some_and(|flags| flags.is_none_or(unlike));
            goes_on = flags.flatten().map(|flags| flags & 2 != 0);
            if broken || hole.len() > LONGEST_HOLE || disordered {
                lost += hole.len();
            }
        }
        lost
    }
}

/// Goes through the markers in a hole between a member of the length `before` and one of the length
/// `after`; the first hole has no member before it and the last none after it. The result is the
/// flags of the marker in front of the next member (1: it goes on with the one before, 2: the one
/// after goes on with it), 0 at the end of the stream, and None when a marker is out of order.
fn in_order(hole: &[u8], tags: Tags, before: Option<usize>, after: Option<usize>) -> Option<u32> {
    let mut markers = Markers(hole);
    if let Some(length) = before {
        let fits = markers.u16()? == tags.behind && markers.u32()? as usize == length + KIND;
        fits.then_some(())?;
    } else {
        // The stream starts with two numbers.
        markers.skip(8)?;
    }
    loop {
        if markers.u16()? == tags.front {
            let (flags, count) = (markers.u32()?, markers.u32()?);
            let (length, content) = (markers.u32()? as usize, markers.u32()?);
            if length > 0 {
                markers.skip(KIND)?;
                let fits = markers.0.is_empty() && after.map(|after| after + KIND) == Some(length);
                return (fits && flags >> 2 != 0).then_some(flags);
            }
            // One without a member ends a part of the partition.
            (flags == 0 && count == 0 && content == 0).then_some(())?;
        } else {
            match markers.u32()? {
                // A part of the partition starts, or the partition ends.
                0 if markers.u32()? == u32::MAX => return after.is_none().then_some(0),
                0 => {}
                // A part with a key: its tag, a count and 16 bytes.
                u32::MAX => markers.skip(2 + 4 + 16)?,
                // A signature: so many bytes, and a text of 16-bit units.
                length => {
                    markers.skip(length as usize)?;
                    let units = markers.u32()? as usize;
                    markers.skip(units.checked_mul(2)?)?;
                }
            }
        }
    }
}

/// What is left of a row of markers.
struct Markers<'a>(&'a [u8]);

impl Markers<'_> {
    fn skip(&mut self, length: usize) -> Option<()> {
        self.0 = self.0.get(length..)?;
        Some(())
    }

    fn u16(&mut self) -> Option<u16> {
        let (value, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u16::from_le_bytes(*value))
    }

    fn u32(&mut self) -> Option<u32> {
        let (value, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u32::from_le_bytes(*value))
    }
}
