use crate::line::CellRef;
use core::convert::TryInto;
use core::num::NonZeroU8;
use finl_unicode::grapheme_clusters::Graphemes;
use fixedbitset::FixedBitSet;
#[cfg(feature = "use_serde")]
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use wezterm_cell::{Cell, CellAttributes};

extern crate alloc;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

#[cfg_attr(feature = "use_serde", derive(Serialize, Deserialize))]
#[derive(Debug, Clone, PartialEq)]
struct Cluster {
    cell_width: u16,
    attrs: CellAttributes,
}

/// Stores line data as a contiguous string and a series of
/// clusters of attribute data describing attributed ranges
/// within the line
#[cfg_attr(feature = "use_serde", derive(Serialize, Deserialize))]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClusteredLine {
    pub text: String,
    #[cfg_attr(
        feature = "use_serde",
        serde(
            deserialize_with = "deserialize_bitset",
            serialize_with = "serialize_bitset"
        )
    )]
    is_double_wide: Option<Box<FixedBitSet>>,
    clusters: Vec<Cluster>,
    /// Length, measured in cells
    len: u32,
    last_cell_width: Option<NonZeroU8>,
}

#[cfg(feature = "use_serde")]
fn deserialize_bitset<'de, D>(deserializer: D) -> Result<Option<Box<FixedBitSet>>, D::Error>
where
    D: Deserializer<'de>,
{
    let wide_indices = <Vec<usize>>::deserialize(deserializer)?;
    if wide_indices.is_empty() {
        Ok(None)
    } else {
        let max_idx = wide_indices.iter().max().unwrap_or(&1);
        let mut bitset = FixedBitSet::with_capacity(max_idx + 1);
        for idx in wide_indices {
            bitset.set(idx, true);
        }
        Ok(Some(Box::new(bitset)))
    }
}

/// Serialize the bitset as a vector of the indices of just the 1 bits;
/// the thesis is that most of the cells on a given line are single width.
/// That may not be strictly true for users that heavily use asian scripts,
/// but we'll start with this and see if we need to improve it.
#[cfg(feature = "use_serde")]
fn serialize_bitset<S>(value: &Option<Box<FixedBitSet>>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let mut wide_indices: Vec<usize> = vec![];
    if let Some(bits) = value {
        for idx in bits.ones() {
            wide_indices.push(idx);
        }
    }
    wide_indices.serialize(serializer)
}

/// Returns true if appending `next_text` directly onto `prev_text` would cause
/// `Graphemes::new` to merge across the cell boundary (for example, a Thai
/// consonant or consonant+tone-mark followed by Sara Am U+0E33 arriving in a
/// separate write or after an elided zero-width character).
fn boundary_merges(prev_text: &str, next_text: &str) -> bool {
    if prev_text.is_empty() || next_text.is_empty() {
        return false;
    }
    let first = match next_text.chars().next() {
        Some(c) => c,
        None => return false,
    };
    if (' '..='~').contains(&first) {
        return false;
    }
    let mut start = prev_text.len().saturating_sub(64);
    while start > 0 && !prev_text.is_char_boundary(start) {
        start -= 1;
    }
    let last_prev = match Graphemes::new(&prev_text[start..]).last() {
        Some(g) => g,
        None => return false,
    };
    let mut combined = String::with_capacity(last_prev.len() + next_text.len());
    combined.push_str(last_prev);
    combined.push_str(next_text);
    Graphemes::new(&combined).take(2).count() == 1
}

impl ClusteredLine {
    pub fn new() -> Self {
        Self {
            text: String::with_capacity(80),
            is_double_wide: None,
            clusters: vec![],
            len: 0,
            last_cell_width: None,
        }
    }

    pub fn to_cell_vec(&self) -> Vec<Cell> {
        let mut cells = vec![];

        for c in self.iter() {
            cells.push(c.as_cell());
            for _ in 1..c.width() {
                cells.push(Cell::blank_with_attrs(c.attrs().clone()));
            }
        }

        cells
    }

    pub fn try_from_cell_vec<'a>(_hint: usize, iter: impl Iterator<Item = CellRef<'a>>) -> Option<Self> {
        let mut line = Self::new();
        for cell in iter {
            if !line.try_append_grapheme(cell.str(), cell.width(), cell.attrs().clone()) {
                return None;
            }
        }
        Some(line)
    }

    #[allow(dead_code)]
    pub fn from_cell_vec<'a>(hint: usize, iter: impl Iterator<Item = CellRef<'a>>) -> Self {
        let mut last_cluster: Option<Cluster> = None;
        let mut is_double_wide = FixedBitSet::with_capacity(hint);
        let mut text = String::new();
        let mut clusters = vec![];
        let mut any_double = false;
        let mut len = 0;
        let mut last_cell_width = None;

        for cell in iter {
            len += cell.width();
            last_cell_width = NonZeroU8::new(cell.width() as u8);

            if cell.width() > 1 {
                any_double = true;
                is_double_wide.set(cell.cell_index(), true);
            }

            text.push_str(cell.str());

            last_cluster = match last_cluster.take() {
                None => Some(Cluster {
                    cell_width: cell.width() as u16,
                    attrs: cell.attrs().clone(),
                }),
                Some(cluster) if cluster.attrs != *cell.attrs() => {
                    clusters.push(cluster);
                    Some(Cluster {
                        cell_width: cell.width() as u16,
                        attrs: cell.attrs().clone(),
                    })
                }
                Some(mut cluster) => {
                    cluster.cell_width += cell.width() as u16;
                    Some(cluster)
                }
            };
        }

        if let Some(cluster) = last_cluster.take() {
            clusters.push(cluster);
        }

        Self {
            text,
            is_double_wide: if any_double {
                Some(Box::new(is_double_wide))
            } else {
                None
            },
            clusters,
            len: len.try_into().unwrap(),
            last_cell_width,
        }
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    fn is_double_wide(&self, cell_index: usize) -> bool {
        match &self.is_double_wide {
            Some(bitset) => bitset.contains(cell_index),
            None => false,
        }
    }

    pub fn iter(&self) -> ClusterLineCellIter<'_> {
        let mut clusters = self.clusters.iter();
        let cluster = clusters.next();
        ClusterLineCellIter {
            graphemes: Graphemes::new(&self.text),
            clusters,
            cluster,
            idx: 0,
            cluster_total: 0,
            line: self,
        }
    }

    fn set_double_wide_at(&mut self, cell_index: usize) {
        let bitset = match self.is_double_wide.take() {
            Some(mut bitset) => {
                bitset.grow(cell_index + 1);
                bitset.set(cell_index, true);
                bitset
            }
            None => {
                let mut bitset = FixedBitSet::with_capacity(cell_index + 1);
                bitset.set(cell_index, true);
                Box::new(bitset)
            }
        };
        self.is_double_wide.replace(bitset);
    }

    /// Attempt to append a grapheme while maintaining the invariant that
    /// `Graphemes::new(&self.text)` yields cells whose widths sum to `self.len`
    /// and match `self.clusters`. Returns `false` (leaving `self` unchanged) if
    /// appending would cause an unrepresentable cross-cell grapheme merge, in
    /// which case the caller should coerce the line to `VecStorage`.
    pub fn try_append_grapheme(
        &mut self,
        text: &str,
        cell_width: usize,
        attrs: CellAttributes,
    ) -> bool {
        if boundary_merges(&self.text, text) {
            let prev_width = self.compute_last_cell_width().map(|w| w.get() as usize);
            let same_attrs_and_fits = match self.clusters.last() {
                Some(cluster) => {
                    cluster.attrs == attrs
                        && cluster.cell_width.checked_add(cell_width as u16).is_some()
                }
                None => false,
            };
            if prev_width == Some(1) && cell_width == 1 && self.len >= 1 && same_attrs_and_fits {
                let prev_cell_index = (self.len as usize) - 1;
                if let Some(cluster) = self.clusters.last_mut() {
                    cluster.cell_width += 1;
                }
                self.text.push_str(text);
                self.set_double_wide_at(prev_cell_index);
                self.last_cell_width = NonZeroU8::new(2);
                self.len += 1;
                return true;
            }
            return false;
        }
        self.append_grapheme(text, cell_width, attrs);
        true
    }

    pub fn try_append(&mut self, cell: Cell) -> bool {
        self.try_append_grapheme(cell.str(), cell.width(), cell.attrs().clone())
    }

    pub fn append_grapheme(&mut self, text: &str, cell_width: usize, attrs: CellAttributes) {
        let cell_width = cell_width as u16;
        let new_cluster = match self.clusters.last() {
            Some(cluster) => {
                if cluster.attrs != attrs {
                    true
                } else {
                    // If we overflow the max length of a run,
                    // then we need a new cluster
                    let (_, did_overflow) = cluster.cell_width.overflowing_add(cell_width);
                    did_overflow
                }
            }
            None => true,
        };
        let new_cell_index = self.len as usize;
        if new_cluster {
            self.clusters.push(Cluster { attrs, cell_width });
        } else if let Some(cluster) = self.clusters.last_mut() {
            cluster.cell_width += cell_width;
        }
        self.text.push_str(text);

        if cell_width > 1 {
            self.set_double_wide_at(new_cell_index);
        }
        self.last_cell_width = NonZeroU8::new(cell_width as u8);
        self.len += cell_width as u32;
    }

    pub fn append(&mut self, cell: Cell) {
        let cell_width = cell.width() as u16;
        let new_cluster = match self.clusters.last() {
            Some(cluster) => {
                if cluster.attrs != *cell.attrs() {
                    true
                } else {
                    // If we overflow the max length of a run,
                    // then we need a new cluster
                    let (_, did_overflow) = cluster.cell_width.overflowing_add(cell_width);
                    did_overflow
                }
            }
            None => true,
        };
        let new_cell_index = self.len as usize;
        if new_cluster {
            self.clusters.push(Cluster {
                attrs: (*cell.attrs()).clone(),
                cell_width,
            });
        } else if let Some(cluster) = self.clusters.last_mut() {
            cluster.cell_width += cell_width;
        }
        self.text.push_str(cell.str());

        if cell_width > 1 {
            let bitset = match self.is_double_wide.take() {
                Some(mut bitset) => {
                    bitset.grow(new_cell_index + 1);
                    bitset.set(new_cell_index, true);
                    bitset
                }
                None => {
                    let mut bitset = FixedBitSet::with_capacity(new_cell_index + 1);
                    bitset.set(new_cell_index, true);
                    Box::new(bitset)
                }
            };
            self.is_double_wide.replace(bitset);
        }
        self.last_cell_width = NonZeroU8::new(cell_width as u8);
        self.len += cell_width as u32;
    }

    pub fn prune_trailing_blanks(&mut self) -> bool {
        let num_spaces = self.text.chars().rev().take_while(|&c| c == ' ').count();
        if num_spaces == 0 {
            return false;
        }

        let blank = CellAttributes::blank();
        let mut pruned = false;
        for _ in 0..num_spaces {
            let mut need_pop = false;
            if let Some(cluster) = self.clusters.last_mut() {
                if cluster.attrs != blank {
                    break;
                }
                cluster.cell_width -= 1;
                self.text.pop();
                self.len -= 1;
                self.last_cell_width.take();
                pruned = true;
                if cluster.cell_width == 0 {
                    need_pop = true;
                }
            }
            if need_pop {
                self.clusters.pop();
            }
        }

        pruned
    }

    fn compute_last_cell_width(&mut self) -> Option<NonZeroU8> {
        if self.last_cell_width.is_none() {
            if let Some(last_cell) = self.iter().last() {
                self.last_cell_width = NonZeroU8::new(last_cell.width() as u8);
            }
        }
        self.last_cell_width
    }

    pub fn set_last_cell_was_wrapped(&mut self, wrapped: bool) {
        if let Some(width) = self.compute_last_cell_width() {
            let width = width.get() as u16;
            if let Some(last_cluster) = self.clusters.last_mut() {
                let mut attrs = last_cluster.attrs.clone();
                attrs.set_wrapped(wrapped);

                if last_cluster.cell_width == width {
                    // Re-purpose final cluster
                    last_cluster.attrs = attrs;
                } else {
                    last_cluster.cell_width -= width;
                    self.clusters.push(Cluster {
                        cell_width: width,
                        attrs,
                    });
                }
            }
        }
    }
}

pub(crate) struct ClusterLineCellIter<'a> {
    graphemes: Graphemes<'a>,
    clusters: core::slice::Iter<'a, Cluster>,
    cluster: Option<&'a Cluster>,
    idx: usize,
    cluster_total: usize,
    line: &'a ClusteredLine,
}

impl<'a> Iterator for ClusterLineCellIter<'a> {
    type Item = CellRef<'a>;

    fn next(&mut self) -> Option<CellRef<'a>> {
        let text = self.graphemes.next()?;

        let cell_index = self.idx;
        let width = if self.line.is_double_wide(cell_index) {
            2
        } else {
            1
        };
        self.idx += width;
        self.cluster_total += width;
        let attrs = &self.cluster.as_ref()?.attrs;

        if self.cluster_total >= self.cluster.as_ref()?.cell_width as usize {
            self.cluster = self.clusters.next();
            self.cluster_total = 0;
        }

        Some(CellRef::ClusterRef {
            cell_index,
            width,
            text,
            attrs,
        })
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn memory_usage() {
        assert_eq!(core::mem::size_of::<ClusteredLine>(), 64);
        assert_eq!(core::mem::size_of::<String>(), 24);
        assert_eq!(core::mem::size_of::<Vec<Cluster>>(), 24);
        assert_eq!(core::mem::size_of::<Option<Box<FixedBitSet>>>(), 8);
        assert_eq!(core::mem::size_of::<Option<NonZeroU8>>(), 1);
    }

    #[test]
    fn thai_sara_am_split_append_preserves_width_and_attrs() {
        use crate::line::Line;
        use crate::SEQ_ZERO;
        use wezterm_cell::color::ColorAttribute;
        use wezterm_cell::Intensity;

        let normal = CellAttributes::default();
        let mut badge = CellAttributes::default();
        badge.set_foreground(ColorAttribute::PaletteIndex(4));
        badge.set_background(ColorAttribute::PaletteIndex(7));
        badge.set_intensity(Intensity::Bold);

        // Simulate "(ไม่ซ้ำกับ 25-26)" where "ซ้" and "ำ" arrive in separate appends
        // (e.g. after an elided ZWSP or across stream chunk boundaries).
        let mut line = Line::new(SEQ_ZERO);
        let pieces: &[(&str, usize, &CellAttributes)] = &[
            ("(", 1, &normal),
            ("ไ", 1, &normal),
            ("ม่", 1, &normal),
            ("ซ้", 1, &normal),
            ("ำ", 1, &normal),
            ("กั", 1, &normal),
            ("บ", 1, &normal),
            (" ", 1, &normal),
            ("2", 1, &badge),
            ("5", 1, &badge),
            ("-", 1, &badge),
            ("2", 1, &badge),
            ("6", 1, &badge),
            (")", 1, &normal),
        ];
        let mut col = 0;
        for (s, w, attr) in pieces {
            line.set_cell_grapheme(col, s, *w, (*attr).clone(), SEQ_ZERO);
            col += *w;
        }

        let visible: Vec<(usize, usize, String, bool)> = line
            .visible_cells()
            .map(|c| (c.cell_index(), c.width(), c.str().to_string(), *c.attrs() == badge))
            .collect();

        // "ซ้ำ" must occupy 2 cells (index 3..5) so "25-26" starts cleanly at index 8
        // with badge attrs and ")" at index 13 keeps normal attrs.
        assert_eq!(
            visible,
            vec![
                (0, 1, "(".into(), false),
                (1, 1, "ไ".into(), false),
                (2, 1, "ม่".into(), false),
                (3, 2, "ซ้ำ".into(), false),
                (5, 1, "กั".into(), false),
                (6, 1, "บ".into(), false),
                (7, 1, " ".into(), false),
                (8, 1, "2".into(), true),
                (9, 1, "5".into(), true),
                (10, 1, "-".into(), true),
                (11, 1, "2".into(), true),
                (12, 1, "6".into(), true),
                (13, 1, ")".into(), false),
            ]
        );

        // Also verify CellCluster produces exact first_cell_idx and width for "25-26".
        let clusters = line.cluster(None);
        let badge_cluster = clusters.iter().find(|c| c.attrs == badge).expect("badge cluster");
        assert_eq!(badge_cluster.text, "25-26");
        assert_eq!(badge_cluster.first_cell_idx, 8);
        assert_eq!(badge_cluster.width, 5);
    }

    #[test]
    fn thai_sara_am_different_attrs_falls_back_cleanly() {
        use crate::line::Line;
        use crate::SEQ_ZERO;
        use wezterm_cell::color::ColorAttribute;

        let normal = CellAttributes::default();
        let mut colored = CellAttributes::default();
        colored.set_foreground(ColorAttribute::PaletteIndex(1));

        let mut line = Line::new(SEQ_ZERO);
        line.set_cell_grapheme(0, "ก", 1, normal.clone(), SEQ_ZERO);
        line.set_cell_grapheme(1, "ำ", 1, colored.clone(), SEQ_ZERO);
        line.set_cell_grapheme(2, "ลั", 1, normal.clone(), SEQ_ZERO);
        line.compress_for_scrollback();

        let visible: Vec<(usize, usize, String, bool)> = line
            .visible_cells()
            .map(|c| (c.cell_index(), c.width(), c.str().to_string(), *c.attrs() == colored))
            .collect();
        assert_eq!(
            visible,
            vec![
                (0, 1, "ก".into(), false),
                (1, 1, "ำ".into(), true),
                (2, 1, "ลั".into(), false),
            ]
        );
    }
}
