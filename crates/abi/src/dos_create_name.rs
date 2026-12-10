// SPDX-License-Identifier: GPL-2.0-only
//! Conservative root-file 8.3 subset for the exFAT write rehearsal.

pub const MAX_CREATE_BYTES: usize = 16 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CreateName {
    pub ascii: [u8; 12],
    pub fcb: [u8; 11],
    pub len: usize,
}

pub fn parse(input: &[u8]) -> Option<CreateName> {
    let dot = input.iter().position(|&b| b == b'.').unwrap_or(input.len());
    if !(1..=8).contains(&dot) || input.len() > 12 { return None; }
    let ext = input.get(dot + 1..).unwrap_or_default();
    if (dot < input.len() && ext.is_empty()) || ext.len() > 3 { return None; }
    let mut name = CreateName { ascii: [0; 12], fcb: [b' '; 11], len: input.len() };
    for (i, &c) in input.iter().enumerate() {
        let c = c.to_ascii_uppercase();
        if i == dot && c == b'.' { name.ascii[i] = c; continue; }
        if !matches!(c, b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_') { return None; }
        name.ascii[i] = c;
        name.fcb[if i < dot { i } else { 8 + i - dot - 1 }] = c;
    }
    let stem = &name.ascii[..dot];
    if matches!(stem, b"CON" | b"PRN" | b"AUX" | b"NUL" | b"CLOCK")
        || (stem.len() == 4 && (stem.starts_with(b"COM") || stem.starts_with(b"LPT"))
            && stem[3].is_ascii_digit())
    { return None; }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conservative_short_names() {
        let name = parse(b"Game_01.sAv").unwrap();
        assert_eq!(&name.ascii[..name.len], b"GAME_01.SAV");
        assert_eq!(&name.fcb, b"GAME_01 SAV");
        assert!(parse(b"LIMITS88.XYZ").is_some());
        assert!(parse(b"README").is_some());
        for bad in [b"".as_slice(), b".EXE", b"END.", b"X..A", b"A\\B", b"A/B", b"C:TEST",
            b"BAD?.BIN", b"TOOLONG99.C", b"12345678.ABCD", b"nul.txt", b"com1.bin", b"lpt9"] {
            assert!(parse(bad).is_none(), "{bad:?}");
        }
    }
}
