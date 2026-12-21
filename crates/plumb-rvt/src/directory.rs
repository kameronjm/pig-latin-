//! The CFB directory check of plumb-rvt (contract v0.4.2, "Directory check (v0.4.2)").
//!
//! It only reads the bytes of a compound file. It follows the FAT and DIFAT chains the way the
//! `cfb` crate 0.16.0 does when rvt-rs opens a file (permissive validation), finds the allocated
//! directory entries that the root cannot reach, and finds the reachable streams that declare
//! more bytes than the file has. It uses std only, has no unsafe code and never panics: every
//! read goes through `get`, every arithmetic step is checked, and every loop visits each sector
//! or directory entry at most once.

/// Length of the compound file header.
const HEADER_LEN: usize = 512;
/// Number of FAT sector words in the header (the first DIFAT, MS-CFB 2.2).
const DIFAT_IN_HEADER: usize = 109;
/// Length of one directory entry (MS-CFB 2.6.1).
const DIR_ENTRY_LEN: usize = 128;
/// "No stream" in a directory entry's link words.
const NO_STREAM: u32 = 0xFFFF_FFFF;
/// End of a sector chain in the FAT, or of the DIFAT chain.
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
/// A free sector: in the FAT it is unused, in a DIFAT list it is padding.
const FREE_SECTOR: u32 = 0xFFFF_FFFF;
/// The largest regular sector number (MS-CFB MAXREGSECT); larger words are markers.
const MAX_REGULAR_SECTOR: u32 = 0xFFFF_FFFA;
/// Object type of the root entry.
const ROOT_TYPE: u8 = 5;
/// Object type of a storage.
const STORAGE_TYPE: u8 = 1;
/// Object type of a stream.
const STREAM_TYPE: u8 = 2;

/// The directory notes of `bytes`, in entry-id order (contract v0.4.2, notes (d)).
///
/// An empty Vec when the directory is sound. When the check cannot run, the Vec holds exactly
/// one note: `the CFB directory could not be checked for unreachable entries: <reason>`.
pub(crate) fn directory_notes(bytes: &[u8]) -> Vec<String> {
    match check(bytes) {
        Ok(notes) => notes,
        Err(reason) => vec![format!(
            "the CFB directory could not be checked for unreachable entries: {reason}"
        )],
    }
}

/// The notes of a check that ran, or the reason it could not run.
fn check(bytes: &[u8]) -> Result<Vec<String>, String> {
    let header = bytes
        .get(..HEADER_LEN)
        .ok_or_else(|| "the file is shorter than its 512-byte header".to_string())?;
    let shift = u32::from(le_u16(header, 0x1E).unwrap_or(0));
    if shift != 9 && shift != 12 {
        return Err(format!("the sector shift is {shift}, not 9 or 12"));
    }
    let sector_len = 1usize << shift;
    let len = bytes.len();
    // cfb counts the sectors after the header as ceil(length / sector length) - 1.
    let sectors = len.saturating_add(sector_len - 1) / sector_len;
    let file = File {
        bytes,
        sector_len,
        sectors: sectors.saturating_sub(1),
    };

    // The FAT sectors: the 109 header words, then the words of each DIFAT sector before its last
    // word, which is the next DIFAT sector. cfb stops reading the header's words at the first free
    // word, so every header word after it counts as free.
    let mut fat_sectors: Vec<u32> = (0..DIFAT_IN_HEADER)
        .map(|i| le_u32(header, 0x4C + 4 * i).unwrap_or(FREE_SECTOR))
        .take_while(|&word| word != FREE_SECTOR)
        .collect();
    fat_sectors.resize(DIFAT_IN_HEADER, FREE_SECTOR);
    let per_difat = sector_len / 4 - 1;
    let mut seen_difat = vec![false; file.sectors];
    let mut difat = le_u32(header, 0x44).unwrap_or(END_OF_CHAIN);
    while difat != END_OF_CHAIN && difat != FREE_SECTOR {
        let index = file.index(difat)?;
        if !first_visit(&mut seen_difat, index) {
            return Err("the DIFAT chain loops".to_string());
        }
        let data = file.sector(difat)?;
        for i in 0..per_difat {
            fat_sectors.push(le_u32(data, 4 * i).unwrap_or(FREE_SECTOR));
        }
        difat = le_u32(data, 4 * per_difat).unwrap_or(END_OF_CHAIN);
    }
    while fat_sectors.last() == Some(&FREE_SECTOR) {
        fat_sectors.pop();
    }
    // Every FAT sector is read whole, as cfb does when it opens the file.
    for &fat_sector in &fat_sectors {
        file.sector(fat_sector)?;
    }

    // The FAT word of a sector: the sectors beyond the listed FAT sectors are free. A word that
    // names a regular sector beyond the end of the file ends the chain, as cfb makes it when it
    // opens the file.
    let fat_word = |sector: u32| -> Result<u32, String> {
        let index = file.index(sector)?;
        let per_fat = sector_len / 4;
        let word = match fat_sectors.get(index / per_fat) {
            None => FREE_SECTOR,
            Some(&fat_sector) => {
                let data = file.sector(fat_sector)?;
                le_u32(data, 4 * (index % per_fat)).unwrap_or(FREE_SECTOR)
            }
        };
        if word <= MAX_REGULAR_SECTOR && file.index(word).is_err() {
            return Ok(END_OF_CHAIN);
        }
        Ok(word)
    };

    // The directory: the chain of its sectors, each read whole.
    let first = le_u32(header, 0x30).unwrap_or(END_OF_CHAIN);
    if first == END_OF_CHAIN {
        return Err("the directory has no sectors".to_string());
    }
    let mut seen_dir = vec![false; file.sectors];
    let mut dir: Vec<&[u8]> = Vec::new();
    let mut sector = first;
    loop {
        let index = file.index(sector)?;
        if !first_visit(&mut seen_dir, index) {
            return Err("the FAT chain of the directory loops".to_string());
        }
        dir.push(file.sector(sector)?);
        sector = fat_word(sector)?;
        if sector == END_OF_CHAIN {
            break;
        }
    }

    let per_dir = sector_len / DIR_ENTRY_LEN;
    let count = dir.len().saturating_mul(per_dir);
    let entry = |id: usize| -> Option<&[u8]> {
        let data: &[u8] = dir.get(id / per_dir).copied()?;
        let at = (id % per_dir) * DIR_ENTRY_LEN;
        let end = at.checked_add(DIR_ENTRY_LEN)?;
        data.get(at..end)
    };

    let root = entry(0).ok_or_else(|| "the directory has no root entry".to_string())?;
    let root_type = byte(root, 0x42);
    if root_type != ROOT_TYPE {
        return Err(format!(
            "entry 0 is not the root entry (object type {root_type})"
        ));
    }

    // The reachable entries: from the root's child word, following left, right and child words
    // of each visited entry. A link that is no entry of the directory is no link.
    let mut reachable = vec![false; count];
    if let Some(root_seen) = reachable.first_mut() {
        *root_seen = true;
    }
    let mut pending: Vec<u32> = vec![le_u32(root, 0x4C).unwrap_or(NO_STREAM)];
    while let Some(id) = pending.pop() {
        let index = match usize::try_from(id) {
            Ok(index) if index < count => index,
            _ => continue,
        };
        match reachable.get_mut(index) {
            Some(seen) if !*seen => *seen = true,
            _ => continue,
        }
        let Some(e) = entry(index) else {
            continue;
        };
        pending.extend(
            [le_u32(e, 0x44), le_u32(e, 0x48), le_u32(e, 0x4C)]
                .into_iter()
                .flatten(),
        );
    }

    // The findings, in entry-id order, at most one per entry.
    let mut notes = Vec::new();
    for id in 1..count {
        let Some(e) = entry(id) else {
            continue;
        };
        let kind = byte(e, 0x42);
        if kind == 0 {
            continue;
        }
        let is_reachable = reachable.get(id).copied().unwrap_or(false);
        if !is_reachable {
            let kind_text = match kind {
                STORAGE_TYPE => "storage".to_string(),
                STREAM_TYPE => "stream".to_string(),
                other => format!("object type {other}"),
            };
            notes.push(format!(
                "directory entry {id} {name:?} ({kind_text}) is allocated but not reachable from the root entry, so it is not read",
                name = entry_name(e),
            ));
        } else if kind == STREAM_TYPE {
            // Only the low 32 bits of the size count in a file with sector shift 9 (MS-CFB 2.6.3).
            let raw = le_u64(e, 0x78).unwrap_or(0);
            let size = if shift == 9 { raw & 0xFFFF_FFFF } else { raw };
            if size > len as u64 {
                notes.push(format!(
                    "directory entry {id} {name:?} (stream) declares {size} bytes, more than the file's {len} bytes, so the directory entry is corrupt and the stream is not read",
                    name = entry_name(e),
                ));
            }
        }
    }
    Ok(notes)
}

/// The sectors of a file as the check reads them: a sector is in the file when its number is
/// below the count cfb gives, and it is read whole only when all of its bytes are present.
struct File<'a> {
    bytes: &'a [u8],
    sector_len: usize,
    sectors: usize,
}

impl<'a> File<'a> {
    /// The number of `sector` as an index, when it is a sector of the file.
    fn index(&self, sector: u32) -> Result<usize, String> {
        usize::try_from(sector)
            .ok()
            .filter(|&n| n < self.sectors)
            .ok_or_else(|| beyond(sector))
    }

    /// All the bytes of `sector`.
    fn sector(&self, sector: u32) -> Result<&'a [u8], String> {
        let index = self.index(sector)?;
        let start = index
            .checked_add(1)
            .and_then(|n| n.checked_mul(self.sector_len))
            .ok_or_else(|| beyond(sector))?;
        let end = start
            .checked_add(self.sector_len)
            .ok_or_else(|| beyond(sector))?;
        let bytes: &'a [u8] = self.bytes;
        bytes.get(start..end).ok_or_else(|| beyond(sector))
    }
}

/// The reason a sector number is not a sector that can be read.
fn beyond(sector: u32) -> String {
    format!("sector {sector} is beyond the end of the file")
}

/// Marks `index` as visited; false when it was visited before.
fn first_visit(seen: &mut [bool], index: usize) -> bool {
    match seen.get_mut(index) {
        Some(flag) => !std::mem::replace(flag, true),
        None => false,
    }
}

/// The name of a directory entry: its first `len / 2 - 1` UTF-16LE units, where `len` is the
/// word at 0x40 (the length in bytes with the terminating NUL) capped at 64. Like cfb, it does
/// not stop at an earlier NUL.
fn entry_name(e: &[u8]) -> String {
    let len = usize::from(le_u16(e, 0x40).unwrap_or(0)).min(64);
    let units = (len / 2).saturating_sub(1);
    let units: Vec<u16> = (0..units).filter_map(|i| le_u16(e, 2 * i)).collect();
    String::from_utf16_lossy(&units)
}

fn byte(b: &[u8], at: usize) -> u8 {
    b.get(at).copied().unwrap_or(0)
}

fn le_u16(b: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    let raw: [u8; 2] = b.get(at..end)?.try_into().ok()?;
    Some(u16::from_le_bytes(raw))
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let raw: [u8; 4] = b.get(at..end)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw))
}

fn le_u64(b: &[u8], at: usize) -> Option<u64> {
    let end = at.checked_add(8)?;
    let raw: [u8; 8] = b.get(at..end)?.try_into().ok()?;
    Some(u64::from_le_bytes(raw))
}

#[cfg(test)]
mod tests {
    use super::directory_notes;

    const FREE: u32 = 0xFFFF_FFFF;
    const END: u32 = 0xFFFF_FFFE;
    /// Byte offset of directory entry 0: the directory is file sector 1.
    const DIR: usize = 1024;

    fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
        bytes[at..at + value.len()].copy_from_slice(value);
    }

    /// Writes directory entry `id` of the 1536-byte test file.
    #[allow(clippy::too_many_arguments)]
    fn set_entry(
        bytes: &mut [u8],
        id: usize,
        kind: u8,
        name: &str,
        left: u32,
        right: u32,
        child: u32,
        size: u64,
    ) {
        let at = DIR + 128 * id;
        let mut units: Vec<u8> = name.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        units.extend([0u8, 0u8]);
        put(bytes, at, &units);
        put(bytes, at + 0x40, &(units.len() as u16).to_le_bytes());
        bytes[at + 0x42] = kind;
        put(bytes, at + 0x44, &left.to_le_bytes());
        put(bytes, at + 0x48, &right.to_le_bytes());
        put(bytes, at + 0x4C, &child.to_le_bytes());
        put(bytes, at + 0x78, &size.to_le_bytes());
    }

    /// A 1536-byte file with sector shift 9: the header, FAT sector 0 (at 512) whose words 0
    /// and 1 are the FAT sector and the end of the directory chain, and directory sector 1 (at
    /// 1024) with the root (child 1), "Latest" (stream, size 4, right sibling 2), "Lost" (stream,
    /// reached as the right sibling of "Latest") and a free entry.
    fn sound() -> Vec<u8> {
        let mut b = vec![0u8; 1536];
        put(&mut b, 0x1E, &9u16.to_le_bytes());
        put(&mut b, 0x2C, &1u32.to_le_bytes());
        put(&mut b, 0x30, &1u32.to_le_bytes());
        put(&mut b, 0x44, &END.to_le_bytes());
        put(&mut b, 0x4C, &0u32.to_le_bytes());
        for i in 1..109 {
            put(&mut b, 0x4C + 4 * i, &FREE.to_le_bytes());
        }
        for i in 0..128 {
            put(&mut b, 512 + 4 * i, &FREE.to_le_bytes());
        }
        put(&mut b, 512, &0xFFFF_FFFDu32.to_le_bytes());
        put(&mut b, 516, &END.to_le_bytes());
        set_entry(&mut b, 0, 5, "Root Entry", FREE, FREE, 1, 0);
        set_entry(&mut b, 1, 2, "Latest", FREE, 2, FREE, 4);
        set_entry(&mut b, 2, 2, "Lost", FREE, FREE, FREE, 0);
        b
    }

    #[test]
    fn a_sound_directory_has_no_notes() {
        assert!(directory_notes(&sound()).is_empty());
    }

    #[test]
    fn an_unreachable_stream_gets_one_note() {
        let mut b = sound();
        // Entry 1 no longer links to entry 2, so "Lost" is allocated but unreachable.
        put(&mut b, DIR + 128 + 0x48, &FREE.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                r#"directory entry 2 "Lost" (stream) is allocated but not reachable from the root entry, so it is not read"#
                    .to_string()
            ]
        );
    }

    #[test]
    fn an_unreachable_storage_and_an_odd_type_name_their_kind() {
        let mut b = sound();
        put(&mut b, DIR + 128 + 0x48, &FREE.to_le_bytes());
        set_entry(&mut b, 2, 1, "Global", FREE, FREE, FREE, 0);
        set_entry(&mut b, 3, 4, "Odd", FREE, FREE, FREE, 0);
        assert_eq!(
            directory_notes(&b),
            vec![
                r#"directory entry 2 "Global" (storage) is allocated but not reachable from the root entry, so it is not read"#
                    .to_string(),
                r#"directory entry 3 "Odd" (object type 4) is allocated but not reachable from the root entry, so it is not read"#
                    .to_string(),
            ]
        );
    }

    #[test]
    fn an_oversized_reachable_stream_gets_one_note() {
        let mut b = sound();
        put(&mut b, DIR + 128 + 0x78, &0xFFFF_FFFFu64.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                r#"directory entry 1 "Latest" (stream) declares 4294967295 bytes, more than the file's 1536 bytes, so the directory entry is corrupt and the stream is not read"#
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_shift_9_size_counts_only_its_low_32_bits() {
        let mut b = sound();
        // High bits set, low 32 bits 16: not larger than the file, so no note.
        put(
            &mut b,
            DIR + 128 + 0x78,
            &0x0000_0001_0000_0010u64.to_le_bytes(),
        );
        assert!(directory_notes(&b).is_empty());
    }

    #[test]
    fn a_short_file_cannot_be_checked() {
        assert_eq!(
            directory_notes(&[0u8; 100]),
            vec![
                "the CFB directory could not be checked for unreachable entries: the file is shorter than its 512-byte header"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_sector_shift_other_than_9_or_12_cannot_be_checked() {
        let mut b = sound();
        put(&mut b, 0x1E, &7u16.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: the sector shift is 7, not 9 or 12"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_directory_sector_beyond_the_file_cannot_be_checked() {
        let mut b = sound();
        put(&mut b, 0x30, &5u32.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: sector 5 is beyond the end of the file"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_directory_without_sectors_cannot_be_checked() {
        let mut b = sound();
        put(&mut b, 0x30, &END.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: the directory has no sectors"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_directory_entry_0_that_is_not_the_root_cannot_be_checked() {
        let mut b = sound();
        b[DIR + 0x42] = 2;
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: entry 0 is not the root entry (object type 2)"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_looping_fat_chain_of_the_directory_cannot_be_checked() {
        let mut b = sound();
        // FAT word 1 points at sector 1 itself.
        put(&mut b, 516, &1u32.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: the FAT chain of the directory loops"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_fat_word_naming_a_sector_beyond_the_file_ends_the_chain_as_in_cfb() {
        let mut b = sound();
        // FAT word 1 (the directory sector) names sector 7 of a 2-sector file: cfb ends the chain.
        put(&mut b, 516, &7u32.to_le_bytes());
        assert!(directory_notes(&b).is_empty());
        put(&mut b, 516, &0xFFFF_FFFAu32.to_le_bytes());
        assert!(directory_notes(&b).is_empty());
    }

    #[test]
    fn a_free_word_in_the_directory_chain_cannot_be_checked() {
        let mut b = sound();
        put(&mut b, 516, &FREE.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: sector 4294967295 is beyond the end of the file"
                    .to_string()
            ]
        );
    }

    #[test]
    fn header_difat_words_after_the_first_free_word_are_ignored_as_in_cfb() {
        let mut b = sound();
        // A stale word after the padding names a sector beyond the file; cfb never reads it.
        put(&mut b, 0x4C + 4 * 13, &0x7FFF_FFFFu32.to_le_bytes());
        assert!(directory_notes(&b).is_empty());
    }

    #[test]
    fn a_difat_sector_after_a_short_header_list_cannot_be_checked() {
        let mut b = sound();
        // Sector 2 is a DIFAT sector listing FAT sector 0 again. The header list stops at its
        // first free word, so the free words between it and the DIFAT sector's word are FAT
        // sectors that do not exist (cfb refuses this file as well).
        b.resize(2048, 0);
        for i in 0..128 {
            put(&mut b, 1536 + 4 * i, &FREE.to_le_bytes());
        }
        put(&mut b, 1536, &0u32.to_le_bytes());
        put(&mut b, 1536 + 508, &END.to_le_bytes());
        put(&mut b, 0x44, &2u32.to_le_bytes());
        put(&mut b, 0x48, &1u32.to_le_bytes());
        put(&mut b, 520, &0xFFFF_FFFCu32.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: sector 4294967295 is beyond the end of the file"
                    .to_string()
            ]
        );
    }

    #[test]
    fn a_looping_difat_chain_cannot_be_checked() {
        let mut b = sound();
        // The first DIFAT sector is sector 0, whose last word (at 508 of the sector) is the next
        // DIFAT sector: 0 again.
        put(&mut b, 0x44, &0u32.to_le_bytes());
        put(&mut b, 512 + 508, &0u32.to_le_bytes());
        assert_eq!(
            directory_notes(&b),
            vec![
                "the CFB directory could not be checked for unreachable entries: the DIFAT chain loops"
                    .to_string()
            ]
        );
    }
}
