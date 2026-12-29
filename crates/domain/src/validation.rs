use std::collections::HashSet;

use crate::Dataset;

/// Lowercase with punctuation and spacing collapsed, for comparing names.
pub fn normalize(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// True for a real calendar date written as YYYY-MM-DD.
pub fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let n = |r: std::ops::Range<usize>| s[r].parse::<u32>().unwrap_or(0);
    let (y, m, d) = (n(0..4), n(5..7), n(8..10));
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    y >= 1900 && (1..=days).contains(&d)
}

/// Every problem in the dataset, in plain words. Empty means it is safe to publish.
pub fn validate(data: &Dataset) -> Vec<String> {
    let mut errors = Vec::new();
    let mut ids = HashSet::new();
    let mut places = HashSet::new();
    let mut category_ids = HashSet::new();

    for c in &data.categories {
        if c.id.is_empty()
            || !c
                .id
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        {
            errors.push(format!("Category ID \"{}\" must use a-z, 0-9 and _", c.id));
        }
        if !category_ids.insert(c.id.as_str()) {
            errors.push(format!("Category \"{}\" appears twice", c.id));
        }
        if c.enabled && c.weight == 0 {
            errors.push(format!("Category \"{}\" needs a weight above 0", c.id));
        }
    }

    for r in &data.restaurants {
        if !ids.insert(r.id) {
            errors.push(format!("ID {} is used twice", r.id));
        }
        if r.name.trim().is_empty() {
            errors.push(format!("Restaurant {} has no name", r.id));
        }
        if !places.insert((
            normalize(&r.name),
            normalize(&r.address),
            normalize(&r.city),
        )) {
            errors.push(format!("{} at this address already exists", r.name));
        }
        let in_range = |v: Option<f64>, max: f64| v.is_none_or(|v| v.abs() <= max);
        if r.latitude.is_some() != r.longitude.is_some()
            || !in_range(r.latitude, 90.0)
            || !in_range(r.longitude, 180.0)
        {
            errors.push(format!("{} has invalid coordinates", r.name));
        }
        // Used as a path, so keep it to a plain file name.
        if r.image.as_deref().is_some_and(|i| {
            !i.ends_with(".jpg")
                || !i[..i.len() - 4]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        }) {
            errors.push(format!("{} has an invalid image name", r.name));
        }
    }

    let restaurants: HashSet<_> = data.restaurants.iter().map(|r| r.id).collect();
    for v in &data.visits {
        let mut fail = |msg: String| errors.push(format!("Visit {}: {msg}", v.id));
        if !ids.insert(v.id) {
            fail("this ID is used twice".into());
        }
        if !restaurants.contains(&v.restaurant_id) {
            fail(format!("restaurant {} does not exist", v.restaurant_id));
        }
        if let Some(d) = v.visited_at.as_deref().filter(|d| !is_date(d)) {
            fail(format!("\"{d}\" is not a date (use YYYY-MM-DD)"));
        }
        if v.people_count == Some(0) {
            fail("number of people must be at least 1".into());
        }
        if v.legacy_overall_rating
            .is_some_and(|r| !(r > 0.0 && r <= 5.0))
        {
            fail("overall rating must be above 0 and at most 5".into());
        }
        for (id, score) in &v.ratings {
            if !category_ids.contains(id.as_str()) {
                fail(format!("unknown rating category \"{id}\""));
            }
            if score.is_some_and(|s| !(1..=500).contains(&s)) {
                fail(format!("{id} must be above 0 and at most 5"));
            }
        }
        for id in v.rating_comments.keys() {
            if !category_ids.contains(id.as_str()) {
                fail(format!("comment on unknown category \"{id}\""));
            }
        }
    }
    errors
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::*;

    pub fn categories(n: usize) -> Vec<Category> {
        (0..n)
            .map(|i| Category {
                id: format!("c{i:02}"),
                name: format!("Category {i}"),
                weight: 1,
                enabled: true,
            })
            .collect()
    }

    pub fn visit(scores: &[Option<u16>]) -> Visit {
        Visit {
            id: stable_id("visit", "test"),
            restaurant_id: stable_id("restaurant", "test"),
            visited_at: None,
            bill_amount_paise: None,
            people_count: None,
            best_dishes: vec![],
            verdict: String::new(),
            notes: String::new(),
            ratings: scores
                .iter()
                .enumerate()
                .map(|(i, s)| (format!("c{i:02}"), *s))
                .collect(),
            rating_comments: Default::default(),
            legacy_overall_rating: None,
            source: Source::Import("test".into()),
            created_at: String::new(),
            updated_at: String::new(),
            version: 1,
        }
    }

    fn dataset() -> Dataset {
        Dataset {
            restaurants: vec![Restaurant {
                id: stable_id("restaurant", "test"),
                name: "Test".into(),
                address: "1 Road".into(),
                city: "Bengaluru".into(),
                country: "India".into(),
                latitude: None,
                longitude: None,
                cuisine: vec![],
                external_place_id: None,
                image: None,
                created_at: String::new(),
            }],
            visits: vec![visit(&[Some(450), None])],
            categories: categories(2),
            metadata: Metadata::default(),
        }
    }

    #[test]
    fn accepts_good_data() {
        assert_eq!(validate(&dataset()), Vec::<String>::new());
    }

    #[test]
    fn rejects_each_kind_of_bad_data() {
        type Break = fn(&mut Dataset);
        let breakers: [(&str, Break); 12] = [
            ("zero score", |d| {
                d.visits[0].ratings.insert("c00".into(), Some(0));
            }),
            ("score over 5", |d| {
                d.visits[0].ratings.insert("c00".into(), Some(501));
            }),
            ("unknown category", |d| {
                d.visits[0].ratings.insert("nope".into(), None);
            }),
            ("missing restaurant", |d| d.restaurants.clear()),
            ("duplicate visit", |d| d.visits.push(d.visits[0].clone())),
            ("duplicate restaurant", |d| {
                let mut r = d.restaurants[0].clone();
                r.id = stable_id("restaurant", "other");
                r.name = " TEST ".into();
                d.restaurants.push(r);
            }),
            ("bad date", |d| {
                d.visits[0].visited_at = Some("2026-02-29".into())
            }),
            ("no people", |d| d.visits[0].people_count = Some(0)),
            ("NaN rating", |d| {
                d.visits[0].legacy_overall_rating = Some(f64::NAN)
            }),
            ("half a coordinate", |d| {
                d.restaurants[0].latitude = Some(12.9)
            }),
            ("image path", |d| {
                d.restaurants[0].image = Some("../x.jpg".into())
            }),
            ("zero weight", |d| d.categories[0].weight = 0),
        ];
        for (name, breaker) in breakers {
            let mut d = dataset();
            breaker(&mut d);
            assert!(!validate(&d).is_empty(), "{name} was accepted");
        }
    }

    #[test]
    fn dates() {
        for ok in ["2024-02-29", "2026-12-31"] {
            assert!(is_date(ok), "{ok}");
        }
        for bad in [
            "2026-13-01",
            "2026-1-01",
            "29-12-2026",
            "2026-04-31",
            "20é6-01-1",
            "",
        ] {
            assert!(!is_date(bad), "{bad}");
        }
    }
}
