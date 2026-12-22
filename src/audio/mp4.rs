//! Checking MP4 files before they are decoded.

use std::io::{self, Read, Seek, SeekFrom};

/// The boxes that lead to the tables. Their content is a list of boxes.
const CONTAINERS: [&[u8; 4]; 5] = [b"moov", b"trak", b"mdia", b"minf", b"stbl"];

/// Whether no table of an MP4 file claims to be larger than the whole `file`, which has `size`
/// bytes. Other files are accepted too. Afterwards, `file` is at its start.
///
/// The decoding library reserves memory for as many entries as a table claims to have, and the
/// program is aborted when there is not so much.
///
/// # Errors
/// Returns the error of the system when the file cannot be read.
pub(super) fn has_possible_tables(file: &mut (impl Read + Seek), size: u64) -> io::Result<bool> {
    let mut start = 0;
    while start + 8 <= size {
        file.seek(SeekFrom::Start(start))?;
        // The largest part that is needed: both sizes, the name and the head of a table.
        let mut head = Vec::new();
        file.by_ref().take(28).read_to_end(&mut head)?;
        let Some((name, length, content)) = split_box(&head) else {
            break;
        };
        if table_size(name, content).is_some_and(|table| table > size) {
            return Ok(false);
        }
        // The boxes in a container follow each other, and then comes the one after the container.
        start = if CONTAINERS.contains(&name) {
            start + (head.len() - content.len()) as u64
        } else {
            start.saturating_add(length)
        };
    }
    file.rewind()?;
    Ok(true)
}

/// Returns the name, the length and the start of the content of the box that begins with `head`,
/// or `None` when it is the last one or none at all.
fn split_box(head: &[u8]) -> Option<(&[u8; 4], u64, &[u8])> {
    let (length, rest) = head.split_first_chunk()?;
    let (name, rest) = rest.split_first_chunk()?;
    match u32::from_be_bytes(*length) {
        1 => {
            let (length, rest) = rest.split_first_chunk()?;
            let length = u64::from_be_bytes(*length);
            (length >= 16).then_some((name, length, rest))
        }
        length => (length >= 8).then_some((name, length.into(), rest)),
    }
}

/// Returns how many bytes the entries of a table take, or `None` when the box is none.
fn table_size(name: &[u8; 4], content: &[u8]) -> Option<u64> {
    let (count_at, entry_size) = table_layout(name)?;
    let number = |at: usize| Some(u32::from_be_bytes(*content.get(at..)?.first_chunk()?));
    // With a size for all entries there are no others.
    if name == b"stsz" && number(4)? != 0 {
        return None;
    }
    Some(u64::from(number(count_at)?) * entry_size)
}

/// Returns where a table has the number of its entries, and the bytes of one entry.
fn table_layout(name: &[u8; 4]) -> Option<(usize, u64)> {
    match name {
        b"stco" => Some((4, 4)),
        b"stts" | b"co64" => Some((4, 8)),
        b"stsc" => Some((4, 12)),
        b"stsz" => Some((8, 4)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    const FILE: &[u8] = include_bytes!("../../tests/audio/tone.m4a");

    fn check(content: &[u8]) -> bool {
        has_possible_tables(&mut Cursor::new(content), content.len() as u64).unwrap()
    }

    #[test]
    fn fr_13_table_that_is_larger_than_the_file_is_refused() {
        assert!(check(FILE));
        for (name, count_at) in [(b"stsz", 12), (b"stts", 8), (b"stsc", 8), (b"stco", 8)] {
            let mut content = FILE.to_vec();
            let table = content.windows(4).position(|w| w == name).unwrap();
            content[table + count_at] = 255;
            assert!(!check(&content), "{name:?}");
        }
    }

    /// A box whose length is given in 64 bits.
    fn long_box(name: &[u8; 4], length: u64, content: &[u8]) -> Vec<u8> {
        [&[0, 0, 0, 1], &name[..], &length.to_be_bytes(), content].concat()
    }

    /// A `stco` table with 255 entries, which is larger than the files of these tests.
    const HUGE_TABLE: &[u8] = b"\0\0\0\x10stco\0\0\0\0\0\0\0\xff";

    #[test]
    fn fr_13_table_behind_or_in_a_box_with_a_64_bit_length_is_found() {
        let skipped = long_box(b"free", 20, b"free");
        assert!(check(&skipped));
        assert!(!check(&[&skipped, HUGE_TABLE].concat()));
        assert!(!check(&long_box(b"moov", 32, HUGE_TABLE)));
    }

    /// The length includes the 16 bytes of the head, so a smaller one is damaged.
    #[test]
    fn fr_13_too_small_64_bit_length_ends_the_search() {
        for length in [0, 15] {
            assert!(check(&long_box(b"moov", length, HUGE_TABLE)), "{length}");
        }
        assert!(check(b"\0\0\0\x01moov"));
    }

    #[test]
    fn fr_13_other_files_are_not_refused() {
        for content in [&b""[..], b"text", &[0; 100], &[255; 100]] {
            assert!(check(content), "{content:?}");
        }
        assert!(check(include_bytes!("../../tests/audio/tone.mp3")));
    }
}
