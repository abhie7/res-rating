//! Imports reviewed, structured copies of old messages. Safe to repeat.

use std::{collections::BTreeMap, path::Path};

use domain::{Dataset, Restaurant, overall, stable_id};
use serde::Deserialize;

use journal::{Result, check};

use crate::store;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seed {
    imported_at: String,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// Names the source message, so the same one is never imported twice.
    #[serde(rename = "ref")]
    reference: String,
    name: String,
    address: String,
    city: String,
    country: String,
    #[serde(default)]
    cuisine: Vec<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    external_place_id: Option<String>,
    visited_at: Option<String>,
    bill_amount_paise: Option<u64>,
    people_count: Option<u32>,
    #[serde(default)]
    best_dishes: Vec<String>,
    #[serde(default)]
    verdict: String,
    #[serde(default)]
    notes: String,
    ratings: BTreeMap<String, Option<i16>>,
    #[serde(default)]
    rating_comments: BTreeMap<String, String>,
}

fn import(data: &mut Dataset, seed: Seed) -> Result<Vec<String>> {
    let mut log = Vec::new();
    for e in seed.entries {
        let id = stable_id("restaurant", &format!("import/{}", e.reference));
        if data.restaurants.iter().any(|r| r.id == id) {
            log.push(format!("skip   {} (already imported)", e.name));
            continue;
        }
        let r = Restaurant {
            id,
            name: e.name,
            address: e.address,
            city: e.city,
            country: e.country,
            latitude: e.latitude,
            longitude: e.longitude,
            cuisine: e.cuisine,
            external_place_id: e.external_place_id,
            images: vec![],
            bills: vec![],
            visited_at: e.visited_at,
            bill_amount_paise: e.bill_amount_paise,
            people_count: e.people_count,
            best_dishes: e.best_dishes,
            verdict: e.verdict,
            notes: e.notes,
            ratings: e.ratings,
            rating_comments: e.rating_comments,
            created_at: seed.imported_at.clone(),
            updated_at: seed.imported_at.clone(),
            version: 1,
        };
        log.push(format!(
            "new    {}, {}, {}: {}",
            r.name,
            r.address,
            r.city,
            overall(&r, &data.categories).map_or("not rated".into(), |v| format!("{v:.2}"))
        ));
        data.restaurants.push(r);
    }
    check(data)?;
    Ok(log)
}

pub fn run(root: &Path, file: &Path, write: bool) -> Result<()> {
    let mut data = store::load(root)?;
    for line in import(&mut data, store::read_json(file)?)? {
        println!("{line}");
    }
    if write {
        store::save(root, &data)?;
        println!("Saved.");
    } else {
        println!("Preview only. Add --write to save.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::Category;

    fn seed(reference: &str, address: &str) -> Seed {
        serde_json::from_str(&format!(
            r#"{{"imported_at":"2026-12-29T10:00:00Z","entries":[{{"ref":"{reference}",
            "name":"Kopitiam Lah","address":"{address}","city":"Bengaluru","country":"India",
            "ratings":{{"taste":450}}}}]}}"#
        ))
        .unwrap()
    }

    #[test]
    fn imports_once() {
        let mut d = Dataset {
            restaurants: vec![],
            categories: vec![Category {
                id: "taste".into(),
                name: "Taste".into(),
                weight: 1,
                enabled: true,
            }],
        };
        import(&mut d, seed("m1", "Indiranagar")).unwrap();
        let before = d.clone();
        import(&mut d, seed("m1", "Indiranagar")).unwrap();
        assert_eq!(d, before);
        // The same place from another message is a mistake. Another branch is not.
        assert!(import(&mut d.clone(), seed("m2", "indiranagar.")).is_err());
        import(&mut d, seed("m3", "Koramangala")).unwrap();
        assert_eq!(d.restaurants.len(), 2);
    }
}
