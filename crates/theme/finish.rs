//! Light from the upper-left of the desktop. These gradients are local to
//! the raised or recessed part, unlike the full-window landscape meshes.
use super::Mesh;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    Ivory,
    Mint,
    Brass,
    Maple,
    Inset,
    Teal,
    Amber,
    Coral,
}
impl Finish {
    #[cfg(feature = "webp")]
    pub fn maple() -> super::Raster {
        super::Raster::decode(include_bytes!("maple.webp"))
    }
    /// The instrument cases need only a small strip of the original wood.
    /// Keep a quarter-size print for those windows, independently of the
    /// launcher's full-resolution atlas which is freed after dismissal.
    #[cfg(feature = "webp")]
    pub fn veneer() -> (usize, usize, &'static [u32]) {
        use std::sync::OnceLock;
        static PRINT: OnceLock<(usize, usize, Vec<u32>)> = OnceLock::new();
        let (w, h, pixels) = PRINT.get_or_init(|| {
            let src = Self::maple();
            let (w, h) = (src.width / 4, src.height / 4);
            let mut pixels = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let offset = (y * src.width + x) * 4 * src.channels;
                    let mut rgb = [0u16; 3];
                    for dy in 0..4 {
                        let start = offset + dy * src.width * src.channels;
                        for pixel in
                            src.data[start..start + 4 * src.channels].chunks_exact(src.channels)
                        {
                            for (sum, &v) in rgb.iter_mut().zip(pixel) {
                                *sum += u16::from(v);
                            }
                        }
                    }
                    let [r, g, b] = rgb.map(|n| ((n + 8) / 16) as u8);
                    pixels.push(u32::from_be_bytes([0, r, g, b]));
                }
            }
            (w, h, pixels)
        });
        (*w, *h, pixels)
    }
    /// The upper edge catches light, the lower edge has the deeper colour
    /// of the side wall. Recesses use the opposite direction.
    pub fn edges(self) -> (u32, u32) {
        match self {
            Self::Ivory => (0xfffdf5, 0xc19a6c),
            Self::Mint => (0xe1fff4, 0x589487),
            Self::Brass => (0xa97138, 0x794120),
            Self::Maple => (0xffebbc, 0xb67643),
            Self::Inset => (0xb69972, 0xfffdf3),
            Self::Teal => (0x5b9d91, 0x063c35),
            Self::Amber => (0xfff1bf, 0xcd8d39),
            Self::Coral => (0xffd9bc, 0xbd4f33),
        }
    }
    pub fn mesh(self) -> Mesh {
        let stops: &'static [(u16, [u32; 5])] = match self {
            Self::Ivory => &[
                (0, [0xfffdf5; 5]),
                (100, [0xfff9e9; 5]),
                (780, [0xf8e6c9; 5]),
                (910, [0xe9cfa7; 5]),
                (1000, [0xcfa87b; 5]),
            ],
            Self::Mint => &[
                (0, [0xdff8ec; 5]),
                (100, [0xc4efe2; 5]),
                (800, [0xa1d6c4; 5]),
                (960, [0x86b6a2; 5]),
                (1000, [0x75a69a; 5]),
            ],
            Self::Brass => &[
                (0, [0x8b5023; 5]),
                (180, [0xe5b966; 5]),
                (370, [0xffedac; 5]),
                (570, [0xd09a42; 5]),
                (910, [0x88502b; 5]),
                (1000, [0xc09149; 5]),
            ],
            Self::Maple => &[
                (0, [0xffdaa6, 0xfbd8a3, 0xffe3b5, 0xffd9a7, 0xf7c997]),
                (325, [0xf1c386, 0xffdca3, 0xf9cf9c, 0xf3c38b, 0xffdba1]),
                (790, [0xedb577, 0xf0be85, 0xf2c589, 0xf7c894, 0xeab67b]),
                (1000, [0xd49455; 5]),
            ],
            Self::Inset => &[
                (0, [0xb39471; 5]),
                (85, [0xdec4a3; 5]),
                (190, [0xf1dfbf; 5]),
                (1000, [0xfff3dc; 5]),
            ],
            Self::Teal => &[
                (0, [0x41877b; 5]),
                (145, [0x22766a; 5]),
                (810, [0x115b54; 5]),
                (1000, [0x083c37; 5]),
            ],
            Self::Amber => &[
                (0, [0xffefb7; 5]),
                (140, [0xffe398; 5]),
                (800, [0xf6c568; 5]),
                (1000, [0xda9e47; 5]),
            ],
            Self::Coral => &[
                (0, [0xffc8ac; 5]),
                (170, [0xff9c79; 5]),
                (830, [0xe56a4a; 5]),
                (1000, [0xb9482c; 5]),
            ],
        };
        (stops, None, None, None)
    }
    pub fn index(i: usize) -> u32 {
        [0xf8b499, 0xa8d9c8, 0xffdc88, 0xbdd9e8, 0xcfbfe0, 0xcddda7][i % 6]
    }
}
