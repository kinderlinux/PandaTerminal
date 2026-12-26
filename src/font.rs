use std::path::PathBuf;

use fontdue::{Font as RasterFont, FontSettings, Metrics};

#[cfg(target_os = "linux")]
const LINUX_FAMILIES: &[&str] = &[
    "JetBrainsMono Nerd Font",
    "JetBrains Mono",
    "Cascadia Mono",
    "Cascadia Code",
    "Fira Code",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
    "Liberation Mono",
];
#[cfg(target_os = "macos")]
const MAC_FAMILIES: &[&str] = &["Menlo", "SF Mono"];
#[cfg(windows)]
const WINDOWS_FAMILIES: &[&str] = &["Cascadia Mono", "Consolas"];

pub struct Font {
    pub raster: RasterFont,
    pub size: f32,
    pub cell_width: u32,
    pub cell_height: u32,
    pub baseline: f32,
}

impl Font {
    pub fn load(
        logical_size: f32,
        scale_factor: f64,
        preferred: Option<&str>,
    ) -> Result<Self, String> {
        let size = logical_size * scale_factor as f32;
        let path = find_font(preferred).ok_or_else(|| {
            "No readable monospace font found (install JetBrains Mono, Cascadia Mono, Fira Code, DejaVu Sans Mono, Noto Sans Mono, Liberation Mono, Menlo, or Consolas).".to_owned()
        })?;
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
        let raster = RasterFont::from_bytes(bytes, FontSettings::default())
            .map_err(|error| format!("failed to load font {}: {error}", path.display()))?;
        let sample = raster.metrics('M', size);
        let zero = raster.metrics('0', size);
        let space = raster.metrics(' ', size);
        let line = raster.horizontal_line_metrics(size);
        let cell_height = line
            .map(|metrics| {
                (metrics.ascent - metrics.descent + metrics.line_gap)
                    .ceil()
                    .max(sample.height as f32)
                    .max(1.0) as u32
            })
            .unwrap_or_else(|| (sample.height as f32).ceil().max(size).max(1.0) as u32);
        let baseline = line
            .map(|metrics| {
                let line_height = metrics.ascent - metrics.descent + metrics.line_gap;
                (cell_height as f32 - line_height).max(0.0) / 2.0 + metrics.ascent
            })
            .unwrap_or_else(|| {
                (cell_height as f32 + sample.height as f32) / 2.0 - sample.ymin as f32
            });
        Ok(Self {
            raster,
            size,
            cell_width: sample
                .advance_width
                .max(zero.advance_width)
                .max(space.advance_width)
                .ceil()
                .max(1.0) as u32,
            cell_height,
            baseline,
        })
    }

    pub fn rasterize(&self, ch: char) -> (Metrics, Vec<u8>) {
        self.raster.rasterize(ch, self.size)
    }
}

fn find_font(preferred: Option<&str>) -> Option<PathBuf> {
    if let Some(preferred) = preferred.map(str::trim).filter(|name| !name.is_empty()) {
        if let Some(path) = find_font_family(preferred) {
            return Some(path);
        }
    }
    #[cfg(target_os = "linux")]
    return fc_match_monospace()
        .or_else(|| linux_font_paths().into_iter().find(|path| path.is_file()));

    #[cfg(target_os = "macos")]
    return ["Menlo", "SF Mono"]
        .iter()
        .find_map(|name| mac_font_path(name).filter(|path| path.is_file()));

    #[cfg(windows)]
    return ["Cascadia Mono", "Consolas"]
        .iter()
        .find_map(|name| windows_font_path(name).filter(|path| path.is_file()));

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    None
}

fn find_font_family(family: &str) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    return fc_match(family);
    #[cfg(target_os = "macos")]
    return mac_font_path(family).filter(|path| path.is_file());
    #[cfg(windows)]
    return windows_font_path(family).filter(|path| path.is_file());
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    None
}

pub fn available_font_families() -> Vec<Option<String>> {
    let mut families = vec![None];
    #[cfg(target_os = "linux")]
    let candidates = LINUX_FAMILIES;
    #[cfg(target_os = "macos")]
    let candidates = MAC_FAMILIES;
    #[cfg(windows)]
    let candidates = WINDOWS_FAMILIES;
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let candidates: &[&str] = &[];
    for family in candidates {
        if font_family_exists(family) {
            families.push(Some((*family).to_owned()));
        }
    }
    families
}

fn font_family_exists(family: &str) -> bool {
    #[cfg(target_os = "linux")]
    return fc_match(family).is_some();
    #[cfg(target_os = "macos")]
    return mac_font_path(family).is_some_and(|path| path.is_file());
    #[cfg(windows)]
    return windows_font_path(family).is_some_and(|path| path.is_file());
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    false
}

#[cfg(target_os = "linux")]
fn fc_match(family: &str) -> Option<PathBuf> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{family}\n%{file}\n", family])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let output = String::from_utf8_lossy(&output.stdout);
    let mut lines = output.lines();
    let matched_family = lines.next()?.to_lowercase();
    let path = PathBuf::from(lines.next()?);
    if family == "monospace" || family_matches(family, &matched_family) {
        path.is_file().then_some(path)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn fc_match_monospace() -> Option<PathBuf> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{file}\n", "monospace"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    path.is_file().then_some(path)
}

fn family_matches(requested: &str, actual: &str) -> bool {
    let normalize = |value: &str| {
        value
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let requested = normalize(requested);
    actual
        .split(',')
        .map(normalize)
        .any(|actual| actual == requested || actual.contains(&requested))
}

#[cfg(target_os = "linux")]
fn linux_font_paths() -> Vec<PathBuf> {
    let paths = [
        "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/truetype/cascadia/CascadiaMono.ttf",
        "/usr/share/fonts/truetype/firacode/FiraCode-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationMono-Regular.ttf",
    ];
    paths.iter().map(PathBuf::from).collect()
}

#[cfg(target_os = "macos")]
fn mac_font_path(family: &str) -> Option<PathBuf> {
    match family {
        "Menlo" => Some(PathBuf::from("/System/Library/Fonts/Menlo.ttc")),
        "SF Mono" => Some(PathBuf::from("/System/Library/Fonts/SFNSMono.ttf")),
        _ => {
            let file = format!("{family}.ttf");
            let mut directories = vec![
                PathBuf::from("/Library/Fonts"),
                PathBuf::from("/System/Library/Fonts"),
            ];
            if let Some(home) = std::env::var_os("HOME") {
                directories.push(PathBuf::from(home).join("Library/Fonts"));
            }
            directories
                .into_iter()
                .map(|directory| directory.join(&file))
                .find(|path| path.is_file())
        }
    }
}

#[cfg(windows)]
fn windows_font_path(family: &str) -> Option<PathBuf> {
    let file = match family {
        "Cascadia Mono" => "CascadiaMono.ttf",
        "Consolas" => "consola.ttf",
        _ => {
            return std::env::var_os("WINDIR")
                .map(PathBuf::from)
                .map(|directory| directory.join("Fonts").join(format!("{family}.ttf")))
                .filter(|path| path.is_file())
        }
    };
    std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .map(|directory| directory.join("Fonts").join(file))
        .filter(|path| path.is_file())
}
