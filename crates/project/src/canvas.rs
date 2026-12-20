//! What the user puts on the canvas. The paper isn't one of these: its top left corner is always
//! at (0, 0), and everything else is placed in the same document space, at 100 %.

use document::{Anchor, Color};
use serde::{Deserialize, Serialize};

use crate::{Point, Rect};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// Newer items have higher ids and are drawn on top.
    pub id: u64,
    pub bounds: Rect,
    pub content: Content,
    /// Only sticky notes and outlines are drawn in it. Older files have none: yellow.
    #[serde(default)]
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Content {
    Text(String),
    Sticky(String),
    /// The number that the image's file is named after, so a file's name is never a path that
    /// someone else wrote.
    Image(u64),
    /// A hollow box: only its border is drawn, and only its border can be grabbed.
    Outline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrow {
    pub id: u64,
    pub from: End,
    /// The end with the arrowhead.
    pub to: End,
    pub shape: Shape,
    pub label: Option<String>,
}

/// An arrow's end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum End {
    Bound(Target),
    Free(Point),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Target {
    /// The middle of one of an item's sides.
    Side { item: u64, side: Side },
    /// A text range in the paper, like an annotation's: `to` is exclusive.
    Text { from: Anchor, to: Anchor },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Shape {
    #[default]
    Straight,
    Elbow,
}

/// Something the user made that can be seen on the canvas, by its id. In this order, each kind
/// is drawn over the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Object {
    Annotation(u64),
    Item(u64),
    Arrow(u64),
}

impl Side {
    /// The side whose middle is the nearest to a point.
    pub fn nearest(of: Rect, to: Point) -> Self {
        let others = [Self::Right, Self::Bottom, Self::Left];
        others.into_iter().fold(Self::Top, |best, side| {
            let distance = |side: Self| side.middle(of).distance(to);
            if distance(side) < distance(best) {
                side
            } else {
                best
            }
        })
    }

    /// The middle of this side.
    pub fn middle(self, of: Rect) -> Point {
        let Point { x, y } = of.center();
        match self {
            Self::Top => Point { x, y: of.y },
            Self::Right => Point { x: of.right(), y },
            Self::Bottom => Point { x, y: of.bottom() },
            Self::Left => Point { x: of.x, y },
        }
    }
}

impl Item {
    /// Whether a box around the pointer is on this item. An outline is hollow, so a box wholly
    /// inside it isn't.
    pub fn touches(&self, near: Rect) -> bool {
        let b = self.bounds;
        let inside =
            near.x > b.x && near.y > b.y && near.right() < b.right() && near.bottom() < b.bottom();
        !(self.content == Content::Outline && inside)
    }
}

impl End {
    /// Frees this end where it is now, if it's bound to this item.
    pub(crate) fn free_from(&mut self, gone: &Item) {
        if let Self::Bound(Target::Side { item, side }) = self
            && *item == gone.id
        {
            *self = Self::Free(side.middle(gone.bounds));
        }
    }
}

impl Arrow {
    pub(crate) fn is_valid(&self) -> bool {
        let mut ends = [&self.from, &self.to].into_iter();
        ends.all(|end| !matches!(end, End::Free(point) if !point.is_valid()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_is_touched_only_near_its_border() {
        let bounds = Rect {
            x: 0.,
            y: 0.,
            width: 100.,
            height: 100.,
        };
        let near = |x, y| Rect {
            x,
            y,
            width: 10.,
            height: 10.,
        };
        let outline = Item {
            id: 1,
            bounds,
            content: Content::Outline,
            color: Color::Yellow,
        };
        assert!(!outline.touches(near(45., 45.)));
        assert!(outline.touches(near(-5., 45.)));
        let sticky = Item {
            content: Content::Sticky(String::new()),
            ..outline.clone()
        };
        assert!(sticky.touches(near(45., 45.)));
    }
}
