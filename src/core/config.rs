use std::fs;
use std::io;
use std::path::Path;

pub const MIN_DOCK_WIDTH: i32 = 150;
pub const MAX_DOCK_WIDTH: i32 = 3000;
pub const DEFAULT_DOCK_WIDTH: i32 = 360;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockConfig {
    pub docked: bool,
    pub dock_width: i32,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            docked: false,
            dock_width: DEFAULT_DOCK_WIDTH,
        }
    }
}

impl DockConfig {
    pub fn parse(raw: &str) -> Self {
        let mut cfg = Self::default();
        if raw.contains("docked=1") {
            cfg.docked = true;
        }
        if let Some(pos) = raw.find("width=") {
            let digits: String = raw[pos + 6..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(width) = digits.parse::<i32>() {
                if (MIN_DOCK_WIDTH..=MAX_DOCK_WIDTH).contains(&width) {
                    cfg.dock_width = width;
                }
            }
        }
        cfg
    }

    pub fn serialize(self) -> String {
        let clamped = self.dock_width.clamp(MIN_DOCK_WIDTH, MAX_DOCK_WIDTH);
        format!("docked={};width={clamped}", if self.docked { 1 } else { 0 })
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(path, self.serialize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_bounds() {
        let cfg = DockConfig {
            docked: true,
            dock_width: 440,
        };
        assert_eq!(DockConfig::parse(&cfg.serialize()), cfg);

        let invalid = DockConfig::parse("docked=1;width=999999");
        assert!(invalid.docked);
        assert_eq!(invalid.dock_width, DEFAULT_DOCK_WIDTH);
    }
}
