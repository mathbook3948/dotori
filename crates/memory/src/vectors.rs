/// The longest text sent for one vector, in characters.
pub(crate) const LONGEST: usize = 2000;

/// Joins ranked lists so an item high in either list comes first, by reciprocal rank fusion.
pub(crate) fn fuse(lists: &[Vec<String>], count: usize) -> Vec<String> {
    let mut scores: Vec<(&String, f64)> = Vec::new();
    for list in lists {
        for (rank, item) in list.iter().enumerate() {
            let score = 1.0 / (60.0 + rank as f64);
            match scores.iter_mut().find(|(known, _)| *known == item) {
                Some((_, total)) => *total += score,
                None => scores.push((item, score)),
            }
        }
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    scores
        .into_iter()
        .take(count)
        .map(|(item, _)| item.clone())
        .collect()
}

#[cfg(test)]
#[path = "vectors.test.rs"]
mod tests;
