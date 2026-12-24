use crate::icon_library::{Package, Query, Variant};
use crate::{Result, Session};
use serde_json::{Value, json};

use super::{CommandSpec, always, bad, base64_encode, cmd, has_slide, str_param};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "icons.list", "Icon-Paket durchsuchen", [], None, "{path, query?} → icon IDs, categories, names and available variants", always, list),
        cmd!("icons.insert", "Icon aus der Bibliothek einfügen", [], None, "{path, icon, variant?, rect?} → inserted picture", has_slide, insert),
    ]
}

fn package(p: &Value, id: &str) -> Result<Package> {
    let path = str_param(p, "path").ok_or_else(|| bad(id, "missing WCAP path"))?;
    let package = Package::load(path).map_err(|e| bad(id, e))?;
    if package.icons.is_empty() {
        return Err(bad(id, "Das WCAP-Paket enthält keine unterstützten Icons."));
    }
    Ok(package)
}

fn list(_: &mut Session, p: &Value) -> Result<Value> {
    let query = Query::new(str_param(p, "query").unwrap_or_default());
    let package = package(p, "icons.list")?;
    let matches: Vec<_> = package.icons.iter().filter(|icon| query.rank(icon).is_some()).collect();
    Ok(json!(matches))
}

fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    let command = "icons.insert";
    let package = package(p, command)?;
    let icon = str_param(p, "icon").ok_or_else(|| bad(command, "missing icon ID"))?;
    let index = package.icons.iter().position(|entry| entry.id == icon).ok_or_else(|| bad(command, "unknown icon"))?;
    let variant = match p.get("variant") {
        Some(value) => serde_json::from_value(value.clone()).map_err(|e| bad(command, format!("invalid variant: {e}")))?,
        None => package.icons[index].variants.keys().next().copied().unwrap_or(Variant::Color),
    };
    let (name, data) = package.image(index, variant).map_err(|e| bad(command, e))?;
    let mut picture = json!({"name": name, "data": base64_encode(&data)});
    if let Some(rect) = p.get("rect") {
        picture["rect"] = rect.clone();
    }
    s.execute("insert.picture", &picture)
}
