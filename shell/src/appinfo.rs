//! Versions of the Cheip apps. They all live in the one shell package, so an
//! app's update arrives with a EXILE OS update; each app still has its own
//! version, notes and page. `apps.json` is the source: built into the shell
//! (what is installed) and copied into the OTA manifest (what is new).

use once_cell::sync::Lazy;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Clone, Default, Debug)]
pub struct Info {
    pub version: String,
    pub about: String,
    pub new: String,
}

fn parse(v: &Value) -> HashMap<String, Info> {
    let mut out = HashMap::new();
    if let Some(o) = v.as_object() {
        for (k, a) in o {
            let s = |f: &str| a[f].as_str().unwrap_or("").to_string();
            out.insert(k.clone(), Info { version: s("version"), about: s("about"), new: s("new") });
        }
    }
    out
}

static LOCAL: Lazy<HashMap<String, Info>> = Lazy::new(|| parse(&serde_json::from_str(include_str!("../apps.json")).unwrap_or(Value::Null)));

/// Versions in the newest EXILE OS on the server (empty until checked)
static REMOTE: Mutex<Option<HashMap<String, Info>>> = Mutex::new(None);

pub fn local(id: &str) -> Info {
    LOCAL.get(id).cloned().unwrap_or_else(|| Info { version: "1.0".into(), ..Default::default() })
}

pub fn set_remote(apps: &Value) {
    let m = parse(apps);
    *REMOTE.lock().unwrap_or_else(|e| e.into_inner()) = if m.is_empty() { None } else { Some(m) };
}

pub fn clear_remote() {
    *REMOTE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| s.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}

/// The newer version of this app in the next EXILE OS, if there is one
pub fn update(id: &str) -> Option<Info> {
    let r = REMOTE.lock().unwrap_or_else(|e| e.into_inner());
    let r = r.as_ref()?.get(id)?;
    newer(&r.version, &local(id).version).then(|| r.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_app_has_a_version() {
        for (id, _, _) in crate::controller::SYSTEM_APPS {
            assert!(!local(id).version.is_empty() && !local(id).about.is_empty(), "{id}");
        }
    }

    #[test]
    fn updates_compare_versions() {
        set_remote(&serde_json::json!({ "phone": { "version": "1.10", "new": "x" }, "notes": { "version": "1.4" } }));
        assert!(update("phone").is_some());
        assert!(update("notes").is_none());
        clear_remote();
    }
}
