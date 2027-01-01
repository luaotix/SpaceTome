//! Placement is stored on a 900 by 560 design plane, never in screen pixels.
//! A wide launcher stretches the *gaps*, not the objects. A narrow display
//! scales the whole native window uniformly, just like the other themes.
use super::super::{Box2, Config};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const WIDTH: i32 = 900;
pub const HEIGHT: i32 = 560;
const GAP: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Piece {
    Pins,
    Recent,
    Calendar,
    Toolkit,
    Album,
    Cup,
    First,
    Second,
    Third,
    Fourth,
    Summary,
    Plane,
    Fish,
    Mushroom,
    Star,
    Stamp,
    Orange,
    Rainbow,
    Cherries,
    Kitten,
    Planet,
    Daisy,
    Car,
    Plant,
    Duck,
    Blocks,
    Cat,
    Camera,
    Light,
}
use Piece::*;

pub const OBJECTS: [Piece; 11] = [
    Pins, Recent, Calendar, Toolkit, Album, Cup, First, Second, Third, Fourth, Summary,
];
pub const COLLECTION: [(Piece, &str); 18] = [
    (Plane, "纸飞机"),
    (Fish, "小金鱼"),
    (Mushroom, "蘑菇"),
    (Star, "笑脸星"),
    (Stamp, "雪山邮票"),
    (Orange, "橙子"),
    (Rainbow, "彩虹"),
    (Cherries, "樱桃"),
    (Kitten, "猫咪"),
    (Planet, "土星"),
    (Daisy, "雏菊"),
    (Car, "小汽车"),
    (Plant, "盆栽"),
    (Duck, "小黄鸭"),
    (Blocks, "积木"),
    (Cat, "睡猫"),
    (Camera, "相机"),
    (Light, "灯塔"),
];

impl Piece {
    pub fn slot(self) -> Option<usize> {
        [First, Second, Third, Fourth]
            .iter()
            .position(|&p| p == self)
    }
    pub fn decoration(self) -> Option<usize> {
        COLLECTION.iter().position(|&(p, _)| p == self)
    }
    pub fn visible(self, cfg: &Config) -> bool {
        match self {
            Pins => cfg.show_pins,
            Recent => cfg.show_recent,
            Summary => cfg.show_summary,
            _ => true,
        }
    }
    pub fn size(self) -> (i32, i32) {
        match self {
            Pins => (274, 159),
            Recent => (165, 168),
            Calendar => (127, 150),
            Toolkit => (131, 111),
            Album => (112, 118),
            Cup => (93, 149),
            Summary => (572, 78),
            First | Second | Third | Fourth => (104, 115),
            Plant | Light => (56, 73),
            Blocks => (62, 62),
            Duck => (58, 58),
            Cat => (94, 80),
            Camera => (62, 56),
            Star | Cherries | Daisy => (43, 43),
            _ => (55, 55),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pose {
    pub x: i32,
    pub y: i32,
    pub turn: i16,
}
impl Pose {
    pub fn area(self, piece: Piece, width: i32) -> Box2 {
        let (w, h) = piece.size();
        // Left and right limits coincide with the board edges for every size.
        let x = self.x + (width - WIDTH) * self.x / (WIDTH - w);
        Box2(x, self.y, w, h)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrangement(pub BTreeMap<Piece, Pose>);

impl Default for Arrangement {
    fn default() -> Self {
        Self(
            [
                (Pins, 168, 117, -5),
                (Recent, 501, 111, 3),
                (Calendar, 731, 103, 0),
                (Toolkit, 694, 287, -5),
                (Album, 748, 416, 8),
                (Cup, 40, 108, -6),
                (First, 47, 300, 7),
                (Second, 192, 319, -9),
                (Third, 344, 305, 5),
                (Fourth, 499, 318, -4),
                (Summary, 43, 462, 0),
                (Cat, 632, 443, 4),
                (Star, 453, 287, 10),
                (Cherries, 640, 305, -10),
                (Planet, 624, 371, -16),
                (Daisy, 681, 174, 12),
            ]
            .into_iter()
            .map(|(id, x, y, turn)| (id, Pose { x, y, turn }))
            .collect(),
        )
    }
}

fn overlap(a: Box2, b: Box2, gap: i32) -> bool {
    a.0 < b.0 + b.2 + gap && b.0 < a.0 + a.2 + gap && a.1 < b.1 + b.3 + gap && b.1 < a.1 + a.3 + gap
}

impl Arrangement {
    pub fn valid(&self) -> bool {
        if !OBJECTS.iter().all(|id| self.0.contains_key(id)) {
            return false;
        }
        self.0.iter().all(|(&id, &pose)| {
            let (w, h) = id.size();
            (15..=WIDTH - w - 15).contains(&pose.x)
                && (95..=HEIGHT - h - 12).contains(&pose.y)
                && (-180..=180).contains(&pose.turn)
        }) && self.0.iter().all(|(&id, &pose)| self.accepts(id, pose))
    }
    fn accepts(&self, id: Piece, at: Pose) -> bool {
        let rect = at.area(id, WIDTH);
        self.0.iter().all(|(&other, &pose)| {
            if other == id {
                return true;
            }
            let gap = Self::gap(id, other);
            !overlap(rect, pose.area(other, WIDTH), gap)
        })
    }
    fn gap(a: Piece, b: Piece) -> i32 {
        match (a.decoration(), b.decoration()) {
            (None, None) => GAP,
            // Flat stickers can slide under paper and each other. Solid
            // ornaments need a clear footprint beside the tools and notes.
            (Some(12..), Some(12..)) => -9,
            (Some(_), Some(_)) => -(a.size().1.min(b.size().1) / 2),
            (Some(12..), None) | (None, Some(12..)) => 1,
            (Some(_), None) => -a.size().1 / 4,
            (None, Some(_)) => -b.size().1 / 4,
        }
    }
    /// Dropping on the centre of another tool trades their places if both
    /// fit. A grazing collision only nudges the item held by the pointer.
    pub fn move_to(&mut self, id: Piece, at: Pose, cfg: &Config) {
        if id.decoration().is_none() && !self.accepts(id, at) {
            let (w, h) = id.size();
            for other in OBJECTS {
                if other == id || !other.visible(cfg) {
                    continue;
                }
                let (ow, oh) = other.size();
                let dst = self.0[&other];
                if (at.x + w / 2 - dst.x - ow / 2).abs() > ow / 3
                    || (at.y + h / 2 - dst.y - oh / 2).abs() > oh / 3
                {
                    continue;
                }
                let old = self.0[&id];
                let mut trial = self.clone();
                trial.0.remove(&other);
                if trial.place(id, at) {
                    let moved = trial.0[&id];
                    if (moved.x - at.x).abs() <= w / 3
                        && (moved.y - at.y).abs() <= h / 3
                        && trial.place(
                            other,
                            Pose {
                                x: old.x + (w - ow) / 2,
                                y: old.y + (h - oh) / 2,
                                ..dst
                            },
                        )
                    {
                        *self = trial;
                        return;
                    }
                }
            }
        }
        self.place(id, at);
    }
    /// Candidate boundaries include the edges of hidden groups. Re-enabling
    /// one in Settings must leave all the existing entrances reachable.
    pub fn place(&mut self, id: Piece, at: Pose) -> bool {
        let (w, h) = id.size();
        let mut xs = vec![at.x, 15, WIDTH - 15 - w];
        let mut ys = vec![at.y, 95, HEIGHT - 12 - h];
        for (&other, pos) in &self.0 {
            if other != id {
                let (ow, oh) = other.size();
                let gap = Self::gap(id, other);
                xs.extend([pos.x - w - gap, pos.x + ow + gap]);
                ys.extend([pos.y - h - gap, pos.y + oh + gap]);
            }
        }
        let mut nearest = None;
        let mut distance = i32::MAX;
        for x in xs {
            if !(15..=WIDTH - 15 - w).contains(&x) {
                continue;
            }
            for &y in &ys {
                if !(95..=HEIGHT - 12 - h).contains(&y) {
                    continue;
                }
                let d = (at.x - x).pow(2) + (at.y - y).pow(2);
                let candidate = Pose { x, y, ..at };
                if d < distance && self.accepts(id, candidate) {
                    distance = d;
                    nearest = Some(candidate);
                }
            }
        }
        if let Some(pos) = nearest {
            self.0.insert(id, pos);
            true
        } else {
            false
        }
    }
}

pub fn drag(id: Piece, start: Pose, delta: (i32, i32), width: i32) -> Pose {
    let (w, h) = id.size();
    let snap = |v: i32, min: i32, max: i32| {
        if v < min + 8 {
            min
        } else if v > max - 8 {
            max
        } else {
            v
        }
    };
    Pose {
        x: snap(
            start.x + delta.0 * (WIDTH - w) / (width - w).max(1),
            15,
            WIDTH - w - 15,
        ),
        y: snap(start.y + delta.1, 95, HEIGHT - h - 12),
        ..start
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_tools_and_snap_in_design_coordinates() {
        let mut board = Arrangement::default();
        let first = board.0[&First];
        let second = board.0[&Second];
        board.move_to(
            First,
            Pose {
                turn: first.turn,
                ..second
            },
            &Config::default(),
        );
        assert_eq!(
            board.0[&Second],
            Pose {
                turn: second.turn,
                ..first
            }
        );
        assert_eq!(
            board.0[&First],
            Pose {
                turn: first.turn,
                ..second
            }
        );
        assert!(board.valid());
        let old = board.0[&Cup];
        let to_edge = drag(Cup, old, (-22, -9), WIDTH);
        assert_eq!((to_edge.x, to_edge.y), (15, 95));
        board.move_to(Cup, to_edge, &Config::default());
        assert_eq!(board.0[&Cup], to_edge);
        assert!(board.valid());
        for width in [900, 966, 1050, 1182, 1200] {
            for a in OBJECTS {
                let rect = board.0[&a].area(a, width);
                for b in OBJECTS {
                    if a != b {
                        assert!(!overlap(rect, board.0[&b].area(b, width), 0));
                    }
                }
            }
        }
    }
    #[test]
    fn placement_keeps_objects_reachable_and_persists() {
        let mut board = Arrangement::default();
        assert!(board.valid());
        for (id, _) in COLLECTION {
            assert!(
                board.place(
                    id,
                    Pose {
                        x: 400,
                        y: 250,
                        turn: 15
                    }
                ),
                "{id:?}"
            );
            assert!(board.valid());
            if matches!(id.decoration(), Some(12..)) {
                let r = board.0[&id].area(id, WIDTH);
                for tool in OBJECTS {
                    assert!(!overlap(r, board.0[&tool].area(tool, WIDTH), 0));
                }
            }
        }
        for id in OBJECTS {
            let pos = drag(id, board.0[&id], (-2500, 700), 1170);
            let old = board.clone();
            if !board.place(id, pos) {
                assert_eq!(board, old)
            }
            assert!(board.valid());
        }
        let saved = serde_json::to_vec(&board).unwrap();
        assert_eq!(
            serde_json::from_slice::<Arrangement>(&saved).unwrap(),
            board
        );
        board.0.get_mut(&Calendar).unwrap().x = i32::MAX;
        assert!(!board.valid());
    }
}
