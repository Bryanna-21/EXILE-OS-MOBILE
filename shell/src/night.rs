//! Night Light: an amber layer over the whole screen, on by hand or on a
//! schedule (sunset to sunrise where the Weather place is, or fixed hours)

/// Minutes after midnight of sunrise and sunset (local time) for a place and
/// a day of the year: the usual solar declination approximation, a few
/// minutes off at most
pub fn sun_times(lat: f64, lon: f64, day_of_year: u32, utc_offset_min: i32) -> Option<(i32, i32)> {
    let d = day_of_year as f64;
    let decl = -23.44f64.to_radians() * ((360.0 / 365.0 * (d + 10.0)).to_radians()).cos();
    let latr = lat.to_radians();
    let cos_h = ((-0.833f64).to_radians().sin() - latr.sin() * decl.sin()) / (latr.cos() * decl.cos());
    if !(-1.0..=1.0).contains(&cos_h) {
        return None; // polar day or night
    }
    let h = cos_h.acos().to_degrees();
    // equation of time, minutes
    let b = (360.0 / 365.0 * (d - 81.0)).to_radians();
    let eot = 9.87 * (2.0 * b).sin() - 7.53 * b.cos() - 1.5 * b.sin();
    let noon = 720.0 - 4.0 * lon - eot + utc_offset_min as f64;
    Some(((noon - 4.0 * h).round() as i32, (noon + 4.0 * h).round() as i32))
}

/// Schedules offered in Settings, as (label, from, to) in minutes; the first
/// two are special: none, and the sun
pub const SCHEDULES: [&str; 5] = ["Off", "Sunset to sunrise", "22:00 to 07:00", "21:00 to 06:00", "23:00 to 07:00"];

fn fixed(label: &str) -> Option<(i32, i32)> {
    let (a, b) = label.split_once(" to ")?;
    let m = |s: &str| -> Option<i32> {
        let (h, mi) = s.split_once(':')?;
        Some(h.parse::<i32>().ok()? * 60 + mi.parse::<i32>().ok()?)
    };
    Some((m(a)?, m(b)?))
}

/// Is `now` (minutes) inside the window from `a` to `b`, across midnight too
pub fn inside(now: i32, a: i32, b: i32) -> bool {
    if a <= b {
        now >= a && now < b
    } else {
        now >= a || now < b
    }
}

/// Should the layer be on now
pub fn active(manual: bool, schedule: &str, now_min: i32, sun: Option<(i32, i32)>) -> bool {
    if manual {
        return true;
    }
    match schedule {
        "Sunset to sunrise" => {
            let (rise, set) = sun.unwrap_or((7 * 60, 19 * 60 + 30));
            inside(now_min, set, rise)
        }
        s => fixed(s).map(|(a, b)| inside(now_min, a, b)).unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows() {
        assert!(inside(23 * 60, 22 * 60, 7 * 60));
        assert!(inside(3 * 60, 22 * 60, 7 * 60));
        assert!(!inside(12 * 60, 22 * 60, 7 * 60));
        assert!(active(false, "22:00 to 07:00", 22 * 60 + 5, None));
        assert!(!active(false, "Off", 23 * 60, None));
        assert!(active(true, "Off", 12 * 60, None));
    }
    #[test]
    fn milan_winter() {
        // Milan, 2 December, UTC+1: sunrise about 7:45, sunset about 16:40
        let (r, s) = sun_times(45.46, 9.19, 336, 60).unwrap();
        assert!((r - (7 * 60 + 45)).abs() < 15, "sunrise {r}");
        assert!((s - (16 * 60 + 40)).abs() < 15, "sunset {s}");
    }
}
