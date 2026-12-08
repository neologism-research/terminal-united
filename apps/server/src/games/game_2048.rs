//! Server-authoritative 2048 puzzle engine (turn-based, zero-timer).

use rand::Rng;
use shared::{ArcadeRunStatus, ArcadeSnapshot, Dir};

#[derive(Debug, Clone)]
pub struct Game2048 {
    pub grid: [[u32; 4]; 4],
    pub score: u32,
    pub reached_2048: bool,
    pub status: ArcadeRunStatus,
}

impl Game2048 {
    /// Start a fresh 4×4 board with two randomly placed tiles.
    pub fn new(rng: &mut impl Rng) -> Self {
        let mut game = Self {
            grid: [[0; 4]; 4],
            score: 0,
            reached_2048: false,
            status: ArcadeRunStatus::Playing,
        };
        game.spawn_tile(rng);
        game.spawn_tile(rng);
        game
    }

    /// Slide all tiles in `dir`. Returns `true` if the board changed.
    pub fn slide(&mut self, dir: Dir, rng: &mut impl Rng) -> bool {
        if self.status == ArcadeRunStatus::Lost {
            return false;
        }

        let mut moved = false;
        let mut gained = 0u32;

        for idx in 0..4 {
            let line = self.read_line(dir, idx);
            let (merged, line_gain) = compress_and_merge(line);
            if merged != line {
                moved = true;
                gained += line_gain;
                self.write_line(dir, idx, merged);
            }
        }

        if !moved {
            return false;
        }

        self.score = self.score.saturating_add(gained);
        if self.grid.iter().flatten().any(|&v| v >= 2048) {
            self.reached_2048 = true;
        }

        self.spawn_tile(rng);

        if !self.has_legal_move() {
            self.status = if self.reached_2048 {
                ArcadeRunStatus::Won
            } else {
                ArcadeRunStatus::Lost
            };
        }

        true
    }

    /// True if the run has finished (no legal moves remain).
    pub const fn is_finished(&self) -> bool {
        !matches!(self.status, ArcadeRunStatus::Playing)
    }

    pub fn snapshot(&self, best_score: u32) -> ArcadeSnapshot {
        ArcadeSnapshot::Game2048 {
            grid: self.grid,
            score: self.score,
            best_score: best_score.max(self.score),
            reached_2048: self.reached_2048,
            status: self.status,
        }
    }

    fn read_line(&self, dir: Dir, idx: usize) -> [u32; 4] {
        match dir {
            Dir::Left => self.grid[idx],
            Dir::Right => [
                self.grid[idx][3],
                self.grid[idx][2],
                self.grid[idx][1],
                self.grid[idx][0],
            ],
            Dir::Up => [
                self.grid[0][idx],
                self.grid[1][idx],
                self.grid[2][idx],
                self.grid[3][idx],
            ],
            Dir::Down => [
                self.grid[3][idx],
                self.grid[2][idx],
                self.grid[1][idx],
                self.grid[0][idx],
            ],
        }
    }

    fn write_line(&mut self, dir: Dir, idx: usize, line: [u32; 4]) {
        match dir {
            Dir::Left => self.grid[idx] = line,
            Dir::Right => {
                self.grid[idx][3] = line[0];
                self.grid[idx][2] = line[1];
                self.grid[idx][1] = line[2];
                self.grid[idx][0] = line[3];
            }
            Dir::Up => {
                for (r, val) in line.into_iter().enumerate() {
                    self.grid[r][idx] = val;
                }
            }
            Dir::Down => {
                for (i, val) in line.into_iter().enumerate() {
                    self.grid[3 - i][idx] = val;
                }
            }
        }
    }

    fn spawn_tile(&mut self, rng: &mut impl Rng) {
        let mut empties = [(0usize, 0usize); 16];
        let mut count = 0usize;
        for (r, row) in self.grid.iter().enumerate() {
            for (c, &v) in row.iter().enumerate() {
                if v == 0 {
                    empties[count] = (r, c);
                    count += 1;
                }
            }
        }
        if count == 0 {
            return;
        }
        let (r, c) = empties[rng.gen_range(0..count)];
        // Classic 90% 2, 10% 4 spawn distribution.
        let value = if rng.gen_range(0..10) == 0 { 4 } else { 2 };
        self.grid[r][c] = value;
    }

    fn has_legal_move(&self) -> bool {
        for r in 0..4 {
            for c in 0..4 {
                let v = self.grid[r][c];
                if v == 0 {
                    return true;
                }
                if r + 1 < 4 && self.grid[r + 1][c] == v {
                    return true;
                }
                if c + 1 < 4 && self.grid[r][c + 1] == v {
                    return true;
                }
            }
        }
        false
    }
}

fn compress_and_merge(line: [u32; 4]) -> ([u32; 4], u32) {
    let mut non_zero = [0u32; 4];
    let mut len = 0usize;
    for v in line {
        if v != 0 {
            non_zero[len] = v;
            len += 1;
        }
    }

    let mut out = [0u32; 4];
    let mut out_idx = 0usize;
    let mut score = 0u32;
    let mut i = 0usize;
    while i < len {
        if i + 1 < len && non_zero[i] == non_zero[i + 1] {
            let merged = non_zero[i] * 2;
            out[out_idx] = merged;
            score += merged;
            out_idx += 1;
            i += 2;
        } else {
            out[out_idx] = non_zero[i];
            out_idx += 1;
            i += 1;
        }
    }
    (out, score)
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::SmallRng;

    use super::*;

    #[test]
    fn merge_rule_merges_each_pair_once_per_move() {
        assert_eq!(compress_and_merge([2, 2, 2, 2]), ([4, 4, 0, 0], 8));
        assert_eq!(compress_and_merge([2, 0, 2, 4]), ([4, 4, 0, 0], 4));
        assert_eq!(compress_and_merge([4, 2, 2, 0]), ([4, 4, 0, 0], 4));
    }

    #[test]
    fn new_board_spawns_two_tiles_and_sliding_updates_score() {
        let mut rng = SmallRng::seed_from_u64(7);
        let mut game = Game2048::new(&mut rng);
        let non_zero = game.grid.iter().flatten().filter(|&&v| v > 0).count();
        assert_eq!(non_zero, 2);

        game.grid = [[2, 2, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]];
        assert!(game.slide(Dir::Left, &mut rng));
        assert_eq!(game.score, 4);
        assert_eq!(game.grid[0][0], 4);
    }

    #[test]
    fn full_unmergeable_board_transitions_to_lost() {
        let mut rng = SmallRng::seed_from_u64(1);
        let mut game = Game2048 {
            grid: [
                [2, 4, 8, 16],
                [32, 64, 128, 256],
                [512, 1024, 2, 4],
                [8, 16, 32, 32],
            ],
            score: 0,
            reached_2048: false,
            status: ArcadeRunStatus::Playing,
        };
        assert!(game.slide(Dir::Left, &mut rng));
        assert_eq!(game.score, 64);
        // After merging [32, 32] -> 64 and spawning 2 or 4 in (3,3), no neighbors match
        assert!(game.is_finished());
        assert_eq!(game.status, ArcadeRunStatus::Lost);
    }
}
