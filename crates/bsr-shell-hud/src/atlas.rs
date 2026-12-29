/// Layout: the HUD's MSDF font at (0, 0), the hit score sprites at (512, 0), Teko-Medium SDF at (0, 512), the
/// characters it lacks at [`FALLBACK_ORIGIN`].
pub const ATLAS_WIDTH: usize = 1024;
pub const ATLAS_HEIGHT: usize = 1536;
pub const FALLBACK_ORIGIN: [usize; 2] = [0, 1024];
pub const FALLBACK_SIZE: [usize; 2] = [1024, 512];

pub struct Atlas {
    pub rgba: Vec<u8>,
    pub dirty: bool,
}

impl Default for Atlas {
    fn default() -> Atlas {
        Atlas {
            rgba: vec![0; ATLAS_WIDTH * ATLAS_HEIGHT * 4],
            dirty: false,
        }
    }
}

impl Atlas {
    pub fn put(&mut self, x: usize, y: usize, width: usize, height: usize, rgba: &[u8]) {
        let row_bytes = width * 4;
        for row in 0..height {
            let at = ((y + row) * ATLAS_WIDTH + x) * 4;
            self.rgba[at..at + row_bytes]
                .copy_from_slice(&rgba[row * row_bytes..(row + 1) * row_bytes]);
        }
        self.dirty = true;
    }
}

pub struct AtlasPatch {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}
