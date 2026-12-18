//! Games: 2048 and Tower. Pure logic, no UI: ctl_games turns the state into
//! models and drives the animations. Small random generator (xorshift)
//! seeded by the clock.

pub struct Rng(u64);

impl Rng {
    pub fn new() -> Self {
        let t = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(42);
        Rng(t | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

impl Default for Rng {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- 2048

/// Number of tile places on screen: 16 tiles plus the ones that merged
/// away in the last move (they slide in, then fade)
pub const TILE_SLOTS: usize = 24;

#[derive(Clone, Debug)]
pub struct Tile {
    pub slot: usize,
    pub v: u32,
    pub r: usize,
    pub c: usize,
    /// false: merged into another tile this move (slides, then fades)
    pub alive: bool,
    pub merged: bool,
    pub fresh: bool,
}

pub struct Twenty {
    pub tiles: Vec<Tile>,
    pub score: u32,
    pub best: u32,
    pub won: bool,
    /// points of the last move (the "+8" that floats up)
    pub gain: u32,
    rng: Rng,
}

impl Twenty {
    pub fn new(best: u32) -> Self {
        let mut t = Twenty { tiles: Vec::new(), score: 0, best, won: false, gain: 0, rng: Rng::new() };
        t.spawn();
        t.spawn();
        for x in t.tiles.iter_mut() {
            x.fresh = true;
        }
        t
    }

    /// Value at row r, column c (0 if empty)
    pub fn at(&self, r: usize, c: usize) -> u32 {
        self.tiles.iter().find(|t| t.alive && t.r == r && t.c == c).map(|t| t.v).unwrap_or(0)
    }

    pub fn cells(&self) -> [u32; 16] {
        let mut out = [0; 16];
        for t in self.tiles.iter().filter(|t| t.alive) {
            out[t.r * 4 + t.c] = t.v;
        }
        out
    }

    fn free_slot(&self) -> usize {
        (0..TILE_SLOTS).find(|s| !self.tiles.iter().any(|t| t.slot == *s)).unwrap_or(0)
    }

    fn spawn(&mut self) {
        let empty: Vec<(usize, usize)> = (0..16).map(|i| (i / 4, i % 4)).filter(|&(r, c)| self.at(r, c) == 0).collect();
        if empty.is_empty() {
            return;
        }
        let (r, c) = empty[self.rng.below(empty.len())];
        let v = if self.rng.below(10) == 0 { 4 } else { 2 };
        let slot = self.free_slot();
        self.tiles.push(Tile { slot, v, r, c, alive: true, merged: false, fresh: true });
    }

    /// dir: 0 left, 1 right, 2 up, 3 down. True when something moved
    pub fn slide(&mut self, dir: u8) -> bool {
        // the tiles that merged away last time are gone now
        self.tiles.retain(|t| t.alive);
        for t in self.tiles.iter_mut() {
            t.merged = false;
            t.fresh = false;
        }
        self.gain = 0;
        let mut moved = false;
        for line in 0..4 {
            // positions along the line, the first is where tiles go
            let pos: [(usize, usize); 4] = match dir {
                0 => [(line, 0), (line, 1), (line, 2), (line, 3)],
                1 => [(line, 3), (line, 2), (line, 1), (line, 0)],
                2 => [(0, line), (1, line), (2, line), (3, line)],
                _ => [(3, line), (2, line), (1, line), (0, line)],
            };
            let order: Vec<usize> = pos.iter().filter_map(|&(r, c)| self.tiles.iter().position(|t| t.alive && t.r == r && t.c == c)).collect();
            let mut k = 0;
            let mut p = 0;
            while k < order.len() {
                let a = order[k];
                let (r, c) = pos[p];
                if k + 1 < order.len() && self.tiles[order[k + 1]].v == self.tiles[a].v {
                    let b = order[k + 1];
                    let v = self.tiles[a].v * 2;
                    if self.tiles[a].r != r || self.tiles[a].c != c || self.tiles[b].r != r || self.tiles[b].c != c {
                        moved = true;
                    }
                    self.tiles[a].r = r;
                    self.tiles[a].c = c;
                    self.tiles[a].v = v;
                    self.tiles[a].merged = true;
                    self.tiles[b].r = r;
                    self.tiles[b].c = c;
                    self.tiles[b].alive = false;
                    self.score += v;
                    self.gain += v;
                    if v == 2048 {
                        self.won = true;
                    }
                    k += 2;
                } else {
                    if self.tiles[a].r != r || self.tiles[a].c != c {
                        moved = true;
                    }
                    self.tiles[a].r = r;
                    self.tiles[a].c = c;
                    k += 1;
                }
                p += 1;
            }
        }
        if moved {
            self.spawn();
            self.best = self.best.max(self.score);
        }
        moved
    }

    pub fn over(&self) -> bool {
        let g = self.cells();
        if g.contains(&0) {
            return false;
        }
        for i in 0..16 {
            let (r, c) = (i / 4, i % 4);
            if c < 3 && g[i] == g[i + 1] {
                return false;
            }
            if r < 3 && g[i] == g[i + 4] {
                return false;
            }
        }
        true
    }
}

// ---------------------------------------------------------------- Tower

/// The board is 100 units wide; blocks slide in from the sides and are cut
/// where they hang over the one below
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub x: f32,
    pub w: f32,
    /// color along the way up (0..360)
    pub hue: f32,
}

pub struct Tower {
    pub blocks: Vec<Block>,
    pub cur: Block,
    pub dir: f32,
    pub score: u32,
    pub best: u32,
    pub combo: u32,
    pub started: bool,
    pub over: bool,
    /// the piece cut off by the last tap (falls), and whether it was perfect
    pub cut: Option<Block>,
    pub perfect: bool,
    base_hue: f32,
}

pub const TOWER_START_W: f32 = 64.0;
/// how close counts as a perfect drop (units)
pub const TOWER_PERFECT: f32 = 2.2;

impl Tower {
    pub fn new(best: u32) -> Self {
        let base_hue = (Rng::new().below(360)) as f32;
        let first = Block { x: (100.0 - TOWER_START_W) / 2.0, w: TOWER_START_W, hue: base_hue };
        Tower {
            blocks: vec![first],
            cur: Block { x: -30.0, w: TOWER_START_W, hue: base_hue + 9.0 },
            dir: 1.0,
            score: 0,
            best,
            combo: 0,
            started: false,
            over: false,
            cut: None,
            perfect: false,
            base_hue,
        }
    }

    /// units per second: faster as the tower grows
    pub fn speed(&self) -> f32 {
        (46.0 + self.score as f32 * 1.6).min(125.0)
    }

    /// Move the sliding block (dt seconds)
    pub fn tick(&mut self, dt: f32) {
        if !self.started || self.over {
            return;
        }
        let lo = -self.cur.w * 0.55;
        let hi = 100.0 - self.cur.w * 0.45;
        self.cur.x += self.dir * self.speed() * dt;
        if self.cur.x > hi {
            self.cur.x = hi;
            self.dir = -1.0;
        } else if self.cur.x < lo {
            self.cur.x = lo;
            self.dir = 1.0;
        }
    }

    /// The tap: drop the block. Returns false when the game ends
    pub fn drop_block(&mut self) -> bool {
        if self.over {
            return false;
        }
        if !self.started {
            self.started = true;
            return true;
        }
        let top = *self.blocks.last().unwrap_or(&self.cur);
        let (a, b) = (self.cur.x.max(top.x), (self.cur.x + self.cur.w).min(top.x + top.w));
        self.cut = None;
        self.perfect = false;
        if b - a <= 0.5 {
            // missed: the whole block falls
            self.cut = Some(self.cur);
            self.over = true;
            self.best = self.best.max(self.score);
            return false;
        }
        let mut placed;
        if (self.cur.x - top.x).abs() <= TOWER_PERFECT {
            placed = Block { x: top.x, w: top.w, hue: self.cur.hue };
            self.combo += 1;
            self.perfect = true;
            // three perfect in a row: the block grows back a little
            if self.combo >= 3 {
                let grow = 4.0_f32.min(TOWER_START_W - placed.w).max(0.0);
                placed.w += grow;
                placed.x -= grow / 2.0;
            }
        } else {
            placed = Block { x: a, w: b - a, hue: self.cur.hue };
            self.combo = 0;
            // the part that hung over falls
            self.cut = Some(if self.cur.x < top.x {
                Block { x: self.cur.x, w: a - self.cur.x, hue: self.cur.hue }
            } else {
                Block { x: b, w: self.cur.x + self.cur.w - b, hue: self.cur.hue }
            });
        }
        self.blocks.push(placed);
        self.score += 1;
        self.best = self.best.max(self.score);
        // the next one comes from the other side
        let from_left = self.score % 2 == 0;
        self.dir = if from_left { 1.0 } else { -1.0 };
        self.cur = Block { x: if from_left { -placed.w * 0.55 } else { 100.0 - placed.w * 0.45 }, w: placed.w, hue: self.base_hue + (self.score + 1) as f32 * 9.0 };
        true
    }
}

/// HSV (hue in degrees, s and v 0..1) to RGB bytes
pub fn hsv(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    (((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(t: &mut Twenty, cells: [u32; 16]) {
        t.tiles.clear();
        for (i, v) in cells.iter().enumerate() {
            if *v > 0 {
                let slot = t.tiles.len();
                t.tiles.push(Tile { slot, v: *v, r: i / 4, c: i % 4, alive: true, merged: false, fresh: false });
            }
        }
    }

    #[test]
    fn twenty_merges_once() {
        let mut t = Twenty::new(0);
        set(&mut t, [2, 2, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(t.slide(0));
        // (the new tile can land anywhere free, also in this row)
        assert_eq!(&t.cells()[0..2], &[4, 4]);
        assert_eq!(t.score, 8);
        assert_eq!(t.gain, 8);
        // the merged-away tiles are kept for the fade, then dropped
        assert_eq!(t.tiles.iter().filter(|x| !x.alive).count(), 2);
        let n_alive = t.tiles.iter().filter(|x| x.alive).count();
        assert_eq!(n_alive, 3);
    }

    #[test]
    fn twenty_slots_are_unique() {
        let mut t = Twenty::new(0);
        for d in [0, 2, 1, 3, 0, 2, 1, 3, 0, 2, 1, 3] {
            t.slide(d);
            let mut s: Vec<usize> = t.tiles.iter().map(|x| x.slot).collect();
            s.sort();
            s.dedup();
            assert_eq!(s.len(), t.tiles.len());
            assert!(t.tiles.len() <= TILE_SLOTS);
        }
    }

    #[test]
    fn twenty_no_move_no_spawn() {
        let mut t = Twenty::new(0);
        set(&mut t, [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(!t.slide(0));
        assert_eq!(t.tiles.len(), 1);
    }

    #[test]
    fn tower_cuts_and_ends() {
        let mut t = Tower::new(0);
        t.drop_block();
        let top = t.blocks[0];
        t.cur.x = top.x + 10.0;
        assert!(t.drop_block());
        assert!((t.blocks[1].w - (top.w - 10.0)).abs() < 0.01);
        assert!(t.cut.is_some());
        t.cur.x = 200.0;
        assert!(!t.drop_block());
        assert!(t.over);
    }

    #[test]
    fn tower_perfect_keeps_width() {
        let mut t = Tower::new(0);
        t.drop_block();
        for _ in 0..3 {
            let top = *t.blocks.last().unwrap();
            t.cur.x = top.x + 1.0;
            t.drop_block();
            assert!(t.perfect);
        }
        assert!(t.blocks.last().unwrap().w <= TOWER_START_W + 0.01);
        assert_eq!(t.combo, 3);
    }
}
