//! Imports reviewed, structured copies of old messages. Safe to repeat.

use std::{collections::BTreeMap, path::Path};

use domain::{Dataset, Restaurant, Source, Visit, normalize, stable_id, visit_rating};
use serde::Deserialize;

use crate::{Result, store};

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
    /// Confirms this is a separate branch of a restaurant with the same name and city.
    #[serde(default)]
    new_branch: bool,
    visited_at: Option<String>,
    bill_amount_paise: Option<u64>,
    people_count: Option<u32>,
    #[serde(default)]
    best_dishes: Vec<String>,
    #[serde(default)]
    verdict: String,
    #[serde(default)]
    notes: String,
    ratings: BTreeMap<String, Option<u16>>,
    #[serde(default)]
    rating_comments: BTreeMap<String, String>,
    legacy_overall_rating: Option<f64>,
}

fn import(data: &mut Dataset, seed: Seed) -> Result<Vec<String>> {
    let mut log = Vec::new();
    for e in seed.entries {
        let visit_id = stable_id("visit", &format!("import/{}", e.reference));
        if data.visits.iter().any(|v| v.id == visit_id) {
            log.push(format!("skip   {} (already imported)", e.name));
            continue;
        }
        let same_name = |r: &&Restaurant| {
            normalize(&r.name) == normalize(&e.name) && normalize(&r.city) == normalize(&e.city)
        };
        let same_address = data
            .restaurants
            .iter()
            .filter(same_name)
            .find(|r| normalize(&r.address) == normalize(&e.address));
        let restaurant_id = if let Some(r) = same_address {
            log.push(format!("visit  {} (existing restaurant)", e.name));
            r.id
        } else {
            if let Some(r) = data.restaurants.iter().find(same_name)
                && !e.new_branch
            {
                return Err(format!(
                    "{}: {} in {} already exists at \"{}\", but this entry says \"{}\". Use the same address, or set \"new_branch\": true.",
                    e.reference, r.name, r.city, r.address, e.address
                ));
            }
            let id = stable_id("restaurant", &format!("import/{}", e.reference));
            log.push(format!("new    {}, {}, {}", e.name, e.address, e.city));
            data.restaurants.push(Restaurant {
                id,
                name: e.name,
                address: e.address,
                city: e.city,
                country: e.country,
                latitude: e.latitude,
                longitude: e.longitude,
                cuisine: e.cuisine,
                external_place_id: e.external_place_id,
                image: None,
                created_at: seed.imported_at.clone(),
            });
            id
        };
        let visit = Visit {
            id: visit_id,
            restaurant_id,
            visited_at: e.visited_at,
            bill_amount_paise: e.bill_amount_paise,
            people_count: e.people_count,
            best_dishes: e.best_dishes,
            verdict: e.verdict,
            notes: e.notes,
            ratings: e.ratings,
            rating_comments: e.rating_comments,
            legacy_overall_rating: e.legacy_overall_rating,
            source: Source::Import(e.reference),
            created_at: seed.imported_at.clone(),
            updated_at: seed.imported_at.clone(),
            version: 1,
        };
        let missing: Vec<&str> = [
            ("date", visit.visited_at.is_none()),
            ("bill", visit.bill_amount_paise.is_none()),
            ("people", visit.people_count.is_none()),
            ("overall rating", visit.legacy_overall_rating.is_none()),
        ]
        .into_iter()
        .filter_map(|(name, absent)| absent.then_some(name))
        .collect();
        log.push(format!(
            "       rating {}, missing: {}",
            visit_rating(&visit, &data.categories).map_or("none".into(), |r| format!("{r:.2}")),
            if missing.is_empty() {
                "nothing".into()
            } else {
                missing.join(", ")
            }
        ));
        data.visits.push(visit);
    }
    store::check(data)?;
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
    use domain::{Category, Metadata};

    fn seed(reference: &str, address: &str, extra: &str) -> Seed {
        serde_json::from_str(&format!(
            r#"{{"imported_at":"2026-12-29T10:00:00Z","entries":[{{"ref":"{reference}",
            "name":"Kopitiam Lah","address":"{address}","city":"Bengaluru","country":"India",
            "ratings":{{"taste":450}},"legacy_overall_rating":4.0{extra}}}]}}"#
        ))
        .unwrap()
    }

    #[test]
    fn imports_once_and_groups_visits() {
        let mut d = Dataset {
            restaurants: vec![],
            visits: vec![],
            categories: vec![Category {
                id: "taste".into(),
                name: "Taste".into(),
                weight: 1,
                enabled: true,
            }],
            metadata: Metadata::default(),
        };
        import(&mut d, seed("m1", "Indiranagar", "")).unwrap();
        let before = d.clone();
        import(&mut d, seed("m1", "Indiranagar", "")).unwrap();
        assert_eq!(d, before);

        import(&mut d, seed("m2", "indiranagar.", "")).unwrap();
        assert_eq!((d.restaurants.len(), d.visits.len()), (1, 2));

        assert!(import(&mut d.clone(), seed("m3", "Koramangala", "")).is_err());
        import(&mut d, seed("m3", "Koramangala", r#","new_branch":true"#)).unwrap();
        assert_eq!((d.restaurants.len(), d.visits.len()), (2, 3));
    }
}
