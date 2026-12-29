use crate::{Category, Visit};

/// Weighted mean of the scored, enabled categories out of 5. NA is left out.
pub fn calculated_rating(visit: &Visit, categories: &[Category]) -> Option<f64> {
    let (sum, weight) = categories
        .iter()
        .filter(|c| c.enabled)
        .filter_map(|c| Some((c.weight, (*visit.ratings.get(&c.id)?)?)))
        .fold((0i64, 0i64), |(sum, total), (w, score)| {
            (sum + i64::from(w) * i64::from(score), total + i64::from(w))
        });
    (weight > 0).then_some(sum as f64 / (weight as f64 * 100.0))
}

/// The rating that counts: the one written at the time if there is one, else the calculated one.
pub fn visit_rating(visit: &Visit, categories: &[Category]) -> Option<f64> {
    visit
        .legacy_overall_rating
        .or_else(|| calculated_rating(visit, categories))
}

/// Arithmetic mean, or `None` when there is nothing to average.
pub fn mean(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values
        .into_iter()
        .fold((0.0, 0u32), |(sum, n), v| (sum + v, n + 1));
    (n > 0).then(|| sum / f64::from(n))
}

pub fn per_person_paise(visit: &Visit) -> Option<f64> {
    match (visit.bill_amount_paise, visit.people_count) {
        (Some(bill), Some(people)) if people > 0 => Some(bill as f64 / f64::from(people)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::tests::{categories, visit};

    #[test]
    fn kopitiam_lah_matches_its_handwritten_rating() {
        let v = visit(&[
            Some(450),
            None,
            Some(450),
            Some(350),
            Some(400),
            Some(400),
            Some(400),
            Some(400),
            Some(350),
            Some(400),
            Some(300),
            Some(500),
        ]);
        assert_eq!(calculated_rating(&v, &categories(12)), Some(4.0));
    }

    #[test]
    fn na_is_excluded_and_empty_has_no_rating() {
        let c = categories(3);
        assert_eq!(
            calculated_rating(&visit(&[Some(500), None, Some(400)]), &c),
            Some(4.5)
        );
        assert_eq!(calculated_rating(&visit(&[None, None]), &c), None);
        assert_eq!(calculated_rating(&visit(&[]), &c), None);
        // Zero and below are real scores, not NA.
        assert_eq!(
            calculated_rating(&visit(&[Some(300), Some(0), Some(-200)]), &c),
            Some(1.0 / 3.0)
        );
    }

    #[test]
    fn weights_apply_and_disabled_categories_do_not() {
        let mut c = categories(3);
        c[0].weight = 3;
        c[2].enabled = false;
        let v = visit(&[Some(500), Some(100), Some(100)]);
        assert_eq!(calculated_rating(&v, &c), Some(4.0));
    }

    #[test]
    fn handwritten_rating_wins() {
        let mut v = visit(&[Some(100)]);
        v.legacy_overall_rating = Some(4.25);
        assert_eq!(visit_rating(&v, &categories(1)), Some(4.25));
    }

    #[test]
    fn money_and_means() {
        let mut v = visit(&[]);
        assert_eq!(per_person_paise(&v), None);
        v.bill_amount_paise = Some(316_600);
        v.people_count = Some(2);
        assert_eq!(per_person_paise(&v), Some(158_300.0));
        assert_eq!(mean([4.0, 5.0]), Some(4.5));
        assert_eq!(mean([]), None);
    }
}
