//! Data models and business rules. Everything that calculates or judges a value lives here.

mod rating;
mod validation;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
pub use uuid::Uuid;

pub use rating::{calculated_rating, mean, per_person_paise, visit_rating};
pub use validation::{is_date, normalize, validate};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// File name in `data/images/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub created_at: String,
}

/// Where a visit came from: a GitHub issue number, or a reference to an imported message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Issue(u64),
    Import(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visit {
    pub id: Uuid,
    pub restaurant_id: Uuid,
    pub visited_at: Option<String>,
    pub bill_amount_paise: Option<u64>,
    pub people_count: Option<u32>,
    pub best_dishes: Vec<String>,
    pub verdict: String,
    pub notes: String,
    /// Category ID to integer hundredths (375 is 3.75). `None` is NA.
    pub ratings: BTreeMap<String, Option<u16>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rating_comments: BTreeMap<String, String>,
    /// Overall score typed by hand in an old message. Never recalculated.
    pub legacy_overall_rating: Option<f64>,
    pub source: Source,
    pub created_at: String,
    pub updated_at: String,
    pub version: u32,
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    /// Issues already applied, so a rerun never applies one twice.
    pub applied_issues: BTreeSet<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dataset {
    pub restaurants: Vec<Restaurant>,
    pub visits: Vec<Visit>,
    pub categories: Vec<Category>,
    pub metadata: Metadata,
}

/// Stable ID for a record, so importing or processing the same source twice gives the same ID.
pub fn stable_id(kind: &str, source: &str) -> Uuid {
    let key = format!("food-journal/{kind}/{source}");
    Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes())
}
