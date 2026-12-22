//! Whether all of a Revit file's model can be read (v0.5.0, contract "Damage check").
//!
//! The streams that hold the model are rows of gzip members, each followed by its CRC-32 and its
//! length. rvt-rs passes over a member that it cannot read, and some of its readers give up at the
//! first one, all without a word. So a file that lost a block on its way would come out as a
//! smaller model, and nobody would know.

use rvt::compression::{
    find_gzip_offsets, is_checksum_paged_stream, prepare_stream_for_inflate, InflatedStream,
};
use rvt::RevitFile;

/// The longest hole (bytes) of a sound stream. 85 sample files have at most 220 bytes between two
/// members, 44 before the first and 988 after the last one.
const LONGEST_HOLE: usize = 4096;

/// What a look at one stream has found.
struct Look {
    name: String,
    /// The length of the stream without the checksums of its pages.
    size: usize,
    /// How many of its members are whole.
    whole: usize,
    /// How many bytes are where a member should be, and are none.
    lost: usize,
}

/// The damaged streams of the model, each with its note. rvt-rs keeps what it inflates here for
/// the export.
pub(crate) fn damaged_streams(file: &mut RevitFile) -> Vec<(String, String)> {
    let mut names = file.stream_names();
    names.retain(|name| is_checksum_paged_stream(name) && !name.starts_with("Partitions/"));
    names.extend(file.partition_stream_names());
    let looks: Vec<Look> = names
        .into_iter()
        .filter_map(|name| look_at(file, name))
        .collect();
    // Another program than Revit may leave the checksums out; then there is nothing to go by.
    if looks.iter().all(|look| look.whole == 0) {
        return Vec::new();
    }
    looks
        .into_iter()
        .filter(|look| look.lost > 0)
        .map(
            |Look {
                 name, size, lost, ..
             }| {
                let note = format!(
                "{name} is damaged: {lost} of its {size} bytes cannot be read, so elements may be \
                 missing or wrong"
            );
                (name, note)
            },
        )
        .collect()
}

/// Looks for the members of a stream. None when rvt-rs cannot read the stream at all, which it
/// reports itself.
fn look_at(file: &mut RevitFile, name: String) -> Option<Look> {
    let stored = file.read_stream(&name).ok()?;
    let data = prepare_stream_for_inflate(&name, &stored).into_owned();
    drop(stored);
    let members = file.inflated_partition(&name).ok()?;
    let (mut end, mut whole, mut lost) = (0, 0, 0);
    // Whether a member that is not whole starts after `end`.
    let mut broken = false;
    for start in find_gzip_offsets(&data) {
        // What starts inside of a member stands there by chance.
        if start < end {
            continue;
        }
        let Some(length) = whole_member(&members, &data, start) else {
            broken = true;
            continue;
        };
        if broken || start - end > LONGEST_HOLE {
            lost += start - end;
        }
        end = start + length;
        whole += 1;
        broken = false;
    }
    let rest = data.len() - end;
    if broken || rest > LONGEST_HOLE {
        lost += rest;
    }
    Some(Look {
        name,
        size: data.len(),
        whole,
        lost,
    })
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
