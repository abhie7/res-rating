//! Reading and writing `data/`. Nothing invalid gets in or out.

use std::{fs, path::Path};

use domain::{Categories, Dataset};
use journal::{Result, check, to_json};
use serde::{Serialize, de::DeserializeOwned};

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    fs::write(path, to_json(value)?).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn load(root: &Path) -> Result<Dataset> {
    let dir = root.join("data");
    let data = Dataset {
        restaurants: read_json(&dir.join("restaurants.json"))?,
        visits: read_json(&dir.join("visits.json"))?,
        categories: read_json::<Categories>(&dir.join("categories.json"))?.categories,
    };
    check(&data)?;
    Ok(data)
}

/// Categories are only ever edited by hand, so they are not written here.
pub fn save(root: &Path, data: &Dataset) -> Result<()> {
    check(data)?;
    let dir = root.join("data");
    write_json(&dir.join("restaurants.json"), &data.restaurants)?;
    write_json(&dir.join("visits.json"), &data.visits)
}
