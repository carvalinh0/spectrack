//! Builds `assets/unifont/unifont-subset.bdf`: the GNU Unifont glyphs of every
//! character in the locale files that Terminus lacks (the Chinese text). The
//! whole Unifont is 9 MB; the program embeds only what its text uses.
//!
//! Run it again whenever Chinese text changes, from the repository root:
//! `cargo run -p spectrack-render --example unifont_subset -- unifont-18.0.02.bdf crates/render/assets/unifont/unifont-subset.bdf`
//! The source is `unifont-18.0.02.bdf.gz` from <https://ftp.gnu.org/gnu/unifont/unifont-18.0.02/>.

use spectrack_render::Font;
use std::collections::BTreeSet;

const LOCALES: [&str; 4] = [
    include_str!("../../core/locales/en.json"),
    include_str!("../../core/locales/pt-BR.json"),
    include_str!("../../core/locales/zh-CN.json"),
    include_str!("../../core/locales/zh-TW.json"),
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, source, out] = args.as_slice() else {
        panic!("usage: unifont_subset <unifont.bdf> <out.bdf>");
    };
    let terminus = Font::from_bdf(include_str!("../assets/terminus/ter-u22b.bdf"));
    let needed: BTreeSet<char> = LOCALES
        .iter()
        .flat_map(|locale| locale.chars())
        .filter(|ch| !ch.is_whitespace() && !terminus.contains(*ch))
        .collect();
    let unifont = std::fs::read_to_string(source).expect("read the Unifont BDF");
    let subset = subset(&unifont, &needed);
    std::fs::write(out, subset).expect("write the subset");
    println!("{} characters", needed.len());
}

/// Unifont's header with `CHARS` recounted, then the needed glyphs in the
/// source's order, so the output only changes when the text does.
fn subset(unifont: &str, needed: &BTreeSet<char>) -> String {
    let (header, body) = unifont.split_at(unifont.find("STARTCHAR").expect("a glyph"));
    let mut glyphs = Vec::new();
    for block in body.split_inclusive("ENDCHAR\n") {
        let Some(ch) = encoding(block) else { continue };
        if needed.contains(&ch) {
            assert!(block.contains("BBX 16 16 0 -2"), "{ch} is not full width");
            glyphs.push((ch, block));
        }
    }
    let missing: Vec<&char> = needed
        .iter()
        .filter(|ch| !glyphs.iter().any(|(g, _)| g == *ch))
        .collect();
    assert!(missing.is_empty(), "Unifont lacks {missing:?}");
    let mut out = String::new();
    for line in header.lines() {
        if line.starts_with("CHARS ") {
            out.push_str(&format!("CHARS {}\n", glyphs.len()));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    glyphs.iter().for_each(|(_, block)| out.push_str(block));
    out.push_str("ENDFONT\n");
    out
}

fn encoding(block: &str) -> Option<char> {
    let line = block.lines().find(|l| l.starts_with("ENCODING "))?;
    char::from_u32(line["ENCODING ".len()..].trim().parse().ok()?)
}
