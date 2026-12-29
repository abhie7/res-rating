//! Reading and writing `data/`. Nothing invalid gets in or out.

use std::{fs, path::Path};

use domain::{Categories, Dataset, validate};
use serde::{Serialize, de::DeserializeOwned};

use crate::Result;

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))
}

pub fn check(data: &Dataset) -> Result<()> {
    let errors = validate(data);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

pub fn load(root: &Path) -> Result<Dataset> {
    let dir = root.join("data");
    let data = Dataset {
        restaurants: read_json(&dir.join("restaurants.json"))?,
        visits: read_json(&dir.join("visits.json"))?,
        categories: read_json::<Categories>(&dir.join("categories.json"))?.categories,
        metadata: read_json(&dir.join("metadata.json"))?,
    };
    check(&data)?;
    Ok(data)
}

/// Categories are only ever edited by hand, so they are not written here.
pub fn save(root: &Path, data: &Dataset) -> Result<()> {
    check(data)?;
    let dir = root.join("data");
    write_json(&dir.join("restaurants.json"), &data.restaurants)?;
    write_json(&dir.join("visits.json"), &data.visits)?;
    write_json(&dir.join("metadata.json"), &data.metadata)?;

    // Drop photos that were replaced or belonged to a deleted restaurant.
    let Ok(images) = fs::read_dir(dir.join("images")) else {
        return Ok(());
    };
    for image in images.flatten() {
        let name = image.file_name();
        if !data
            .restaurants
            .iter()
            .any(|r| r.image.as_deref().is_some_and(|i| name == i))
        {
            fs::remove_file(image.path()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
