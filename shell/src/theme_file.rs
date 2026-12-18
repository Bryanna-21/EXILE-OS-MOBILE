//! The colours of the current theme in a small file, for Cheip apps that run
//! as their own program (packages from the Store): the shell writes it
//! whenever the style changes, the apps read it at start and when it changes.
//! Shared by the shell and the apps (included with #[path]).

/// $XDG_RUNTIME_DIR/cheip-theme.txt
pub fn path() -> std::path::PathBuf {
    std::path::Path::new(&std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into())).join("cheip-theme.txt")
}

pub fn hex(c: slint::Color) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue(), c.alpha())
}

pub fn parse(s: &str) -> Option<slint::Color> {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(if s.len() == 8 {
        slint::Color::from_argb_u8((v & 0xff) as u8, (v >> 24) as u8, (v >> 16 & 0xff) as u8, (v >> 8 & 0xff) as u8)
    } else {
        slint::Color::from_rgb_u8((v >> 16) as u8, (v >> 8 & 0xff) as u8, (v & 0xff) as u8)
    })
}

/// export(theme) -> text, import(theme, text): one line per colour,
/// "name #rrggbbaa", plus "dark 1|0"
#[macro_export]
macro_rules! theme_io {
    ($Theme:ident) => {
        #[allow(dead_code)]
        pub fn export(t: &$Theme<'_>) -> String {
            let mut s = format!("dark {}\n", t.get_dark() as u8);
            s.push_str(&format!("primary {}\n", $crate::theme_file::hex(t.get_primary())));
            s.push_str(&format!("on-primary {}\n", $crate::theme_file::hex(t.get_on_primary())));
            s.push_str(&format!("primary-container {}\n", $crate::theme_file::hex(t.get_primary_container())));
            s.push_str(&format!("on-primary-container {}\n", $crate::theme_file::hex(t.get_on_primary_container())));
            s.push_str(&format!("secondary {}\n", $crate::theme_file::hex(t.get_secondary())));
            s.push_str(&format!("on-secondary {}\n", $crate::theme_file::hex(t.get_on_secondary())));
            s.push_str(&format!("secondary-container {}\n", $crate::theme_file::hex(t.get_secondary_container())));
            s.push_str(&format!("on-secondary-container {}\n", $crate::theme_file::hex(t.get_on_secondary_container())));
            s.push_str(&format!("tertiary {}\n", $crate::theme_file::hex(t.get_tertiary())));
            s.push_str(&format!("on-tertiary {}\n", $crate::theme_file::hex(t.get_on_tertiary())));
            s.push_str(&format!("tertiary-container {}\n", $crate::theme_file::hex(t.get_tertiary_container())));
            s.push_str(&format!("on-tertiary-container {}\n", $crate::theme_file::hex(t.get_on_tertiary_container())));
            s.push_str(&format!("error {}\n", $crate::theme_file::hex(t.get_error())));
            s.push_str(&format!("on-error {}\n", $crate::theme_file::hex(t.get_on_error())));
            s.push_str(&format!("error-container {}\n", $crate::theme_file::hex(t.get_error_container())));
            s.push_str(&format!("on-error-container {}\n", $crate::theme_file::hex(t.get_on_error_container())));
            s.push_str(&format!("surface {}\n", $crate::theme_file::hex(t.get_surface())));
            s.push_str(&format!("surface-dim {}\n", $crate::theme_file::hex(t.get_surface_dim())));
            s.push_str(&format!("surface-bright {}\n", $crate::theme_file::hex(t.get_surface_bright())));
            s.push_str(&format!("container-lowest {}\n", $crate::theme_file::hex(t.get_container_lowest())));
            s.push_str(&format!("container-low {}\n", $crate::theme_file::hex(t.get_container_low())));
            s.push_str(&format!("container {}\n", $crate::theme_file::hex(t.get_container())));
            s.push_str(&format!("container-high {}\n", $crate::theme_file::hex(t.get_container_high())));
            s.push_str(&format!("container-highest {}\n", $crate::theme_file::hex(t.get_container_highest())));
            s.push_str(&format!("on-surface {}\n", $crate::theme_file::hex(t.get_on_surface())));
            s.push_str(&format!("on-surface-variant {}\n", $crate::theme_file::hex(t.get_on_surface_variant())));
            s.push_str(&format!("outline {}\n", $crate::theme_file::hex(t.get_outline())));
            s.push_str(&format!("outline-variant {}\n", $crate::theme_file::hex(t.get_outline_variant())));
            s.push_str(&format!("inverse-surface {}\n", $crate::theme_file::hex(t.get_inverse_surface())));
            s.push_str(&format!("inverse-on-surface {}\n", $crate::theme_file::hex(t.get_inverse_on_surface())));
            s.push_str(&format!("inverse-primary {}\n", $crate::theme_file::hex(t.get_inverse_primary())));
            s.push_str(&format!("scrim {}\n", $crate::theme_file::hex(t.get_scrim())));
            s
        }
        #[allow(dead_code)]
        pub fn import(t: &$Theme<'_>, text: &str) {
            for l in text.lines() {
                let Some((k, v)) = l.split_once(' ') else { continue };
                if k == "dark" {
                    t.set_dark(v.trim() == "1");
                    continue;
                }
                let Some(c) = $crate::theme_file::parse(v) else { continue };
                match k {
                    "primary" => t.set_primary(c),
                    "on-primary" => t.set_on_primary(c),
                    "primary-container" => t.set_primary_container(c),
                    "on-primary-container" => t.set_on_primary_container(c),
                    "secondary" => t.set_secondary(c),
                    "on-secondary" => t.set_on_secondary(c),
                    "secondary-container" => t.set_secondary_container(c),
                    "on-secondary-container" => t.set_on_secondary_container(c),
                    "tertiary" => t.set_tertiary(c),
                    "on-tertiary" => t.set_on_tertiary(c),
                    "tertiary-container" => t.set_tertiary_container(c),
                    "on-tertiary-container" => t.set_on_tertiary_container(c),
                    "error" => t.set_error(c),
                    "on-error" => t.set_on_error(c),
                    "error-container" => t.set_error_container(c),
                    "on-error-container" => t.set_on_error_container(c),
                    "surface" => t.set_surface(c),
                    "surface-dim" => t.set_surface_dim(c),
                    "surface-bright" => t.set_surface_bright(c),
                    "container-lowest" => t.set_container_lowest(c),
                    "container-low" => t.set_container_low(c),
                    "container" => t.set_container(c),
                    "container-high" => t.set_container_high(c),
                    "container-highest" => t.set_container_highest(c),
                    "on-surface" => t.set_on_surface(c),
                    "on-surface-variant" => t.set_on_surface_variant(c),
                    "outline" => t.set_outline(c),
                    "outline-variant" => t.set_outline_variant(c),
                    "inverse-surface" => t.set_inverse_surface(c),
                    "inverse-on-surface" => t.set_inverse_on_surface(c),
                    "inverse-primary" => t.set_inverse_primary(c),
                    "scrim" => t.set_scrim(c),
                    _ => {}
                }
            }
        }
    };
}
