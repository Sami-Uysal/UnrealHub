use std::{fs, io, path::Path};

pub fn decode(bytes: &[u8]) -> Option<String> {
    let wide = |convert: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks()
            .0
            .iter()
            .map(|pair| convert(*pair))
            .collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Bytes,
}

pub(crate) fn decode_exact(bytes: &[u8]) -> Option<(String, Encoding)> {
    let marked = match bytes {
        [0xFF, 0xFE, ..] => Encoding::Utf16Le,
        [0xFE, 0xFF, ..] => Encoding::Utf16Be,
        [0xEF, 0xBB, 0xBF, ..] => Encoding::Utf8Bom,
        _ => Encoding::Utf8,
    };
    let (text, encoding) = match decode(bytes) {
        Some(text) => (text, marked),
        None if marked == Encoding::Utf8 => (
            bytes.iter().copied().map(char::from).collect(),
            Encoding::Bytes,
        ),
        None => return None,
    };
    (encode(&text, encoding).as_deref() == Some(bytes)).then_some((text, encoding))
}

pub(crate) fn encode(text: &str, encoding: Encoding) -> Option<Vec<u8>> {
    let wide = |convert: fn(u16) -> [u8; 2]| {
        let units = std::iter::once(0xFEFF).chain(text.encode_utf16());
        units.flat_map(convert).collect()
    };
    Some(match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => format!("\u{feff}{text}").into_bytes(),
        Encoding::Utf16Le => wide(u16::to_le_bytes),
        Encoding::Utf16Be => wide(u16::to_be_bytes),
        Encoding::Bytes => text
            .chars()
            .map(|c| u8::try_from(c).ok())
            .collect::<Option<_>>()?,
    })
}

pub fn read(path: &Path) -> io::Result<String> {
    decode(&fs::read(path)?).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_back_the_bytes_it_read() {
        let utf16 = encode("Çığ\r\n", Encoding::Utf16Le).unwrap();
        let files: [&[u8]; 6] = [
            b"a\r\n",
            "ğ".as_bytes(),
            b"\xEF\xBB\xBFa",
            &utf16,
            b"\xE7=1",
            b"",
        ];
        for bytes in files {
            let (text, encoding) = decode_exact(bytes).unwrap();
            assert_eq!(encode(&text, encoding).unwrap(), bytes);
        }
        assert!(decode_exact(&utf16[..5]).is_none());
        assert_eq!(decode_exact(b"\xE7").unwrap().1, Encoding::Bytes);
        assert_eq!(encode("ğ", Encoding::Bytes), None);
    }

    #[test]
    fn decodes_unreal_text_encodings() {
        let utf16: Vec<u8> = [0xFEFF]
            .into_iter()
            .chain("Çığ".encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&utf16).unwrap(), "Çığ");
        assert_eq!(decode("\u{feff}{}".as_bytes()).unwrap(), "{}");
        assert_eq!(decode(&[0xC3]), None);
    }
}
