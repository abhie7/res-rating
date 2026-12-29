//! One press of Save: the current data and a form go in, new files and pages come out.

use std::collections::{BTreeMap, HashMap};

use domain::{Categories, Dataset, Restaurant};
use serde::{Deserialize, Serialize};

use crate::{Ctx, Result, ops, pages, to_json};

#[derive(Deserialize)]
struct Request {
    op: String,
    now: String,
    values: HashMap<String, String>,
    /// Current text of the files in `data/`.
    restaurants: String,
    categories: String,
    context: Ctx,
}

#[derive(Serialize)]
struct Saved {
    message: String,
    /// Repository files to write and to delete.
    files: BTreeMap<&'static str, String>,
    deletions: Vec<String>,
    /// The finished website files, to show before the real ones are published.
    pages: BTreeMap<String, String>,
    /// Page to open next.
    url: String,
    version: String,
}

fn run(request: &str) -> Result<Saved> {
    let text = |e: serde_json::Error| e.to_string();
    let r: Request = serde_json::from_str(request).map_err(text)?;
    let before = Dataset {
        restaurants: serde_json::from_str(&r.restaurants).map_err(text)?,
        categories: serde_json::from_str::<Categories>(&r.categories)
            .map_err(text)?
            .categories,
    };
    let mut data = before.clone();
    let done = ops::apply(&mut data, &r.op, &ops::Form(r.values), &r.now)?;

    let mut files = BTreeMap::new();
    if data.restaurants != before.restaurants {
        files.insert("data/restaurants.json", to_json(&data.restaurants)?);
    }
    let images = |d: &Dataset| -> Vec<String> {
        d.restaurants
            .iter()
            .flat_map(Restaurant::files)
            .cloned()
            .collect()
    };
    let kept = images(&data);
    let base = r.context.base.clone();
    let site = pages(&data, r.context)?;
    Ok(Saved {
        message: done.message,
        files,
        deletions: images(&before)
            .into_iter()
            .filter(|i| !kept.contains(i))
            .map(|i| format!("data/images/{i}"))
            .collect(),
        url: done
            .restaurant
            .and_then(|id| site.urls.get(&id).cloned())
            .unwrap_or(format!("{base}/")),
        version: site.version,
        pages: site.files.into_iter().collect(),
    })
}

/// JSON in, JSON out. A mistake in the form comes back as `{"error": "..."}`.
pub fn save(request: &str) -> String {
    match run(request) {
        Ok(saved) => serde_json::to_string(&saved),
        Err(error) => serde_json::to_string(&HashMap::from([("error", error)])),
    }
    .unwrap_or_else(|_| r#"{"error":"The result could not be written."}"#.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn saving_returns_files_photos_to_delete_and_pages() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/");
        let read = |f: &str| std::fs::read_to_string(format!("{root}{f}")).unwrap();
        let mut restaurants: Value = serde_json::from_str(&read("restaurants.json")).unwrap();
        restaurants[0]["images"] = json!(["old.jpg", "kept.jpg"]);
        restaurants[0]["bills"] = json!(["bill.jpg"]);
        let r = &restaurants[0];
        let request = json!({
            "op": "edit",
            "now": "2026-12-29T10:00:00Z",
            "values": {"id": r["id"], "version": r["version"].to_string(), "name": "Renamed Place", "address": r["address"],
                       "city": "X", "country": "Y", "photos": "new.jpg,kept.jpg"},
            "restaurants": restaurants.to_string(),
            "categories": read("categories.json"),
            "context": Ctx::default(),
        });
        let out: Value = serde_json::from_str(&save(&request.to_string())).unwrap();
        assert_eq!(out["error"], Value::Null);
        assert_eq!(out["message"], "Edit Renamed Place");
        assert_eq!(out["files"].as_object().unwrap().len(), 1);
        assert_eq!(
            out["deletions"],
            json!(["data/images/old.jpg", "data/images/bill.jpg"])
        );
        assert_eq!(out["url"], "/restaurants/renamed-place/");
        let home = out["pages"]["index.html"].as_str().unwrap();
        assert!(home.contains("Renamed Place") && home.contains("/assets/new.jpg"));

        assert!(save("{}").contains("error"));
    }
}
