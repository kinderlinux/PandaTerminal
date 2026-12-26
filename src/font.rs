use std::path::{Path, PathBuf};

use fontdue::{Font as RasterFont, FontSettings, Metrics};

pub struct Font {
    pub raster: RasterFont,
    pub size: f32,
    pub cell_width: u32,
    pub cell_height: u32,
}

impl Font {
    pub fn load(size: f32) -> Result<Self, String> {
        let path = find_font().ok_or_else(|| {
            "No readable monospace font found (install a monospace font such as DejaVu Sans Mono, Menlo, or Consolas).".to_owned()
        })?;
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
        let raster = RasterFont::from_bytes(bytes, FontSettings::default())
            .map_err(|error| format!("failed to load font {}: {error}", path.display()))?;
        let metrics = raster.metrics('M', size);
        Ok(Self {
            raster,
            size,
            cell_width: metrics.advance_width.ceil().max(1.0) as u32,
            cell_height: (metrics.height as f32).ceil().max(size).max(1.0) as u32,
        })
    }

    pub fn rasterize(&self, ch: char) -> (Metrics, Vec<u8>) {
        self.raster.rasterize(ch, self.size)
    }
}

fn find_font() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Ok(output) = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", "monospace"])
        .output()
    {
        if output.status.success() {
            let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
            if path.is_file() {
                return Some(path);
            }
        }
    }

    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/Menlo.ttc",
            "/System/Library/Fonts/SFNSMono.ttf",
            "/Library/Fonts/DejaVuSansMono.ttf",
        ]
    } else if cfg!(windows) {
        &[
            "C:\\Windows\\Fonts\\consola.ttf",
            "C:\\Windows\\Fonts\\CascadiaMono.ttf",
            "C:\\Windows\\Fonts\\cour.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/liberation2/LiberationMono-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        ]
    };
    candidates
        .iter()
        .map(Path::new)
        .find(|path| path.is_file())
        .map(Path::to_path_buf)
}
