//! The composer's word units (`\p{L}`, `\p{N}`) over the BMP as a bitset, from unicode-general-category: its full
//! tables would otherwise be about 50 KB of the live wasm package.

use std::fmt::Write;
use std::path::PathBuf;

use unicode_general_category::{get_general_category, GeneralCategory as G};

fn main() {
    let mut bits = [0u64; 1024];
    for unit in 0..=u16::MAX {
        let word = char::from_u32(u32::from(unit)).is_some_and(|c| {
            matches!(
                get_general_category(c),
                G::UppercaseLetter
                    | G::LowercaseLetter
                    | G::TitlecaseLetter
                    | G::ModifierLetter
                    | G::OtherLetter
                    | G::DecimalNumber
                    | G::LetterNumber
                    | G::OtherNumber
            )
        });
        if word {
            bits[usize::from(unit / 64)] |= 1 << (unit % 64);
        }
    }
    let mut out = String::from("const WORD_UNITS: [u64; 1024] = [");
    for word in bits {
        write!(out, "{word:#x},").unwrap();
    }
    out.push_str("];\n");
    let path = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("word_units.rs");
    std::fs::write(path, out).unwrap();
    println!("cargo::rerun-if-changed=build.rs");
}
