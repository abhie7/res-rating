//! Draws every page from the data.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use askama::Template;
use domain::{Category, Dataset, Restaurant, Uuid, mean, normalize, overall, per_person_paise};
use serde::{Deserialize, Serialize};

use crate::{Result, cuisines::GROUPS, hash};

/// Addresses of the fixed files, decided when the site is built.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Ctx {
    pub base: String,
    pub repo: String,
    /// Where saves are sent.
    pub api: String,
    pub css: String,
    pub font: String,
    pub app_js: String,
    pub directory_js: String,
    pub edit_js: String,
    pub photos_js: String,
    pub wasm: String,
    // The rest depends on the data and is filled in by `pages`.
    #[serde(skip)]
    pub restaurants_json: String,
    #[serde(skip)]
    pub search_json: String,
    /// This struct as JSON, for the edit page to pass back to `save`.
    #[serde(skip)]
    pub json: String,
}

impl Ctx {
    fn owner(&self) -> &str {
        self.repo.split('/').next().unwrap_or_default()
    }
    /// True when saves go to `site serve` on this computer instead of GitHub.
    fn local(&self) -> bool {
        self.api.starts_with('/')
    }
    fn api_origin(&self) -> &str {
        self.api.trim_end_matches("/graphql")
    }
}

/// Panel backgrounds, top and bottom colour. Cards take them in the order they were added.
const GRADIENTS: [(&str, &str); 8] = [
    ("#6759dd", "#bda5ff"),
    ("#ecae08", "#f5e0a4"),
    ("#e03a63", "#ffa98e"),
    ("#cbe54e", "#e3f0a6"),
    ("#ae5fb7", "#c982d0"),
    ("#2f7df0", "#a3cdf8"),
    ("#565c61", "#a9aaac"),
    ("#17a562", "#a5ebb9"),
];
/// The same colours as the Tailwind theme, for drawing and for list rows.
const PILLS: [(&str, &str); 7] = [
    ("#e6ea3a", "bg-lemon"),
    ("#31c76b", "bg-mint"),
    ("#f58042", "bg-tangerine"),
    ("#8090f8", "bg-iris"),
    ("#f594c2", "bg-rose"),
    ("#f4615f", "bg-cherry"),
    ("#9ac6f4", "bg-sky"),
];

/// A capsule in the drawing shown when there is no photo.
struct Pill<'a> {
    x: i32,
    y: i32,
    angle: i32,
    width: usize,
    size: usize,
    fill: &'static str,
    label: &'a str,
}

/// Five tumbling capsules, the front ones carrying the best dishes.
fn pills<'a>(dishes: &[&'a str], number: usize) -> Vec<Pill<'a>> {
    // Back to front.
    const SLOTS: [[(i32, i32, i32); 5]; 3] = [
        [
            (272, 118, 68),
            (62, 292, 74),
            (176, 128, -34),
            (150, 226, 24),
            (182, 316, -12),
        ],
        [
            (86, 128, -72),
            (270, 268, 80),
            (196, 108, 16),
            (160, 212, -28),
            (164, 312, 9),
        ],
        [
            (250, 96, -52),
            (258, 262, 60),
            (110, 134, 58),
            (190, 206, -10),
            (160, 318, 18),
        ],
    ];
    SLOTS[number % SLOTS.len()]
        .iter()
        .enumerate()
        .map(|(i, &(x, y, angle))| {
            // Only the two front capsules are clear of the others.
            let label = if i >= 3 {
                dishes.get(4 - i).copied().unwrap_or("")
            } else {
                ""
            };
            let letters = label.chars().count().max(1);
            let size = (490 / letters).clamp(13, 34);
            Pill {
                x,
                y,
                angle,
                width: (letters * size * 11 / 20 + 56).clamp(190, 330),
                size,
                fill: PILLS[(number * 3 + i) % PILLS.len()].0,
                label,
            }
        })
        .collect()
}

/// A restaurant with its totals, ready to print.
struct Place<'a> {
    r: &'a Restaurant,
    number: usize,
    images: Vec<String>,
    bills: Vec<String>,
    from: &'static str,
    to: &'static str,
    pills: Vec<Pill<'a>>,
    art_label: String,
    ratings: Vec<Line<'a>>,
    url: String,
    location: String,
    rating: Option<f64>,
    score: String,
    per_person: Option<f64>,
    per_person_label: String,
    bill: String,
    /// Day of the last visit, for people. Empty if unknown.
    date: String,
    hygiene: Option<f64>,
    vfm: Option<f64>,
}

impl Place<'_> {
    /// Sortable number for a data attribute, empty when unknown.
    fn num(&self, v: &Option<f64>) -> String {
        v.map_or(String::new(), |v| format!("{v:.4}"))
    }
}

struct Line<'a> {
    name: &'a str,
    score: String,
    comment: &'a str,
    /// Marker position on the track in percent, empty for NA.
    x: String,
    shift: String,
}

fn line<'a>(name: &'a str, value: Option<f64>, comment: &'a str) -> Line<'a> {
    Line {
        name,
        score: value.map_or("NA".into(), |v| score(Some(v))),
        comment,
        x: value.map_or(String::new(), |v| format!("{:.1}", v.max(0.0) * 20.0)),
        // Pulls the 6px marker back so that it ends where the track does.
        shift: format!("{:.1}", value.unwrap_or(0.0).max(0.0) * -1.2),
    }
}

/// A ranked list on the statistics page.
struct Ranking {
    title: &'static str,
    rows: Vec<Row>,
}

struct Row {
    name: String,
    value: String,
    url: Option<String>,
    color: &'static str,
}

#[derive(Template)]
#[template(path = "index.html")]
struct Index<'a> {
    s: &'a Ctx,
    restaurants: String,
    average: String,
    has_average: bool,
    places: &'a [Place<'a>],
    /// Most used first, with the number of places.
    cuisines: Vec<(&'a str, usize)>,
    cities: BTreeSet<&'a str>,
}

#[derive(Template)]
#[template(path = "restaurant.html")]
struct RestaurantPage<'a> {
    s: &'a Ctx,
    p: &'a Place<'a>,
}

#[derive(Template)]
#[template(path = "statistics.html")]
struct Statistics<'a> {
    s: &'a Ctx,
    average_bill: String,
    per_person: String,
    lists: Vec<Ranking>,
}

#[derive(Template)]
#[template(path = "about.html")]
struct About<'a> {
    s: &'a Ctx,
    categories: Vec<&'a Category>,
}

#[derive(Template)]
#[template(path = "edit.html")]
struct Edit<'a> {
    s: &'a Ctx,
    cuisines: String,
    categories: Vec<&'a Category>,
}

#[derive(Template)]
#[template(path = "404.html")]
struct NotFound<'a> {
    s: &'a Ctx,
}

/// Which navigation item a page belongs to.
trait Section {
    fn section(&self) -> &'static str;
}
macro_rules! sections {
    ($($page:ident $name:literal),* $(,)?) => {$(
        impl Section for $page<'_> {
            fn section(&self) -> &'static str { $name }
        }
    )*};
}
sections!(
    Index "home", RestaurantPage "home",
    Statistics "statistics", About "about", Edit "", NotFound "",
);

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// Up to two decimals, at least one: 4.0, 3.75. The only place a rating is rounded.
fn score(v: Option<f64>) -> String {
    let Some(v) = v else {
        return "–".into();
    };
    let text = format!("{:.2}", (v * 100.0).round() / 100.0);
    text.strip_suffix('0').unwrap_or(&text).into()
}

/// Paise to rupees with Indian digit grouping: ₹1,23,456.
fn rupees(paise: Option<f64>) -> String {
    let Some(paise) = paise else {
        return "–".into();
    };
    let digits = ((paise / 100.0).round() as u64).to_string();
    let (head, tail) = digits.split_at(digits.len().saturating_sub(3));
    let mut out = String::new();
    for (i, c) in head.chars().enumerate() {
        if i > 0 && (head.len() - i).is_multiple_of(2) {
            out.push(',');
        }
        out.push(c);
    }
    if !head.is_empty() {
        out.push(',');
    }
    format!("₹{out}{tail}")
}

/// "2026-12-29" to "29 Dec 2026".
fn date_label(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    (|| {
        let mut parts = date.split('-');
        let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
        let month = MONTHS.get(m.parse::<usize>().ok()?.checked_sub(1)?)?;
        Some(format!("{} {month} {y}", d.trim_start_matches('0')))
    })()
    .unwrap_or_default()
}

fn places<'a>(data: &'a Dataset, base: &str) -> Vec<Place<'a>> {
    let mut slugs: HashMap<String, Uuid> = HashMap::new();
    let mut out: Vec<Place> = data
        .restaurants
        .iter()
        .enumerate()
        .map(|(number, r)| {
            let mut slug = normalize(&r.name).replace(' ', "-");
            if slug.is_empty() || slugs.contains_key(&slug) {
                slug = format!("{slug}-{}", &r.id.to_string()[..8]);
            }
            slugs.insert(slug.clone(), r.id);

            let urls =
                |files: &[String]| files.iter().map(|f| format!("{base}/assets/{f}")).collect();
            let value = |id: &str| (*r.ratings.get(id)?).map(|s| f64::from(s) / 100.0);
            let rating = overall(r, &data.categories);
            let per_person = per_person_paise(r);
            let dishes: Vec<&str> = r.best_dishes.iter().map(String::as_str).collect();
            let (from, to) = GRADIENTS[number % GRADIENTS.len()];
            Place {
                r,
                number,
                images: urls(&r.images),
                bills: urls(&r.bills),
                from,
                to,
                pills: pills(&dishes, number),
                art_label: if dishes.is_empty() {
                    "Coloured shapes".into()
                } else {
                    format!("Best dishes: {}", dishes.join(", "))
                },
                ratings: data
                    .categories
                    .iter()
                    .filter(|c| c.enabled)
                    .map(|c| {
                        let comment = r.rating_comments.get(&c.id).map_or("", String::as_str);
                        line(&c.name, value(&c.id), comment)
                    })
                    .collect(),
                url: format!("{base}/restaurants/{slug}/"),
                location: if normalize(&r.address).contains(&normalize(&r.city)) {
                    r.address.clone()
                } else {
                    format!("{}, {}", r.address, r.city)
                },
                rating,
                score: score(rating),
                per_person,
                per_person_label: rupees(per_person),
                bill: rupees(r.bill_amount_paise.map(|p| p as f64)),
                date: date_label(r.visited_at.as_deref().unwrap_or_default()),
                hygiene: value("hygiene"),
                vfm: value("vfm"),
            }
        })
        .collect();
    out.sort_by(|a, b| by_number(b.rating, a.rating).then_with(|| a.r.name.cmp(&b.r.name)));
    out
}

/// Ascending, with unknown values lowest.
fn by_number(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    let known = |v: Option<f64>| v.unwrap_or(f64::NEG_INFINITY);
    known(a).total_cmp(&known(b))
}

/// The top ten places by one measure, leaving out places without it.
fn ranking(
    title: &'static str,
    places: &[Place],
    measure: impl Fn(&Place) -> Option<f64>,
    label: impl Fn(&Place) -> String,
) -> Ranking {
    let mut found: Vec<(&Place, f64)> = places
        .iter()
        .filter_map(|p| Some((p, measure(p)?)))
        .collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ranking {
        title,
        rows: found
            .iter()
            .take(10)
            .enumerate()
            .map(|(i, (p, _))| Row {
                name: p.r.name.clone(),
                value: label(p),
                url: Some(p.url.clone()),
                color: PILLS[i % PILLS.len()].1,
            })
            .collect(),
    }
}

fn cuisines(places: &[Place]) -> Ranking {
    let mut groups: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for p in places {
        for c in &p.r.cuisine {
            groups.entry(c).or_default().extend(p.rating);
        }
    }
    let mut found: Vec<(&str, f64)> = groups
        .into_iter()
        .filter_map(|(name, ratings)| Some((name, mean(ratings)?)))
        .collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ranking {
        title: "Best cuisines",
        rows: found
            .iter()
            .take(10)
            .enumerate()
            .map(|(i, (name, rating))| Row {
                name: (*name).into(),
                value: score(Some(*rating)),
                url: None,
                color: PILLS[i % PILLS.len()].1,
            })
            .collect(),
    }
}

/// Everything on the site that depends on the data.
pub struct Site {
    /// Path and content.
    pub files: Vec<(String, String)>,
    /// Page address of each restaurant.
    pub urls: HashMap<Uuid, String>,
    /// Changes whenever the data does.
    pub version: String,
}

pub fn pages(data: &Dataset, mut s: Ctx) -> Result<Site> {
    let text = |e: serde_json::Error| e.to_string();
    let mut files: Vec<(String, String)> = Vec::new();
    let base = s.base.clone();
    // Safe inside a <script> block.
    s.json = serde_json::to_string(&s)
        .map_err(text)?
        .replace('<', "\\u003c");

    let search: Vec<_> = data
        .restaurants
        .iter()
        .map(|r| {
            let mut text = vec![r.name.as_str(), &r.address, &r.city];
            text.extend(r.cuisine.iter().map(String::as_str));
            text.extend(r.best_dishes.iter().map(String::as_str));
            text.extend([r.verdict.as_str(), &r.notes]);
            (r.id, text.join(" \n "))
        })
        .collect();
    let mut asset = |name: &str, body: String| {
        let path = format!("assets/{name}.{}.json", hash(body.as_bytes()));
        let url = format!("{base}/{path}");
        files.push((path, body));
        url
    };
    let restaurants_json = serde_json::to_string(&data.restaurants).map_err(text)?;
    let categories_json = serde_json::to_string(&data.categories).map_err(text)?;
    let version = hash([&*restaurants_json, &categories_json].concat().as_bytes());
    s.restaurants_json = asset("restaurants", restaurants_json);
    s.search_json = asset("search", serde_json::to_string(&search).map_err(text)?);
    files.push(("version.json".into(), format!("\"{version}\"")));

    let mut page = |path: &str, template: &dyn askama::DynTemplate| -> Result<()> {
        let html = template.dyn_render().map_err(|e| e.to_string())?;
        files.push((path.into(), html));
        Ok(())
    };
    let places = places(data, &base);
    let average = mean(places.iter().filter_map(|p| p.rating));
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for c in data.restaurants.iter().flat_map(|r| &r.cuisine) {
        *counts.entry(c).or_default() += 1;
    }
    let mut used: Vec<_> = counts.into_iter().collect();
    used.sort_by_key(|(_, n)| std::cmp::Reverse(*n)); // stable, so ties stay alphabetical
    page(
        "index.html",
        &Index {
            s: &s,
            restaurants: plural(data.restaurants.len(), "restaurant"),
            average: score(average),
            has_average: average.is_some(),
            places: &places,
            cuisines: used,
            cities: places.iter().map(|p| p.r.city.as_str()).collect(),
        },
    )?;
    for p in &places {
        let path = format!("{}index.html", &p.url[base.len() + 1..]);
        page(&path, &RestaurantPage { s: &s, p })?;
    }

    let mut lists = vec![
        ranking("Highest rated", &places, |p| p.rating, |p| p.score.clone()),
        cuisines(&places),
        ranking("Best value for money", &places, |p| p.vfm, |p| score(p.vfm)),
    ];
    lists.retain(|l| !l.rows.is_empty());
    page(
        "statistics/index.html",
        &Statistics {
            s: &s,
            average_bill: rupees(mean(
                data.restaurants
                    .iter()
                    .filter_map(|r| r.bill_amount_paise.map(|p| p as f64)),
            )),
            per_person: rupees(mean(data.restaurants.iter().filter_map(per_person_paise))),
            lists,
        },
    )?;
    let categories: Vec<&Category> = data.categories.iter().filter(|c| c.enabled).collect();
    page(
        "about/index.html",
        &About {
            s: &s,
            categories: categories.clone(),
        },
    )?;
    page(
        "edit/index.html",
        &Edit {
            s: &s,
            cuisines: serde_json::to_string(&GROUPS).map_err(text)?,
            categories,
        },
    )?;
    page("404.html", &NotFound { s: &s })?;

    Ok(Site {
        files,
        urls: places.iter().map(|p| (p.r.id, p.url.clone())).collect(),
        version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(rupees(Some(316_600.0)), "₹3,166");
        assert_eq!(rupees(Some(12_345_678.0)), "₹1,23,457");
        assert_eq!(rupees(Some(1_234_567_800.0)), "₹1,23,45,678");
        assert_eq!(rupees(Some(99_900.0)), "₹999");
        assert_eq!(rupees(None), "–");
        assert_eq!(score(Some(3.75)), "3.75");
        assert_eq!(score(Some(29.0 / 6.0)), "4.83");
        assert_eq!(score(Some(4.0)), "4.0");
        assert_eq!(date_label("2026-01-05"), "5 Jan 2026");
        assert_eq!(date_label(""), "");
    }
}
