//! Appearance only. Defaults are sampled from `infos.png` at the repository
//! root, the approved reference for the overlay.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Rgb,
    /// 0 is invisible, 255 is opaque.
    pub background_alpha: u8,
    pub text: Rgb,
    pub strong: Rgb,
    pub value: Rgb,
    pub frame_generation: Rgb,
    pub graph: Rgb,
    pub track: Rgb,
    pub cpu: Rgb,
    pub gpu: Rgb,
    pub ram: Rgb,
    pub vram_game: Rgb,
    pub vram_other: Rgb,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: Rgb(0x12, 0x1A, 0x22),
            background_alpha: 230,
            text: Rgb(0xA0, 0xAC, 0xB4),
            strong: Rgb(0xE6, 0xE9, 0xEA),
            value: Rgb(0xB4, 0xE2, 0xF5),
            frame_generation: Rgb(0xAF, 0xE1, 0xC0),
            graph: Rgb(0xA8, 0xDF, 0xF5),
            track: Rgb(0x38, 0x40, 0x50),
            cpu: Rgb(0xFF, 0xB0, 0x70),
            gpu: Rgb(0x9F, 0xEA, 0xB3),
            ram: Rgb(0xCE, 0xA2, 0xFF),
            vram_game: Rgb(0x7D, 0xBC, 0xFF),
            vram_other: Rgb(0xF3, 0xE7, 0x9C),
        }
    }
}
