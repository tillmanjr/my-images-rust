//! Stacking order (z-order) of a layout's windows. A layout saves each window's depth as
//! `stack` (1 = front). On load the windows appear one by one, as their images finish
//! decoding, in no particular order; each is slotted in at its saved depth among those
//! already shown, so the stack is right at every step and ends as it was saved.

/// Where a newly shown window goes among its already-shown siblings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot<K> {
    /// In front of all of them.
    Top,
    /// Directly behind this one.
    Below(K),
}

/// The slot for a window saved at depth `stack`, given the shown siblings' depths.
pub fn slot<K: Copy>(stack: u32, shown: impl IntoIterator<Item = (K, u32)>) -> Slot<K> {
    shown
        .into_iter()
        .filter(|&(_, depth)| depth < stack)
        .max_by_key(|&(_, depth)| depth)
        .map_or(Slot::Top, |(k, _)| Slot::Below(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies slots to a front-to-back list, as Windows would.
    fn arrive(order: &[u32]) -> Vec<u32> {
        let mut screen: Vec<u32> = Vec::new();
        for &depth in order {
            match slot(depth, screen.iter().map(|&d| (d, d))) {
                Slot::Top => screen.insert(0, depth),
                Slot::Below(k) => {
                    let at = screen.iter().position(|&d| d == k).unwrap();
                    screen.insert(at + 1, depth);
                }
            }
        }
        screen
    }

    fn permutations(items: &[u32]) -> Vec<Vec<u32>> {
        if items.len() <= 1 {
            return vec![items.to_vec()];
        }
        let mut all = Vec::new();
        for i in 0..items.len() {
            let mut rest = items.to_vec();
            let first = rest.remove(i);
            for mut tail in permutations(&rest) {
                tail.insert(0, first);
                all.push(tail);
            }
        }
        all
    }

    #[test]
    fn any_arrival_order_ends_as_saved() {
        for order in permutations(&[1, 2, 3, 4]) {
            assert_eq!(arrive(&order), [1, 2, 3, 4], "arrival order {order:?}");
        }
    }

    #[test]
    fn goes_behind_the_nearest_window_in_front() {
        assert_eq!(slot(3, [('a', 1), ('b', 2), ('d', 4)]), Slot::Below('b'));
        assert_eq!(slot(1, [('b', 2), ('d', 4)]), Slot::Top);
        assert_eq!(slot::<char>(2, []), Slot::Top);
    }

    #[test]
    fn gaps_in_the_saved_depths_are_fine() {
        // A window whose image was deleted from the file by hand leaves a gap.
        assert_eq!(arrive(&[7, 2, 5]), [2, 5, 7]);
    }
}
