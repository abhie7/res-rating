//! Changes to the journal. The site runs this in the browser when the owner presses Save.

use std::collections::HashMap;

use domain::{Dataset, Restaurant, Source, Uuid, Visit, is_date, normalize, stable_id};

use crate::{Result, cuisines::GROUPS};

/// Form values by field name. Blank means empty.
pub struct Form(pub HashMap<String, String>);

impl Form {
    fn get(&self, name: &str) -> &str {
        self.0.get(name).map_or("", |v| v.trim())
    }

    fn required(&self, name: &str, label: &str) -> Result<&str> {
        match self.get(name) {
            "" => Err(format!("{label} is required.")),
            v => Ok(v),
        }
    }

    fn optional<T>(&self, name: &str, parse: impl Fn(&str) -> Result<T>) -> Result<Option<T>> {
        match self.get(name) {
            "" => Ok(None),
            v => parse(v).map(Some),
        }
    }
}

/// What a change did, for the commit message and where to go next.
#[derive(Debug)]
pub struct Done {
    pub message: String,
    /// The restaurant to show afterwards. `None` if it is gone.
    pub restaurant: Option<Uuid>,
}

fn list(s: &str, separators: &[char]) -> Vec<String> {
    s.split(separators)
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// Tidies cuisine names: known ones keep their usual spelling and none appears twice.
fn cuisines(data: &Dataset, names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let same = |other: &&str| normalize(other) == normalize(&name);
        let used = data.restaurants.iter().flat_map(|r| &r.cuisine);
        let listed = GROUPS.iter().flat_map(|(_, names)| names.iter().copied());
        let name = used
            .map(String::as_str)
            .chain(listed)
            .find(same)
            .unwrap_or(&name)
            .to_string();
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn uuid(s: &str) -> Result<Uuid> {
    s.parse().map_err(|_| format!("\"{s}\" is not a valid ID."))
}

fn date(s: &str) -> Result<String> {
    if is_date(s) {
        Ok(s.into())
    } else {
        Err(format!("\"{s}\" is not a date. Use YYYY-MM-DD."))
    }
}

/// Rupees to paise without going through floating point.
fn paise(s: &str) -> Result<u64> {
    let bad = || format!("\"{s}\" is not an amount. Use rupees, such as 3166 or 3,166.50.");
    let clean = s.trim_start_matches('₹').replace([',', ' '], "");
    let (rupees, fraction) = clean.split_once('.').unwrap_or((&clean, "0"));
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    if !digits(rupees) || !digits(fraction) || fraction.len() > 2 {
        return Err(bad());
    }
    let fraction: u64 = format!("{fraction:0<2}").parse().map_err(|_| bad())?;
    rupees
        .parse::<u64>()
        .ok()
        .and_then(|r| r.checked_mul(100)?.checked_add(fraction))
        // JavaScript reads this value, so keep it exactly representable there.
        .filter(|p| *p <= 1 << 53)
        .ok_or_else(bad)
}

fn people(s: &str) -> Result<u32> {
    s.parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| format!("\"{s}\" is not a number of people."))
}

/// "3.75" to 375. NA to `None`.
fn score(s: &str) -> Result<Option<i16>> {
    if s.eq_ignore_ascii_case("na") {
        return Ok(None);
    }
    // Same shape as an amount of money: whole units and up to two decimals.
    let (sign, digits) = s.strip_prefix('-').map_or((1, s), |rest| (-1, rest));
    paise(digits)
        .ok()
        .and_then(|v| i16::try_from(v).ok())
        .filter(|v| *v <= 500 && digits.as_bytes()[0].is_ascii_digit())
        .map(|v| Some(sign * v))
        .ok_or_else(|| {
            format!("\"{s}\" is not a rating. Use a number from -5 to 5, such as 3.75, or NA.")
        })
}

/// Reads the `rating:CATEGORY` fields. A blank one is NA.
fn ratings(f: &Form, data: &Dataset) -> Result<Vec<(String, Option<i16>)>> {
    data.categories
        .iter()
        .filter(|c| c.enabled)
        .map(|c| {
            let value = f
                .optional(&format!("rating:{}", c.id), score)
                .map_err(|e| format!("{}: {e}", c.name))?;
            Ok((c.id.clone(), value.flatten()))
        })
        .collect()
}

fn coordinates(s: &str) -> Result<(Option<f64>, Option<f64>)> {
    if s.is_empty() {
        return Ok((None, None));
    }
    let parsed = s
        .split_once(',')
        .and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
    match parsed {
        Some((lat, lon)) => Ok((Some(lat), Some(lon))),
        None => Err(format!("\"{s}\" should look like \"12.9698, 77.6381\".")),
    }
}

fn restaurant_name(data: &Dataset, id: Uuid) -> String {
    data.restaurants
        .iter()
        .find(|r| r.id == id)
        .map_or(String::new(), |r| r.name.clone())
}

/// Fills in everything about a restaurant except its photo, which is handled by the caller.
fn describe(r: &mut Restaurant, f: &Form, name_field: &str, cuisine: Vec<String>) -> Result<()> {
    r.name = f.required(name_field, "Name")?.into();
    r.address = f.required("address", "Address")?.into();
    r.city = f.required("city", "City")?.into();
    r.country = f.required("country", "Country")?.into();
    r.cuisine = cuisine;
    (r.latitude, r.longitude) = coordinates(f.get("coordinates"))?;
    r.external_place_id = f.optional("place_id", |s| Ok(s.to_string()))?;
    Ok(())
}

fn add_visit(data: &mut Dataset, f: &Form, now: &str) -> Result<Done> {
    let id = uuid(f.required("id", "ID")?)?;
    if data.visits.iter().any(|v| v.id == id) {
        return Err("This review is already saved.".into());
    }
    let scores = ratings(f, data)?;
    if scores.iter().all(|(_, s)| s.is_none()) {
        return Err("Rate at least one category.".into());
    }

    let wanted = f.required("restaurant", "Restaurant")?;
    let photo = f.optional("photo", |s| Ok(s.to_string()))?;
    let cuisine = cuisines(data, list(f.get("cuisine"), &[',', '\n']));
    let same = |r: &Restaurant| match wanted.parse::<Uuid>() {
        Ok(id) => r.id == id,
        Err(_) => {
            normalize(&r.name) == normalize(wanted)
                && normalize(&r.address) == normalize(f.get("address"))
        }
    };
    let restaurant_id = if let Some(r) = data.restaurants.iter_mut().find(|r| same(r)) {
        if photo.is_some() {
            r.image = photo;
        }
        r.id
    } else if wanted.parse::<Uuid>().is_ok() {
        return Err("That restaurant no longer exists.".into());
    } else {
        let mut r = Restaurant {
            id: stable_id("restaurant", &id.to_string()),
            name: String::new(),
            address: String::new(),
            city: String::new(),
            country: String::new(),
            latitude: None,
            longitude: None,
            cuisine: vec![],
            external_place_id: None,
            image: photo,
            created_at: now.into(),
        };
        describe(&mut r, f, "restaurant", cuisine)?;
        data.restaurants.push(r);
        stable_id("restaurant", &id.to_string())
    };

    let mut visit = Visit {
        id,
        restaurant_id,
        visited_at: None,
        bill_amount_paise: None,
        people_count: None,
        best_dishes: vec![],
        verdict: String::new(),
        notes: String::new(),
        ratings: scores.into_iter().collect(),
        rating_comments: Default::default(),
        legacy_overall_rating: None,
        source: Source::Owner,
        created_at: now.into(),
        updated_at: now.into(),
        version: 1,
    };
    describe_visit(&mut visit, f)?;
    data.visits.push(visit);
    Ok(Done {
        message: format!("Add visit: {}", restaurant_name(data, restaurant_id)),
        restaurant: Some(restaurant_id),
    })
}

fn describe_visit(v: &mut Visit, f: &Form) -> Result<()> {
    v.visited_at = f.optional("visited_at", date)?;
    v.bill_amount_paise = f.optional("bill", paise)?;
    v.people_count = f.optional("people", people)?;
    v.legacy_overall_rating = f
        .optional("overall", score)
        .map_err(|e| format!("Overall: {e}"))?
        .flatten()
        .map(|h| f64::from(h) / 100.0);
    v.best_dishes = list(f.get("best_dishes"), &['\n']);
    v.verdict = f.get("verdict").into();
    v.notes = f.get("notes").into();
    Ok(())
}

fn edit_visit(data: &mut Dataset, f: &Form, now: &str) -> Result<Done> {
    let id = uuid(f.required("id", "ID")?)?;
    let scores = ratings(f, data)?;
    let v = data
        .visits
        .iter_mut()
        .find(|v| v.id == id)
        .ok_or("That visit no longer exists.")?;
    if f.get("version") != v.version.to_string() {
        return Err("This visit was changed somewhere else since you opened it. Discard this draft and make your edit again.".into());
    }
    let before = v.clone();
    describe_visit(v, f)?;
    for (category, value) in scores {
        // A category the old review never mentioned stays unmentioned.
        if value.is_some() || v.ratings.contains_key(&category) {
            v.ratings.insert(category, value);
        }
    }
    if *v == before {
        return Err("Nothing has changed yet.".into());
    }
    v.version += 1;
    v.updated_at = now.into();
    let restaurant = v.restaurant_id;
    Ok(Done {
        message: format!("Edit visit: {}", restaurant_name(data, restaurant)),
        restaurant: Some(restaurant),
    })
}

fn edit_restaurant(data: &mut Dataset, f: &Form) -> Result<Done> {
    let id = uuid(f.required("id", "ID")?)?;
    let cuisine = cuisines(data, list(f.get("cuisine"), &[',', '\n']));
    let r = data
        .restaurants
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or("That restaurant no longer exists.")?;
    let before = r.clone();
    describe(r, f, "name", cuisine)?;
    if let Some(photo) = f.optional("photo", |s| Ok(s.to_string()))? {
        r.image = Some(photo);
    } else if !f.get("remove_photo").is_empty() {
        r.image = None;
    }
    if *r == before {
        return Err("Nothing has changed yet.".into());
    }
    Ok(Done {
        message: format!("Edit restaurant: {}", r.name),
        restaurant: Some(id),
    })
}

/// Renames a cuisine everywhere. Taking the name of another one merges the two.
fn rename_cuisine(data: &mut Dataset, f: &Form) -> Result<Done> {
    let from = f.required("from", "Cuisine")?;
    let to = f.required("to", "New name")?;
    if to.contains([',', '\n']) {
        return Err("Use one name, without commas.".into());
    }
    if from == to {
        return Err("Nothing has changed yet.".into());
    }
    let to = data
        .restaurants
        .iter()
        .flat_map(|r| &r.cuisine)
        .find(|c| *c != from && normalize(c) == normalize(to))
        .map_or(to, String::as_str)
        .to_string();
    let mut found = false;
    for r in &mut data.restaurants {
        let Some(at) = r.cuisine.iter().position(|c| c == from) else {
            continue;
        };
        found = true;
        if r.cuisine.contains(&to) {
            r.cuisine.remove(at);
        } else {
            r.cuisine[at].clone_from(&to);
        }
    }
    if !found {
        return Err(format!("No restaurant uses \"{from}\" any more."));
    }
    Ok(Done {
        message: format!("Rename cuisine: {from} to {to}"),
        restaurant: None,
    })
}

fn delete(data: &mut Dataset, f: &Form) -> Result<Done> {
    let id = uuid(f.required("id", "ID")?)?;
    if let Some(at) = data.visits.iter().position(|v| v.id == id) {
        let restaurant = data.visits.remove(at).restaurant_id;
        return Ok(Done {
            message: format!("Delete visit: {}", restaurant_name(data, restaurant)),
            restaurant: Some(restaurant),
        });
    }
    let at = data
        .restaurants
        .iter()
        .position(|r| r.id == id)
        .ok_or("That record no longer exists.")?;
    if data.visits.iter().any(|v| v.restaurant_id == id) {
        return Err("This restaurant still has visits. Delete those first.".into());
    }
    let name = data.restaurants.remove(at).name;
    Ok(Done {
        message: format!("Delete restaurant: {name}"),
        restaurant: None,
    })
}

/// Applies one change. On error the dataset may be half changed, so discard it.
pub fn apply(data: &mut Dataset, op: &str, form: &Form, now: &str) -> Result<Done> {
    let done = match op {
        "add-visit" => add_visit(data, form, now),
        "edit-visit" => edit_visit(data, form, now),
        "edit-restaurant" => edit_restaurant(data, form),
        "rename-cuisine" => rename_cuisine(data, form),
        "delete-record" => delete(data, form),
        _ => Err(format!("Unknown change \"{op}\".")),
    }?;
    crate::check(data)?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::Category;

    const VISIT: &str = "5de5817a-8dc1-5138-808d-0ff53987dd16";
    const OTHER: &str = "80eedd91-438b-5c95-83ea-35ec6413d2a2";

    fn empty() -> Dataset {
        Dataset {
            restaurants: vec![],
            visits: vec![],
            categories: ["taste", "hygiene"]
                .map(|id| Category {
                    id: id.into(),
                    name: id.into(),
                    weight: 1,
                    enabled: true,
                })
                .into(),
        }
    }

    /// Applies to a copy, like the real thing, so an error changes nothing.
    fn run(
        data: &mut Dataset,
        op: &str,
        base: &[(&str, &str)],
        more: &[(&str, &str)],
    ) -> Result<Done> {
        let form = Form(
            base.iter()
                .chain(more)
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        );
        let mut next = data.clone();
        let done = apply(&mut next, op, &form, "2026-12-29T10:00:00Z")?;
        *data = next;
        Ok(done)
    }

    const NEW: [(&str, &str); 11] = [
        ("id", VISIT),
        ("restaurant", "Kopitiam Lah"),
        ("address", "12th Main Road"),
        ("city", "Bengaluru"),
        ("country", "India"),
        ("cuisine", "Malaysian, Cafe"),
        ("coordinates", "12.9698, 77.6381"),
        ("bill", "₹3,166.5"),
        ("people", "2"),
        ("rating:taste", "3.75"),
        ("verdict", "$(rm -rf /) <script>"),
    ];

    #[test]
    fn a_review_creates_its_restaurant_once() {
        let mut d = empty();
        let done = run(&mut d, "add-visit", &NEW, &[]).unwrap();
        assert_eq!(done.message, "Add visit: Kopitiam Lah");
        let v = &d.visits[0];
        assert_eq!(v.bill_amount_paise, Some(316_650));
        assert_eq!(
            (v.ratings["taste"], v.ratings["hygiene"]),
            (Some(375), None)
        );
        assert_eq!(v.verdict, "$(rm -rf /) <script>");
        assert_eq!(d.restaurants[0].cuisine.len(), 2);

        let again = run(&mut d, "add-visit", &NEW, &[]).unwrap_err();
        assert!(again.contains("already saved"));

        // By name and address, then by ID.
        run(
            &mut d,
            "add-visit",
            &NEW,
            &[
                ("id", OTHER),
                ("restaurant", "kopitiam lah"),
                ("rating:taste", "-2"),
                ("rating:hygiene", "0"),
            ],
        )
        .unwrap();
        let v = &d.visits[1];
        assert_eq!(
            (v.ratings["taste"], v.ratings["hygiene"]),
            (Some(-200), Some(0))
        );
        let id = d.restaurants[0].id.to_string();
        let third = "32501344-997c-52ec-b686-f1090e4c8deb";
        let photo = ("photo", "a1.jpg");
        run(
            &mut d,
            "add-visit",
            &NEW,
            &[("id", third), ("restaurant", &id), photo],
        )
        .unwrap();
        assert_eq!((d.restaurants.len(), d.visits.len()), (1, 3));
        assert_eq!(d.restaurants[0].image.as_deref(), Some("a1.jpg"));
    }

    #[test]
    fn editing_and_deleting() {
        let mut d = empty();
        run(&mut d, "add-visit", &NEW, &[]).unwrap();
        d.visits[0].ratings.remove("hygiene");
        d.visits[0]
            .rating_comments
            .insert("taste".into(), "Salty".into());
        d.visits[0].legacy_overall_rating = Some(4.0);

        let edit = [
            ("id", VISIT),
            ("version", "1"),
            ("rating:taste", "4"),
            ("overall", "4.5"),
        ];
        run(&mut d, "edit-visit", &edit, &[]).unwrap();
        let v = &d.visits[0];
        assert_eq!(
            (v.version, v.ratings["taste"], v.people_count),
            (2, Some(400), None)
        );
        assert!(!v.ratings.contains_key("hygiene"));
        assert_eq!(v.rating_comments["taste"], "Salty");
        assert_eq!(v.legacy_overall_rating, Some(4.5));
        let stale = run(&mut d, "edit-visit", &edit, &[]).unwrap_err();
        assert!(stale.contains("somewhere else"));
        let same = run(&mut d, "edit-visit", &edit, &[("version", "2")]).unwrap_err();
        assert!(same.contains("Nothing has changed"));
        let average = [("version", "2"), ("overall", "")];
        run(&mut d, "edit-visit", &edit, &average).unwrap();
        assert_eq!(d.visits[0].legacy_overall_rating, None);

        let place = d.restaurants[0].id.to_string();
        let edit = [("id", place.as_str()), ("name", "Kopitiam")];
        run(
            &mut d,
            "edit-restaurant",
            &NEW,
            &[edit[0], edit[1], ("photo", "b.jpg")],
        )
        .unwrap();
        assert_eq!(d.restaurants[0].name, "Kopitiam");
        run(
            &mut d,
            "edit-restaurant",
            &NEW,
            &[edit[0], edit[1], ("remove_photo", "on")],
        )
        .unwrap();
        assert_eq!(d.restaurants[0].image, None);

        let busy = run(&mut d, "delete-record", &[edit[0]], &[]).unwrap_err();
        assert!(busy.contains("still has visits"));
        run(&mut d, "delete-record", &[("id", VISIT)], &[]).unwrap();
        run(&mut d, "delete-record", &[edit[0]], &[]).unwrap();
        assert!(run(&mut d, "delete-record", &[edit[0]], &[]).is_err());
        assert!(d.restaurants.is_empty());
    }

    #[test]
    fn cuisines_are_tidied_renamed_and_merged() {
        let mut d = empty();
        let named = [("cuisine", "cafe, tex mex, Cafe, My Own")];
        run(&mut d, "add-visit", &NEW, &named).unwrap();
        assert_eq!(d.restaurants[0].cuisine, ["Cafe", "Tex-Mex", "My Own"]);

        let mut rename = |from, to| {
            run(&mut d, "rename-cuisine", &[("from", from), ("to", to)], &[])
                .map(|_| d.restaurants[0].cuisine.clone())
        };
        assert_eq!(
            rename("My Own", "Home Food").unwrap(),
            ["Cafe", "Tex-Mex", "Home Food"]
        );
        assert_eq!(rename("Home Food", "cafe").unwrap(), ["Cafe", "Tex-Mex"]);
        assert_eq!(rename("Cafe", "CAFE").unwrap(), ["CAFE", "Tex-Mex"]);
        assert!(rename("Gone", "X").unwrap_err().contains("any more"));
        assert!(rename("CAFE", "A, B").unwrap_err().contains("one name"));
    }

    #[test]
    fn mistakes_are_explained() {
        let mut d = empty();
        for (field, value, expected) in [
            ("restaurant", "", "Restaurant is required"),
            ("restaurant", OTHER, "no longer exists"),
            ("address", " ", "Address is required"),
            ("coordinates", "north", "should look like"),
            ("photo", "../../evil.jpg", "invalid image"),
            ("visited_at", "29/12/2026", "is not a date"),
            ("bill", "-5", "is not an amount"),
            ("bill", "1.234", "is not an amount"),
            ("bill", "99999999999999999999", "is not an amount"),
            ("people", "0", "is not a number of people"),
            ("rating:taste", "-5.1", "is not a rating"),
            ("rating:taste", "--1", "is not a rating"),
            ("rating:taste", "5.1", "is not a rating"),
            ("rating:taste", "₹4", "is not a rating"),
            ("rating:taste", "4.555", "is not a rating"),
            ("rating:taste", "", "at least one"),
        ] {
            let error = run(&mut d, "add-visit", &NEW, &[(field, value)]).unwrap_err();
            assert!(error.contains(expected), "{field}={value}: {error}");
        }
        assert_eq!(d, empty());
    }
}
