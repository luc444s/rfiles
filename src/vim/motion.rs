use crate::view::ViewMode;

pub(crate) fn destination(
    mode: ViewMode,
    current: usize,
    len: usize,
    columns: usize,
    key: u32,
    count: usize,
) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let current = current.min(len - 1);
    let cols = columns.max(1);
    let count = count.min(10_000);
    let grid = matches!(mode, ViewMode::Grid | ViewMode::ThisPc);
    Some(match key {
        35 => {
            if grid {
                current.saturating_sub(count)
            } else {
                current
            }
        }
        38 => {
            if grid {
                current.saturating_add(count).min(len - 1)
            } else {
                current
            }
        }
        36 => current
            .saturating_add(if grid {
                count.saturating_mul(cols)
            } else {
                count
            })
            .min(len - 1),
        37 => current.saturating_sub(if grid {
            count.saturating_mul(cols)
        } else {
            count
        }),
        102 => current,
        107 => len - 1,
        _ => current,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_and_incomplete_grid() {
        assert_eq!(destination(ViewMode::Grid, 0, 0, 3, 37, 5), None);
        assert_eq!(destination(ViewMode::Grid, 4, 8, 3, 36, 1), Some(7));
        assert_eq!(destination(ViewMode::Grid, 7, 8, 3, 37, 1), Some(4));
        assert_eq!(destination(ViewMode::List, 4, 8, 3, 36, 5), Some(7));
        assert_eq!(destination(ViewMode::Grid, 4, 8, 3, 35, 1), Some(3));
        assert_eq!(destination(ViewMode::Grid, 4, 8, 3, 35, 3), Some(1));
        assert_eq!(destination(ViewMode::Grid, 0, 8, 3, 35, 1), Some(0));
        assert_eq!(destination(ViewMode::ThisPc, 4, 8, 3, 35, 1), Some(3));
        assert_eq!(destination(ViewMode::List, 4, 8, 3, 35, 1), Some(4));
    }
}
