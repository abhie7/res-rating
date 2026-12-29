//! Writes the finished website to `dist/`.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
    process::Command,
};

use askama::Template;
use domain::{
    Category, Dataset, Restaurant, Uuid, Visit, calculated_rating, mean, normalize,
    per_person_paise, visit_rating,
};
use serde::Serialize;

use crate::Result;

/// Values every page needs.
struct Ctx {
    site_url: String,
    base: String,
    repo: String,
    css: String,
    font: String,
    app_js: String,
    directory_js: String,
    edit_js: String,
    restaurants_json: String,
    visits_json: String,
    search_json: String,
}

impl Ctx {
    fn owner(&self) -> &str {
        self.repo.split('/').next().unwrap_or_default()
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
    image: Option<String>,
    from: &'static str,
    to: &'static str,
    pills: Vec<Pill<'a>>,
    art_label: String,
    /// Average category scores shown on the card.
    summary: Vec<Line<'a>>,
    url: String,
    location: String,
    cuisine: String,
    rating: Option<f64>,
    score: String,
    visits: Vec<Meal<'a>>,
    per_person: Option<f64>,
    per_person_label: String,
    average_bill: String,
    last: String,
    hygiene: Option<f64>,
    vfm: Option<f64>,
    dishes: Vec<&'a str>,
}

impl Place<'_> {
    /// Sortable number for a data attribute, empty when unknown.
    fn num(&self, v: &Option<f64>) -> String {
        v.map_or(String::new(), |v| format!("{v:.4}"))
    }
    fn meals(&self) -> String {
        plural(self.visits.len(), "visit")
    }
}

struct Meal<'a> {
    v: &'a Visit,
    date: String,
    rating: Option<f64>,
    score: String,
    calculated: String,
    differs: bool,
    bill: String,
    per_person: String,
    ratings: Vec<Line<'a>>,
}

impl Meal<'_> {
    fn out_of_five(&self) -> String {
        if self.rating.is_some() {
            format!("{} out of 5", self.score)
        } else {
            "Not rated".into()
        }
    }
}

struct Line<'a> {
    name: &'a str,
    score: String,
    comment: &'a str,
    /// Marker position on the track in percent, empty for NA.
    x: String,
}

fn line<'a>(name: &'a str, value: Option<f64>, comment: &'a str) -> Line<'a> {
    Line {
        name,
        score: value.map_or("NA".into(), |v| score(Some(v))),
        comment,
        // The marker is a few pixels wide, so stop short of the end.
        x: value.map_or(String::new(), |v| format!("{:.1}", v / 5.0 * 96.0)),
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
    visits: String,
    average: String,
    has_average: bool,
    places: &'a [Place<'a>],
    cuisines: BTreeSet<&'a str>,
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
fn date_label(date: Option<&str>) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    date.and_then(|d| {
        let mut parts = d.split('-');
        let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
        let month = MONTHS.get(m.parse::<usize>().ok()?.checked_sub(1)?)?;
        Some(format!("{} {month} {y}", d.trim_start_matches('0')))
    })
    .unwrap_or_else(|| "Date not recorded".into())
}

fn meal<'a>(v: &'a Visit, data: &'a Dataset) -> Meal<'a> {
    let calculated = score(calculated_rating(v, &data.categories));
    let rating = visit_rating(v, &data.categories);
    Meal {
        v,
        date: date_label(v.visited_at.as_deref()),
        rating,
        score: score(rating),
        differs: v.legacy_overall_rating.is_some() && calculated != score(rating),
        calculated,
        bill: rupees(v.bill_amount_paise.map(|p| p as f64)),
        per_person: rupees(per_person_paise(v)),
        ratings: data
            .categories
            .iter()
            .filter(|c| v.ratings.contains_key(&c.id))
            .map(|c| {
                line(
                    &c.name,
                    v.ratings[&c.id].map(|h| f64::from(h) / 100.0),
                    v.rating_comments.get(&c.id).map_or("", String::as_str),
                )
            })
            .collect(),
    }
}

/// Newest first. Undated visits go last, then by when they were recorded.
fn recency(v: &Visit) -> (&str, &str) {
    (v.visited_at.as_deref().unwrap_or(""), &v.created_at)
}

fn places<'a>(data: &'a Dataset, base: &str, images: &HashMap<String, String>) -> Vec<Place<'a>> {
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

            let mut visits: Vec<&Visit> = data
                .visits
                .iter()
                .filter(|v| v.restaurant_id == r.id)
                .collect();
            visits.sort_by(|a, b| recency(b).cmp(&recency(a)));
            let average = |id: &str| {
                mean(
                    visits
                        .iter()
                        .filter_map(|v| (*v.ratings.get(id)?).map(|s| f64::from(s) / 100.0)),
                )
            };
            let mut seen = BTreeSet::new();
            let rating = mean(
                visits
                    .iter()
                    .filter_map(|v| visit_rating(v, &data.categories)),
            );
            let per_person = mean(visits.iter().filter_map(|v| per_person_paise(v)));
            let dishes: Vec<&str> = visits
                .iter()
                .flat_map(|v| &v.best_dishes)
                .filter(|d| seen.insert(normalize(d)))
                .map(String::as_str)
                .collect();
            let (from, to) = GRADIENTS[number % GRADIENTS.len()];
            Place {
                r,
                number,
                image: r.image.as_ref().and_then(|i| images.get(i)).cloned(),
                from,
                to,
                pills: pills(&dishes, number),
                art_label: if dishes.is_empty() {
                    "Coloured shapes".into()
                } else {
                    format!("Best dishes: {}", dishes.join(", "))
                },
                summary: ["taste", "quality", "portion", "ambience", "vfm"]
                    .iter()
                    .filter_map(|id| data.categories.iter().find(|c| c.id == *id && c.enabled))
                    .map(|c| line(&c.name, average(&c.id), ""))
                    .collect(),
                url: format!("{base}/restaurants/{slug}/"),
                location: if normalize(&r.address).contains(&normalize(&r.city)) {
                    r.address.clone()
                } else {
                    format!("{}, {}", r.address, r.city)
                },
                cuisine: r.cuisine.join(", "),
                rating,
                score: score(rating),
                per_person,
                per_person_label: rupees(per_person),
                average_bill: rupees(mean(
                    visits
                        .iter()
                        .filter_map(|v| v.bill_amount_paise.map(|p| p as f64)),
                )),
                last: visits
                    .first()
                    .and_then(|v| v.visited_at.clone())
                    .unwrap_or_default(),
                hygiene: average("hygiene"),
                vfm: average("vfm"),
                dishes,
                visits: visits.iter().map(|v| meal(v, data)).collect(),
            }
        })
        .collect();
    out.sort_by(|a, b| by_number(b.rating, a.rating).then_with(|| a.r.name.cmp(&b.r.name)));
    out
}

/// Ascending, with unknown values lowest.
fn by_number(a: Option<f64>, b: Option<f64>) -> std::cmp::Ordering {
    a.unwrap_or(-1.0).total_cmp(&b.unwrap_or(-1.0))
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

/// Collects output files and remembers their names for the offline cache.
struct Output<'a> {
    dir: &'a Path,
    base: String,
    urls: Vec<String>,
    /// Everything written so far, for the service worker's version.
    digest: Vec<u8>,
}

fn hash(bytes: &[u8]) -> String {
    let id = Uuid::new_v5(&Uuid::NAMESPACE_URL, bytes);
    id.simple().to_string()[..10].to_string()
}

impl Output<'_> {
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<()> {
        let file = self.dir.join(path);
        let fail = |e| format!("{}: {e}", file.display());
        fs::create_dir_all(file.parent().unwrap_or(self.dir)).map_err(fail)?;
        fs::write(&file, bytes).map_err(fail)
    }

    fn cached(&mut self, path: &str, bytes: &[u8]) -> Result<String> {
        self.write(path, bytes)?;
        self.digest.extend(hash(bytes).bytes());
        let url = format!("{}/{}", self.base, path.trim_end_matches("index.html"));
        self.urls.push(url.clone());
        Ok(url)
    }

    /// Writes `assets/name.HASH.ext`, so browsers can keep it for good.
    fn asset(&mut self, name: &str, ext: &str, bytes: &[u8]) -> Result<String> {
        self.cached(&format!("assets/{name}.{}.{ext}", hash(bytes)), bytes)
    }

    fn json<T: Serialize>(&mut self, name: &str, value: &T) -> Result<String> {
        let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
        self.asset(name, "json", &bytes)
    }

    fn page(&mut self, path: &str, template: &impl Template) -> Result<()> {
        let html = template.render().map_err(|e| e.to_string())?;
        self.cached(path, html.as_bytes()).map(|_| ())
    }
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_text(path: &Path) -> Result<String> {
    String::from_utf8(read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn tailwind(root: &Path) -> Result<String> {
    let bin = root.join(".tools/tailwindcss");
    let bin = bin
        .canonicalize()
        .map_err(|_| "Tailwind is missing. Run scripts/tailwind.sh first.".to_string())?;
    let out = Command::new(bin)
        .args(["--input", "static/app.css", "--minify"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("Tailwind: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

pub fn build(root: &Path, data: &Dataset) -> Result<()> {
    let env = |name: &str, default: &str| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.into())
    };
    let site_url = env("SITE_URL", "https://abhie7.github.io/res-rating")
        .trim_end_matches('/')
        .to_string();
    let host_and_path = site_url
        .split_once("://")
        .ok_or("SITE_URL must start with https://")?
        .1;
    let base = host_and_path
        .split_once('/')
        .map_or(String::new(), |(_, path)| format!("/{path}"));

    let dist = root.join("dist");
    if dist.exists() {
        fs::remove_dir_all(&dist).map_err(|e| format!("dist: {e}"))?;
    }
    let stat = root.join("static");
    let mut out = Output {
        dir: &dist,
        base: base.clone(),
        urls: vec![],
        digest: vec![],
    };

    let font = out.asset(
        "host-grotesk",
        "woff2",
        &read(&stat.join("host-grotesk.woff2"))?,
    )?;
    let mono = out.asset(
        "geist-mono",
        "woff2",
        &read(&stat.join("geist-mono.woff2"))?,
    )?;
    let css = tailwind(root)?
        .replace("host-grotesk.woff2", &font)
        .replace("geist-mono.woff2", &mono);

    // Photos are saved for offline use when seen, not up front, so they stay off the list.
    let mut images = HashMap::new();
    for name in data.restaurants.iter().filter_map(|r| r.image.as_ref()) {
        let bytes = read(&root.join("data/images").join(name))?;
        let path = format!(
            "assets/{}.{}.jpg",
            name.trim_end_matches(".jpg"),
            hash(&bytes)
        );
        out.write(&path, &bytes)?;
        images.insert(name.clone(), format!("{base}/{path}"));
    }
    let search: Vec<_> = data
        .restaurants
        .iter()
        .map(|r| {
            let mut text = vec![r.name.as_str(), &r.address, &r.city];
            text.extend(r.cuisine.iter().map(String::as_str));
            for v in data.visits.iter().filter(|v| v.restaurant_id == r.id) {
                text.extend(v.best_dishes.iter().map(String::as_str));
                text.extend([v.verdict.as_str(), &v.notes]);
            }
            (r.id, text.join(" \n "))
        })
        .collect();
    let mut js = |name: &str| -> Result<String> {
        let bytes = read(&stat.join(format!("js/{name}.js")))?;
        out.asset(name, "js", &bytes)
    };
    let (app_js, directory_js, edit_js) = (js("app")?, js("directory")?, js("edit")?);
    let s = Ctx {
        site_url,
        base: base.clone(),
        repo: env("GITHUB_REPOSITORY", "abhie7/res-rating"),
        css: out.asset("app", "css", css.as_bytes())?,
        font,
        app_js,
        directory_js,
        edit_js,
        restaurants_json: out.json("restaurants", &data.restaurants)?,
        visits_json: out.json("visits", &data.visits)?,
        search_json: out.json("search", &search)?,
    };

    let places = places(data, &base, &images);
    let average = mean(
        data.visits
            .iter()
            .filter_map(|v| visit_rating(v, &data.categories)),
    );
    out.page(
        "index.html",
        &Index {
            s: &s,
            restaurants: plural(data.restaurants.len(), "restaurant"),
            visits: plural(data.visits.len(), "visit"),
            average: score(average),
            has_average: average.is_some(),
            places: &places,
            cuisines: places
                .iter()
                .flat_map(|p| p.r.cuisine.iter().map(String::as_str))
                .collect(),
            cities: places.iter().map(|p| p.r.city.as_str()).collect(),
        },
    )?;
    for p in &places {
        let path = format!("{}index.html", &p.url[base.len() + 1..]);
        out.page(&path, &RestaurantPage { s: &s, p })?;
    }

    let mut lists = vec![
        ranking("Highest rated", &places, |p| p.rating, |p| p.score.clone()),
        cuisines(&places),
        ranking("Best value for money", &places, |p| p.vfm, |p| score(p.vfm)),
        ranking(
            "Most visited",
            &places,
            |p| Some(p.visits.len() as f64).filter(|n| *n > 0.0),
            |p| p.meals(),
        ),
    ];
    lists.retain(|l| !l.rows.is_empty());
    out.page(
        "statistics/index.html",
        &Statistics {
            s: &s,
            average_bill: rupees(mean(
                data.visits
                    .iter()
                    .filter_map(|v| v.bill_amount_paise.map(|p| p as f64)),
            )),
            per_person: rupees(mean(data.visits.iter().filter_map(per_person_paise))),
            lists,
        },
    )?;
    let categories: Vec<&Category> = data.categories.iter().filter(|c| c.enabled).collect();
    out.page(
        "about/index.html",
        &About {
            s: &s,
            categories: categories.clone(),
        },
    )?;
    out.page("edit/index.html", &Edit { s: &s, categories })?;
    out.page("404.html", &NotFound { s: &s })?;

    for icon in [
        "icon.svg",
        "icon-192.png",
        "icon-512.png",
        "apple-touch-icon.png",
    ] {
        let bytes = read(&stat.join("icons").join(icon))?;
        out.cached(&format!("icons/{icon}"), &bytes)?;
    }
    let manifest = read_text(&stat.join("manifest.json"))?.replace("__BASE__", &base);
    out.cached("manifest.json", manifest.as_bytes())?;
    out.write("fonts-OFL.txt", &read(&stat.join("fonts-OFL.txt"))?)?;

    // Last, because it lists everything above.
    let worker = read_text(&stat.join("sw.js"))?;
    out.digest.extend(worker.bytes());
    let version = hash(&out.digest);
    let urls = serde_json::to_string(&out.urls).map_err(|e| e.to_string())?;
    let worker = worker
        .replace("__VERSION__", &version)
        .replace("__BASE__", &base)
        .replace("[\"__FILES__\"]", &urls);
    out.write("sw.js", worker.as_bytes())?;
    println!("Built {} files for {}", out.urls.len() + 2, s.site_url);
    Ok(())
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
        assert_eq!(date_label(Some("2026-01-05")), "5 Jan 2026");
        assert_eq!(date_label(None), "Date not recorded");
    }
}
