//! Order of the repository tabs: pinned tabs always form a group on the left.

/// Number of pinned tabs, which are the first ones.
fn pinned_count<T>(items: &[T], is_pinned: &impl Fn(&T) -> bool) -> usize {
    items.iter().take_while(|t| is_pinned(t)).count()
}

/// Puts the pinned tabs first, otherwise keeping the order.
pub fn group_pinned<T>(items: &mut Vec<T>, is_pinned: impl Fn(&T) -> bool) {
    let (mut pinned, rest): (Vec<T>, Vec<T>) = items.drain(..).partition(|t| is_pinned(t));
    pinned.extend(rest);
    *items = pinned;
}

/// Moves the tab at `from` towards `to`, staying inside its group (pinned or not).
/// Returns where it ended up.
pub fn move_tab<T>(items: &mut Vec<T>, from: usize, to: usize, is_pinned: impl Fn(&T) -> bool) -> usize {
    if from >= items.len() {
        return from;
    }
    let pinned = pinned_count(items, &is_pinned);
    let range = if from < pinned { 0..pinned } else { pinned..items.len() };
    let to = to.clamp(range.start, range.end - 1);
    let t = items.remove(from);
    items.insert(to, t);
    to
}

/// Where a tab dragged from `from` lands when the pointer is at `x`, given the tabs' horizontal
/// centres: before the first tab whose centre is right of the pointer.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    centres.iter().enumerate().filter(|&(i, &c)| i != from && c < x).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinned(t: &&str) -> bool {
        t.starts_with('P')
    }

    #[test]
    fn pinned_tabs_are_grouped_first_in_order() {
        let mut v = vec!["a", "P1", "b", "P2"];
        group_pinned(&mut v, pinned);
        assert_eq!(v, ["P1", "P2", "a", "b"]);
    }

    #[test]
    fn moves_stay_inside_their_group() {
        let mut v = vec!["P1", "P2", "a", "b", "c"];
        assert_eq!(move_tab(&mut v, 4, 2, pinned), 2);
        assert_eq!(v, ["P1", "P2", "c", "a", "b"]);
        // an unpinned tab cannot go among the pinned ones
        assert_eq!(move_tab(&mut v, 3, 0, pinned), 2);
        assert_eq!(v, ["P1", "P2", "a", "c", "b"]);
        // a pinned tab cannot leave the pinned group
        assert_eq!(move_tab(&mut v, 0, 4, pinned), 1);
        assert_eq!(v, ["P2", "P1", "a", "c", "b"]);
        assert_eq!(move_tab(&mut v, 9, 0, pinned), 9, "out of range is ignored");
    }

    #[test]
    fn drop_position_from_the_pointer() {
        let centres = [10.0, 30.0, 50.0, 70.0];
        assert_eq!(drop_index(&centres, 0, 5.0), 0);
        assert_eq!(drop_index(&centres, 0, 35.0), 1, "past one other tab");
        assert_eq!(drop_index(&centres, 3, 35.0), 2);
        assert_eq!(drop_index(&centres, 1, 100.0), 3, "to the end");
    }
}
