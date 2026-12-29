//! Data models and business rules. Everything that calculates or judges a value lives here.

mod rating;
mod validation;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
pub use uuid::Uuid;

pub use rating::{mean, overall, per_person_paise};
pub use validation::{is_date, normalize, validate};

/// A place and what the owner thinks of it. Another visit updates the same record.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Restaurant {
    pub id: Uuid,
    pub name: String,
    pub address: String,
    pub city: String,
    pub country: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub cuisine: Vec<String>,
    pub external_place_id: Option<String>,
    /// Photos of the place, cover first. File names in `data/images/`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// Photos of the bill. Public, like everything here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bills: Vec<String>,
    /// Day of the last visit.
    pub visited_at: Option<String>,
    pub bill_amount_paise: Option<u64>,
    pub people_count: Option<u32>,
    pub best_dishes: Vec<String>,
    pub verdict: String,
    pub notes: String,
    /// Category ID to integer hundredths (375 is 3.75), -500 to 500. `None` is NA.
    pub ratings: BTreeMap<String, Option<i16>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rating_comments: BTreeMap<String, String>,
    pub created_at: String,
    pub updated_at: String,
    pub version: u32,
}

impl Restaurant {
    /// Every file in `data/images/` that belongs to this restaurant.
    pub fn files(&self) -> impl Iterator<Item = &String> {
        self.images.iter().chain(&self.bills)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub weight: u32,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Categories {
    pub categories: Vec<Category>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dataset {
    pub restaurants: Vec<Restaurant>,
    pub categories: Vec<Category>,
}

/// Stable ID for a record, so importing the same source twice gives the same ID.
pub fn stable_id(kind: &str, source: &str) -> Uuid {
    let key = format!("food-journal/{kind}/{source}");
    Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes())
}
