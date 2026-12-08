//! Server-authoritative Minesweeper engine with first-click safety and fog-of-war.

use rand::Rng;
use rand::seq::SliceRandom;
use shared::{ArcadeRunStatus, ArcadeSnapshot, MineCellView, MinesweeperPreset};

#[derive(Debug, Clone)]
pub struct MinesweeperGame {
    pub preset: MinesweeperPreset,
    pub width: usize,
    pub height: usize,
    pub mines_total: usize,
    mines: Vec<bool>,
    placed: bool,
    revealed: Vec<bool>,
    flagged: Vec<bool>,
    pub moves: u32,
    pub status: ArcadeRunStatus,
    exploded: Option<usize>,
}

impl MinesweeperGame {
    pub fn new(preset: MinesweeperPreset) -> Self {
        let (width, height, mines_total) = preset.dims();
        let len = width * height;
        Self {
            preset,
            width,
            height,
            mines_total,
            mines: vec![false; len],
            placed: false,
            revealed: vec![false; len],
            flagged: vec![false; len],
            moves: 0,
            status: ArcadeRunStatus::Playing,
            exploded: None,
        }
    }

    pub const fn is_finished(&self) -> bool {
        !matches!(self.status, ArcadeRunStatus::Playing)
    }

    fn idx(&self, x: usize, y: usize) -> Option<usize> {
        (x < self.width && y < self.height).then_some(y * self.width + x)
    }

    fn neighbors(&self, x: usize, y: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::with_capacity(8);
        let x_min = x.saturating_sub(1);
        let y_min = y.saturating_sub(1);
        let x_max = (x + 1).min(self.width - 1);
        let y_max = (y + 1).min(self.height - 1);
        for ny in y_min..=y_max {
            for nx in x_min..=x_max {
                if nx != x || ny != y {
                    out.push((nx, ny));
                }
            }
        }
        out
    }

    fn adjacent_mines(&self, x: usize, y: usize) -> u8 {
        self.neighbors(x, y)
            .into_iter()
            .filter(|&(nx, ny)| self.mines[ny * self.width + nx])
            .count() as u8
    }

    fn place_mines_safely(&mut self, safe_x: usize, safe_y: usize, rng: &mut impl Rng) {
        let mut candidates = Vec::with_capacity(self.width * self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                let is_safe_zone = x.abs_diff(safe_x) <= 1 && y.abs_diff(safe_y) <= 1;
                if !is_safe_zone {
                    candidates.push(y * self.width + x);
                }
            }
        }
        candidates.shuffle(rng);
        for idx in candidates.into_iter().take(self.mines_total) {
            self.mines[idx] = true;
        }
        self.placed = true;
    }

    /// Reveal `(x, y)` (flood-filling zero regions). Returns `true` if state changed.
    pub fn reveal(&mut self, x: usize, y: usize, rng: &mut impl Rng) -> bool {
        if self.is_finished() {
            return false;
        }
        let Some(start_idx) = self.idx(x, y) else {
            return false;
        };
        if self.revealed[start_idx] || self.flagged[start_idx] {
            return false;
        }

        if !self.placed {
            self.place_mines_safely(x, y, rng);
        }

        self.moves = self.moves.saturating_add(1);
        self.reveal_internal(x, y);
        self.check_win();
        true
    }

    /// Toggle a flag on an unrevealed cell.
    pub fn toggle_flag(&mut self, x: usize, y: usize) -> bool {
        if self.is_finished() {
            return false;
        }
        let Some(i) = self.idx(x, y) else {
            return false;
        };
        if self.revealed[i] {
            return false;
        }
        self.flagged[i] = !self.flagged[i];
        true
    }

    /// Chord on a revealed numbered cell when surrounding flags match its count.
    pub fn chord(&mut self, x: usize, y: usize) -> bool {
        if self.is_finished() || !self.placed {
            return false;
        }
        let Some(i) = self.idx(x, y) else {
            return false;
        };
        if !self.revealed[i] {
            return false;
        }
        let expected = self.adjacent_mines(x, y);
        if expected == 0 {
            return false;
        }

        let neighbors = self.neighbors(x, y);
        let flag_count = neighbors
            .iter()
            .filter(|&&(nx, ny)| self.flagged[ny * self.width + nx])
            .count() as u8;
        if flag_count != expected {
            return false;
        }

        let mut any_changed = false;
        for (nx, ny) in neighbors {
            let ni = ny * self.width + nx;
            if !self.revealed[ni] && !self.flagged[ni] {
                any_changed = true;
                self.reveal_internal(nx, ny);
                if self.status == ArcadeRunStatus::Lost {
                    break;
                }
            }
        }
        if any_changed {
            self.moves = self.moves.saturating_add(1);
            self.check_win();
        }
        any_changed
    }

    fn reveal_internal(&mut self, start_x: usize, start_y: usize) {
        let start_idx = start_y * self.width + start_x;
        if self.mines[start_idx] {
            self.revealed[start_idx] = true;
            self.exploded = Some(start_idx);
            self.status = ArcadeRunStatus::Lost;
            return;
        }

        let mut stack = vec![(start_x, start_y)];
        while let Some((cx, cy)) = stack.pop() {
            let ci = cy * self.width + cx;
            if self.revealed[ci] || self.flagged[ci] || self.mines[ci] {
                continue;
            }
            self.revealed[ci] = true;
            if self.adjacent_mines(cx, cy) == 0 {
                for (nx, ny) in self.neighbors(cx, cy) {
                    let ni = ny * self.width + nx;
                    if !self.revealed[ni] && !self.flagged[ni] && !self.mines[ni] {
                        stack.push((nx, ny));
                    }
                }
            }
        }
    }

    fn check_win(&mut self) {
        if self.status != ArcadeRunStatus::Playing {
            return;
        }
        let safe_total = self.width * self.height - self.mines_total;
        let revealed_safe = self
            .revealed
            .iter()
            .zip(self.mines.iter())
            .filter(|&(&rev, &mine)| rev && !mine)
            .count();
        if revealed_safe == safe_total {
            self.status = ArcadeRunStatus::Won;
        }
    }

    /// Build fog-of-war-safe board snapshot. Unrevealed mines are hidden until game over.
    pub fn snapshot(&self, best_moves: Option<u32>) -> ArcadeSnapshot {
        let len = self.width * self.height;
        let mut cells = Vec::with_capacity(len);
        let finished = self.is_finished();

        for i in 0..len {
            let x = i % self.width;
            let y = i / self.width;
            let view = if self.exploded == Some(i) {
                MineCellView::ExplodedMine
            } else if finished && self.mines[i] {
                MineCellView::Mine
            } else if self.revealed[i] {
                MineCellView::Revealed(self.adjacent_mines(x, y))
            } else if self.flagged[i] {
                MineCellView::Flagged
            } else {
                MineCellView::Hidden
            };
            cells.push(view);
        }

        let flags_placed = self.flagged.iter().filter(|&&f| f).count();

        ArcadeSnapshot::Minesweeper {
            preset: self.preset,
            width: self.width,
            height: self.height,
            mines_total: self.mines_total,
            flags_placed,
            moves: self.moves,
            cells,
            status: self.status,
            best_moves,
        }
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::SmallRng;

    use super::*;

    #[test]
    fn first_click_is_always_safe_and_enforces_fog_of_war() {
        let mut rng = SmallRng::seed_from_u64(99);
        let mut game = MinesweeperGame::new(MinesweeperPreset::Small);
        assert!(game.reveal(4, 4, &mut rng));
        assert_eq!(game.status, ArcadeRunStatus::Playing);
        assert_eq!(game.moves, 1);

        let snap = game.snapshot(None);
        let ArcadeSnapshot::Minesweeper { cells, .. } = snap else {
            panic!("expected minesweeper snapshot");
        };
        // Fog of war: no Mine or ExplodedMine leaked while Playing
        assert!(
            !cells
                .iter()
                .any(|c| matches!(c, MineCellView::Mine | MineCellView::ExplodedMine))
        );
    }

    #[test]
    fn revealing_all_safe_cells_wins_the_game() {
        let mut rng = SmallRng::seed_from_u64(123);
        let mut game = MinesweeperGame::new(MinesweeperPreset::Small);
        game.reveal(0, 0, &mut rng);

        for y in 0..game.height {
            for x in 0..game.width {
                let i = y * game.width + x;
                if !game.mines[i] && !game.revealed[i] {
                    game.reveal(x, y, &mut rng);
                }
            }
        }
        assert_eq!(game.status, ArcadeRunStatus::Won);
    }

    #[test]
    fn revealing_a_mine_loses_and_exposes_board() {
        let mut rng = SmallRng::seed_from_u64(123);
        let mut game = MinesweeperGame::new(MinesweeperPreset::Small);
        game.reveal(0, 0, &mut rng);

        let mine_idx = game.mines.iter().position(|&m| m).expect("at least 1 mine");
        let mx = mine_idx % game.width;
        let my = mine_idx / game.width;
        game.reveal(mx, my, &mut rng);
        assert_eq!(game.status, ArcadeRunStatus::Lost);

        let ArcadeSnapshot::Minesweeper { cells, .. } = game.snapshot(None) else {
            panic!("expected minesweeper snapshot");
        };
        assert_eq!(cells[mine_idx], MineCellView::ExplodedMine);
    }
}
