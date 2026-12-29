//! Turns GitHub issue-form submissions into dataset changes.

use std::{collections::HashMap, path::Path};

use domain::{Dataset, Restaurant, Source, Uuid, Visit, is_date, normalize, stable_id};
use serde::{Deserialize, Serialize};

use crate::{Result, store};

/// Shape of `gh issue list --json number,body,author,labels,createdAt,updatedAt`.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Issue {
    number: u64,
    body: String,
    author: Author,
    labels: Vec<Label>,
    created_at: String,
    updated_at: String,
}
#[derive(Deserialize, Clone)]
struct Author {
    login: String,
}
#[derive(Deserialize, Clone)]
struct Label {
    name: String,
}

#[derive(Serialize, Default)]
struct Report {
    accepted: Vec<u64>,
    rejected: Vec<Rejection>,
}
#[derive(Serialize)]
struct Rejection {
    number: u64,
    reason: String,
}

type Apply = fn(&mut Dataset, &Issue, &Fields) -> Result<()>;

/// Label that marks each operation, its field headings in form order, and its handler.
/// Headings must match `.github/ISSUE_TEMPLATE/` (a test checks this).
const OPERATIONS: [(&str, &[&str], Apply); 4] = [
    (
        "add-restaurant",
        &[
            "Name",
            "Address",
            "City",
            "Country",
            "Cuisine",
            "Coordinates",
            "Place ID",
        ],
        add_restaurant,
    ),
    (
        "add-visit",
        &[
            "Restaurant",
            "Visit date",
            "Total bill",
            "Number of people",
            "Ratings",
            "Best dishes",
            "Verdict",
            "Notes",
        ],
        add_visit,
    ),
    (
        "edit-visit",
        &[
            "Visit ID",
            "Version",
            "Visit date",
            "Total bill",
            "Number of people",
            "Ratings",
            "Best dishes",
            "Verdict",
            "Notes",
            "Reason",
        ],
        edit_visit,
    ),
    (
        "delete-record",
        &["Record ID", "Record type", "Reason"],
        delete_record,
    ),
];

struct Fields(HashMap<&'static str, String>);

impl Fields {
    /// Reads the headings in order, so a value can't pose as an earlier field.
    fn parse(body: &str, headings: &[&'static str]) -> Result<Self> {
        let body = body.replace("\r\n", "\n");
        let lines: Vec<&str> = body.lines().collect();
        let mut starts = Vec::new();
        let mut from = 0;
        for h in headings {
            let wanted = format!("### {h}");
            let at = lines[from..]
                .iter()
                .position(|l| l.trim_end() == wanted)
                .ok_or_else(|| format!("The \"{h}\" field is missing. Use the form."))?;
            starts.push(from + at);
            from += at + 1;
        }
        let mut fields = HashMap::new();
        for (i, h) in headings.iter().enumerate() {
            let end = starts.get(i + 1).copied().unwrap_or(lines.len());
            let value = lines[starts[i] + 1..end].join("\n").trim().to_string();
            fields.insert(
                *h,
                if value == "_No response_" {
                    String::new()
                } else {
                    value
                },
            );
        }
        Ok(Self(fields))
    }

    fn get(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }

    fn required(&self, name: &str) -> Result<&str> {
        match self.get(name) {
            "" => Err(format!("{name} is required.")),
            v => Ok(v),
        }
    }
}

fn list(s: &str, separators: &[char]) -> Vec<String> {
    s.split(separators)
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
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

/// "4.5" to 45. NA to `None`.
fn score(s: &str) -> Result<Option<u8>> {
    if s.eq_ignore_ascii_case("na") {
        return Ok(None);
    }
    let bad = || format!("\"{s}\" is not a rating. Use 0.1 to 5, one decimal at most, or NA.");
    let (whole, tenth) = s.split_once('.').unwrap_or((s, "0"));
    let digit = |x: &str| match x.as_bytes() {
        [b @ b'0'..=b'9'] => Some(b - b'0'),
        _ => None,
    };
    let value = digit(whole).zip(digit(tenth)).map(|(w, t)| w * 10 + t);
    value
        .filter(|v| (1..=50).contains(v))
        .map(Some)
        .ok_or_else(bad)
}

/// One "category: score" per line.
fn ratings(s: &str, data: &Dataset) -> Result<Vec<(String, Option<u8>)>> {
    let mut out: Vec<(String, Option<u8>)> = Vec::new();
    for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("\"{line}\" should look like \"taste: 4.5\"."))?;
        let id = normalize(name).replace(' ', "_");
        if !data.categories.iter().any(|c| c.id == id && c.enabled) {
            return Err(format!("\"{}\" is not a rating category.", name.trim()));
        }
        if out.iter().any(|(seen, _)| *seen == id) {
            return Err(format!("\"{}\" is rated twice.", name.trim()));
        }
        out.push((id, score(value.trim())?));
    }
    Ok(out)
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

/// Accepts an ID or a name, so a visit can follow a restaurant added moments earlier.
fn find_restaurant(data: &Dataset, wanted: &str) -> Result<Uuid> {
    if let Ok(id) = wanted.parse::<Uuid>() {
        return if data.restaurants.iter().any(|r| r.id == id) {
            Ok(id)
        } else {
            Err(format!("No restaurant has the ID {id}."))
        };
    }
    let name = normalize(wanted);
    let mut matches = data
        .restaurants
        .iter()
        .filter(|r| normalize(&r.name) == name);
    match (matches.next(), matches.next()) {
        (Some(r), None) => Ok(r.id),
        (None, _) => Err(format!(
            "No restaurant is called \"{wanted}\". Add the restaurant first."
        )),
        _ => Err(format!(
            "Several restaurants are called \"{wanted}\". Use the restaurant ID instead."
        )),
    }
}

fn add_restaurant(data: &mut Dataset, issue: &Issue, f: &Fields) -> Result<()> {
    let (latitude, longitude) = coordinates(f.get("Coordinates"))?;
    data.restaurants.push(Restaurant {
        id: stable_id("restaurant", &format!("issue/{}", issue.number)),
        name: f.required("Name")?.into(),
        address: f.required("Address")?.into(),
        city: f.required("City")?.into(),
        country: f.required("Country")?.into(),
        latitude,
        longitude,
        cuisine: list(f.get("Cuisine"), &[',', '\n']),
        external_place_id: Some(f.get("Place ID").to_string()).filter(|s| !s.is_empty()),
        created_at: issue.created_at.clone(),
    });
    Ok(())
}

fn add_visit(data: &mut Dataset, issue: &Issue, f: &Fields) -> Result<()> {
    let scores = ratings(f.required("Ratings")?, data)?;
    if scores.iter().all(|(_, s)| s.is_none()) {
        return Err("Rate at least one category.".into());
    }
    let optional = |name| Some(f.get(name)).filter(|s| !s.is_empty());
    let visit = Visit {
        id: stable_id("visit", &format!("issue/{}", issue.number)),
        restaurant_id: find_restaurant(data, f.required("Restaurant")?)?,
        visited_at: optional("Visit date").map(date).transpose()?,
        bill_amount_paise: optional("Total bill").map(paise).transpose()?,
        people_count: optional("Number of people").map(people).transpose()?,
        best_dishes: list(f.get("Best dishes"), &['\n']),
        verdict: f.get("Verdict").into(),
        notes: f.get("Notes").into(),
        ratings: scores.into_iter().collect(),
        rating_comments: Default::default(),
        legacy_overall_rating: None,
        source: Source::Issue(issue.number),
        created_at: issue.created_at.clone(),
        updated_at: issue.created_at.clone(),
        version: 1,
    };
    data.visits.push(visit);
    Ok(())
}

/// Blank leaves a field alone. "-" clears it.
fn edit_visit(data: &mut Dataset, issue: &Issue, f: &Fields) -> Result<()> {
    fn change<T>(raw: &str, parse: impl Fn(&str) -> Result<T>) -> Result<Option<Option<T>>> {
        match raw {
            "" => Ok(None),
            "-" => Ok(Some(None)),
            s => parse(s).map(|v| Some(Some(v))),
        }
    }
    let id = uuid(f.required("Visit ID")?)?;
    let version = f.required("Version")?;
    let scores = ratings(f.get("Ratings"), data)?;
    let v = data
        .visits
        .iter_mut()
        .find(|v| v.id == id)
        .ok_or_else(|| format!("No visit has the ID {id}."))?;
    if version != v.version.to_string() {
        return Err(format!(
            "This visit has changed since you opened it (now version {}, you edited version {version}). Open it again and redo the edit.",
            v.version
        ));
    }
    let before = v.clone();
    if let Some(x) = change(f.get("Visit date"), date)? {
        v.visited_at = x;
    }
    if let Some(x) = change(f.get("Total bill"), paise)? {
        v.bill_amount_paise = x;
    }
    if let Some(x) = change(f.get("Number of people"), people)? {
        v.people_count = x;
    }
    if let Some(x) = change(f.get("Best dishes"), |s| Ok(list(s, &['\n'])))? {
        v.best_dishes = x.unwrap_or_default();
    }
    if let Some(x) = change(f.get("Verdict"), |s| Ok(s.to_string()))? {
        v.verdict = x.unwrap_or_default();
    }
    if let Some(x) = change(f.get("Notes"), |s| Ok(s.to_string()))? {
        v.notes = x.unwrap_or_default();
    }
    v.ratings.extend(scores);
    if *v == before {
        return Err("Nothing was changed.".into());
    }
    v.version += 1;
    v.updated_at = issue.updated_at.clone();
    Ok(())
}

fn delete_record(data: &mut Dataset, _: &Issue, f: &Fields) -> Result<()> {
    let id = uuid(f.required("Record ID")?)?;
    f.required("Reason")?;
    let before = data.visits.len() + data.restaurants.len();
    match f.required("Record type")?.to_lowercase().as_str() {
        "visit" => data.visits.retain(|v| v.id != id),
        "restaurant" => {
            let n = data.visits.iter().filter(|v| v.restaurant_id == id).count();
            if n > 0 {
                return Err(format!(
                    "This restaurant still has {n} visit(s). Delete those first."
                ));
            }
            data.restaurants.retain(|r| r.id != id);
        }
        other => {
            return Err(format!(
                "\"{other}\" is not a record type. Use visit or restaurant."
            ));
        }
    }
    if data.visits.len() + data.restaurants.len() == before {
        return Err(format!("No such record: {id}."));
    }
    Ok(())
}

fn apply(data: &Dataset, issue: &Issue) -> Result<Dataset> {
    let mut ops = OPERATIONS
        .iter()
        .filter(|(label, ..)| issue.labels.iter().any(|l| l.name == *label));
    let (Some((_, headings, handler)), None) = (ops.next(), ops.next()) else {
        return Err("The issue must have exactly one submission label.".into());
    };
    let mut next = data.clone();
    handler(&mut next, issue, &Fields::parse(&issue.body, headings)?)?;
    next.metadata.applied_issues.insert(issue.number);
    store::check(&next)?;
    Ok(next)
}

/// Applies every eligible issue, oldest first. A bad one is reported and skipped.
fn apply_all(
    data: &mut Dataset,
    mut issues: Vec<Issue>,
    owner: &str,
    trigger: Option<u64>,
) -> Report {
    issues.sort_by_key(|i| i.number);
    let mut report = Report::default();
    for issue in issues {
        let labelled = |name: &str| issue.labels.iter().any(|l| l.name == name);
        if !issue.author.login.eq_ignore_ascii_case(owner)
            || !OPERATIONS.iter().any(|(label, ..)| labelled(label))
            // Already explained. Wait for the owner to edit it.
            || (labelled("rejected") && trigger != Some(issue.number))
        {
            continue;
        }
        if data.metadata.applied_issues.contains(&issue.number) {
            report.accepted.push(issue.number);
            continue;
        }
        match apply(data, &issue) {
            Ok(next) => {
                *data = next;
                report.accepted.push(issue.number);
            }
            Err(reason) => report.rejected.push(Rejection {
                number: issue.number,
                reason,
            }),
        }
    }
    report
}

pub fn run(root: &Path, file: &Path, owner: &str, trigger: Option<u64>) -> Result<()> {
    let mut data = store::load(root)?;
    let report = apply_all(&mut data, store::read_json(file)?, owner, trigger);
    store::save(root, &data)?;
    println!(
        "{}",
        serde_json::to_string(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{Category, Metadata};

    fn empty() -> Dataset {
        Dataset {
            restaurants: vec![],
            visits: vec![],
            categories: ["taste", "waiting_time"]
                .map(|id| Category {
                    id: id.into(),
                    name: id.into(),
                    weight: 1,
                    enabled: true,
                })
                .into(),
            metadata: Metadata::default(),
        }
    }

    fn issue(number: u64, op: &str, values: &[(&str, &str)]) -> Issue {
        let headings = OPERATIONS.iter().find(|(l, ..)| *l == op).unwrap().1;
        let body = headings
            .iter()
            .map(|h| {
                let v = values
                    .iter()
                    .find(|(k, _)| k == h)
                    .map_or("_No response_", |x| x.1);
                format!("### {h}\r\n\r\n{v}")
            })
            .collect::<Vec<_>>()
            .join("\r\n\r\n");
        Issue {
            number,
            body,
            author: Author {
                login: "abhie7".into(),
            },
            labels: vec![Label { name: op.into() }],
            created_at: "2026-12-29T10:00:00Z".into(),
            updated_at: "2026-12-30T10:00:00Z".into(),
        }
    }

    fn place(number: u64) -> Issue {
        issue(
            number,
            "add-restaurant",
            &[
                ("Name", "Kopitiam Lah"),
                ("Address", "12th Main Road"),
                ("City", "Bengaluru"),
                ("Country", "India"),
                ("Cuisine", "Malaysian, Southeast Asian"),
                ("Coordinates", "12.9698, 77.6381"),
            ],
        )
    }

    fn meal(number: u64) -> Issue {
        issue(
            number,
            "add-visit",
            &[
                ("Restaurant", "kopitiam lah"),
                ("Total bill", "₹3,166.5"),
                ("Number of people", "2"),
                ("Ratings", "taste: 4.5\nWaiting Time: NA"),
                ("Best dishes", "Charsiu\nLemak Rice"),
                ("Verdict", "$(rm -rf /) `whoami` <script>\n### Not a field"),
            ],
        )
    }

    fn reject(data: &mut Dataset, i: Issue) -> String {
        let before = data.clone();
        let mut r = apply_all(data, vec![i], "abhie7", None);
        assert_eq!(*data, before, "a rejected issue changed the data");
        assert!(r.accepted.is_empty());
        r.rejected.remove(0).reason
    }

    #[test]
    fn restaurant_and_visit_in_one_batch_in_issue_order() {
        let mut d = empty();
        let r = apply_all(&mut d, vec![meal(2), place(1)], "abhie7", None);
        assert_eq!(r.accepted, [1, 2]);
        let v = &d.visits[0];
        assert_eq!(v.restaurant_id, d.restaurants[0].id);
        assert_eq!(d.restaurants[0].cuisine.len(), 2);
        assert_eq!(v.bill_amount_paise, Some(316_650));
        assert_eq!(v.ratings["taste"], Some(45));
        assert_eq!(v.ratings["waiting_time"], None);
        assert_eq!(v.verdict, "$(rm -rf /) `whoami` <script>\n### Not a field");

        // A rerun after a failed deploy reports success without applying it again.
        let before = d.clone();
        let r = apply_all(&mut d, vec![place(1), meal(2)], "abhie7", None);
        assert_eq!(r.accepted, [1, 2]);
        assert_eq!(d, before);
    }

    #[test]
    fn edit_then_delete() {
        let mut d = empty();
        apply_all(&mut d, vec![place(1), meal(2)], "abhie7", None);
        let id = d.visits[0].id.to_string();
        let edit = |n, version| {
            issue(
                n,
                "edit-visit",
                &[
                    ("Visit ID", &id),
                    ("Version", version),
                    ("Total bill", "-"),
                    ("Ratings", "waiting_time: 3"),
                ],
            )
        };
        apply_all(&mut d, vec![edit(3, "1")], "abhie7", None);
        let v = &d.visits[0];
        assert_eq!((v.version, v.bill_amount_paise), (2, None));
        assert_eq!(v.people_count, Some(2), "blank must leave a field alone");
        assert_eq!(v.ratings["taste"], Some(45));
        assert_eq!(v.ratings["waiting_time"], Some(30));
        assert_eq!(v.updated_at, "2026-12-30T10:00:00Z");
        assert!(reject(&mut d, edit(4, "1")).contains("has changed"));

        let delete = |n, id: &str, kind| {
            issue(
                n,
                "delete-record",
                &[("Record ID", id), ("Record type", kind), ("Reason", "Test")],
            )
        };
        let place_id = d.restaurants[0].id.to_string();
        assert!(reject(&mut d, delete(5, &place_id, "restaurant")).contains("still has 1"));
        assert!(reject(&mut d, delete(6, &id, "restaurant")).contains("No such record"));
        let batch = vec![delete(7, &id, "visit"), delete(8, &place_id, "restaurant")];
        assert_eq!(apply_all(&mut d, batch, "abhie7", None).accepted, [7, 8]);
        assert!(d.visits.is_empty() && d.restaurants.is_empty());
    }

    #[test]
    fn strangers_and_ordinary_issues_are_ignored() {
        let mut d = empty();
        let mut stranger = place(1);
        stranger.author.login = "someone-else".into();
        let mut ordinary = place(2);
        ordinary.labels.clear();
        let r = apply_all(&mut d, vec![stranger, ordinary], "abhie7", Some(1));
        assert!(r.accepted.is_empty() && r.rejected.is_empty());
        assert_eq!(d, empty());
    }

    #[test]
    fn rejected_issues_wait_for_an_edit() {
        let mut d = empty();
        let mut i = place(1);
        i.labels.push(Label {
            name: "rejected".into(),
        });
        let r = apply_all(&mut d, vec![i.clone()], "abhie7", Some(9));
        assert!(r.accepted.is_empty() && r.rejected.is_empty());
        assert_eq!(apply_all(&mut d, vec![i], "abhie7", Some(1)).accepted, [1]);
    }

    #[test]
    fn bad_submissions_are_explained() {
        let mut d = empty();
        apply_all(&mut d, vec![place(1)], "abhie7", None);
        assert!(reject(&mut d, place(2)).contains("already exists"));
        for (field, value, expected) in [
            ("Restaurant", "Nowhere", "No restaurant is called"),
            ("Visit date", "29/12/2026", "is not a date"),
            ("Total bill", "-5", "is not an amount"),
            ("Total bill", "1.234", "is not an amount"),
            ("Total bill", "99999999999999999999", "is not an amount"),
            ("Number of people", "0", "is not a number of people"),
            ("Ratings", "taste: 0", "is not a rating"),
            ("Ratings", "taste: 5.1", "is not a rating"),
            ("Ratings", "taste: 4.55", "is not a rating"),
            ("Ratings", "colour: 4", "is not a rating category"),
            ("Ratings", "taste: 4\ntaste: 5", "rated twice"),
            ("Ratings", "taste: NA", "at least one"),
        ] {
            let mut values = vec![("Restaurant", "Kopitiam Lah"), ("Ratings", "taste: 4")];
            values.retain(|(k, _)| *k != field);
            values.push((field, value));
            let reason = reject(&mut d, issue(3, "add-visit", &values));
            assert!(reason.contains(expected), "{field}={value}: {reason}");
        }
        let mut freeform = meal(4);
        freeform.body = "hello".into();
        assert!(reject(&mut d, freeform).contains("field is missing"));
    }

    #[test]
    fn headings_match_the_issue_templates() {
        for (op, headings, _) in OPERATIONS {
            let path = format!(
                "{}/../../.github/ISSUE_TEMPLATE/{op}.yml",
                env!("CARGO_MANIFEST_DIR")
            );
            let text = std::fs::read_to_string(&path).unwrap();
            let labels: Vec<&str> = text
                .lines()
                .filter_map(|l| l.trim().strip_prefix("label: "))
                .collect();
            assert_eq!(labels, headings, "{op}");
            assert!(text.contains(&format!("labels: [{op}]")), "{op}");
        }
    }
}
