//! Server-authoritative interactive Blackjack engine (hit-on-soft-17, 3:2 natural).

use rand::Rng;
use shared::{BlackjackSnapshot, BlackjackStatus, Card, Suit};

/// Settlement delta returned when a hand finishes.
///
/// The player's wager is deducted on deal (`-bet`), so `payout` is the total
/// credits returned to the wallet (`0` on loss, `bet` on push, `2*bet` on win,
/// `bet + (bet * 3) / 2` on natural Blackjack).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlackjackSettlement {
    pub status: BlackjackStatus,
    /// Total amount credited back to wallet (always >= 0).
    pub payout: i64,
    /// Net profit/loss relative to before the hand (`payout - bet`).
    pub net_delta: i64,
}

/// Active or recently finished interactive Blackjack hand.
#[derive(Debug, Clone)]
pub struct BlackjackRound {
    pub bet: i64,
    pub player_cards: Vec<Card>,
    pub dealer_cards: Vec<Card>,
    pub status: BlackjackStatus,
    pub last_delta: i64,
}

impl BlackjackRound {
    /// Deal a new hand (2 cards each) and settle immediately if either side has natural 21.
    pub fn start(bet: i64, rng: &mut impl Rng) -> (Self, Option<BlackjackSettlement>) {
        let player_cards = vec![draw_card(rng), draw_card(rng)];
        let dealer_cards = vec![draw_card(rng), draw_card(rng)];
        Self::from_initial_cards(bet, player_cards, dealer_cards)
    }

    /// Construct from explicit opening hands (deterministic entry point for tests).
    pub fn from_initial_cards(
        bet: i64,
        player_cards: Vec<Card>,
        dealer_cards: Vec<Card>,
    ) -> (Self, Option<BlackjackSettlement>) {
        let (player_total, _) = hand_value(&player_cards);
        let (dealer_total, _) = hand_value(&dealer_cards);

        let settlement = match (player_total == 21, dealer_total == 21) {
            (true, true) => Some(BlackjackSettlement {
                status: BlackjackStatus::Push,
                payout: bet,
                net_delta: 0,
            }),
            (true, false) => {
                let profit = (bet * 3) / 2;
                Some(BlackjackSettlement {
                    status: BlackjackStatus::Blackjack,
                    payout: bet + profit,
                    net_delta: profit,
                })
            }
            (false, true) => Some(BlackjackSettlement {
                status: BlackjackStatus::DealerWin,
                payout: 0,
                net_delta: -bet,
            }),
            (false, false) => None,
        };

        let (status, last_delta) = match settlement {
            Some(s) => (s.status, s.net_delta),
            None => (BlackjackStatus::PlayerTurn, 0),
        };

        (
            Self {
                bet,
                player_cards,
                dealer_cards,
                status,
                last_delta,
            },
            settlement,
        )
    }

    pub const fn is_active(&self) -> bool {
        matches!(self.status, BlackjackStatus::PlayerTurn)
    }

    /// Player draws one card. Busts immediately if > 21, or auto-stands at 21.
    pub fn hit(&mut self, rng: &mut impl Rng) -> Option<BlackjackSettlement> {
        if !self.is_active() {
            return None;
        }
        self.player_cards.push(draw_card(rng));
        let (total, _) = hand_value(&self.player_cards);
        if total > 21 {
            let settlement = BlackjackSettlement {
                status: BlackjackStatus::Bust,
                payout: 0,
                net_delta: -self.bet,
            };
            self.status = settlement.status;
            self.last_delta = settlement.net_delta;
            return Some(settlement);
        }
        if total == 21 {
            return Some(self.stand(rng));
        }
        None
    }

    /// Player stands; dealer reveals hole card and hits until hard 17+ or 18+.
    pub fn stand(&mut self, rng: &mut impl Rng) -> BlackjackSettlement {
        loop {
            let (dealer_total, is_soft) = hand_value(&self.dealer_cards);
            if dealer_total < 17 || (dealer_total == 17 && is_soft) {
                self.dealer_cards.push(draw_card(rng));
            } else {
                break;
            }
        }

        let (player_total, _) = hand_value(&self.player_cards);
        let (dealer_total, _) = hand_value(&self.dealer_cards);

        let settlement = if dealer_total > 21 || player_total > dealer_total {
            BlackjackSettlement {
                status: BlackjackStatus::PlayerWin,
                payout: self.bet * 2,
                net_delta: self.bet,
            }
        } else if player_total < dealer_total {
            BlackjackSettlement {
                status: BlackjackStatus::DealerWin,
                payout: 0,
                net_delta: -self.bet,
            }
        } else {
            BlackjackSettlement {
                status: BlackjackStatus::Push,
                payout: self.bet,
                net_delta: 0,
            }
        };

        self.status = settlement.status;
        self.last_delta = settlement.net_delta;
        settlement
    }

    /// Produce wire snapshot, hiding the dealer's hole card while `PlayerTurn`.
    pub fn snapshot(&self, balance: i64, message: Option<String>) -> BlackjackSnapshot {
        let (player_total, _) = hand_value(&self.player_cards);
        let (dealer_cards, dealer_hidden_count, dealer_total) = if self.is_active() {
            let visible: Vec<Card> = self.dealer_cards.iter().take(1).copied().collect();
            let hidden = self.dealer_cards.len().saturating_sub(1) as u8;
            let (vis_total, _) = hand_value(&visible);
            (visible, hidden, vis_total)
        } else {
            let (full_total, _) = hand_value(&self.dealer_cards);
            (self.dealer_cards.clone(), 0, full_total)
        };

        BlackjackSnapshot {
            status: self.status,
            bet: self.bet,
            balance,
            player_cards: self.player_cards.clone(),
            player_total,
            dealer_cards,
            dealer_hidden_count,
            dealer_total,
            last_delta: self.last_delta,
            message,
        }
    }
}

/// Idle table snapshot shown when entering the Casino before betting.
pub fn idle_snapshot(balance: i64, message: Option<String>) -> BlackjackSnapshot {
    BlackjackSnapshot {
        status: BlackjackStatus::Idle,
        bet: 0,
        balance,
        player_cards: Vec::new(),
        player_total: 0,
        dealer_cards: Vec::new(),
        dealer_hidden_count: 0,
        dealer_total: 0,
        last_delta: 0,
        message,
    }
}

/// Compute `(best_total, is_soft)` where Aces count as 11 unless that busts.
pub fn hand_value(cards: &[Card]) -> (u8, bool) {
    let mut total: u8 = 0;
    let mut aces_as_eleven: u8 = 0;

    for card in cards {
        match card.rank {
            1 => {
                total = total.saturating_add(11);
                aces_as_eleven = aces_as_eleven.saturating_add(1);
            }
            2..=10 => total = total.saturating_add(card.rank),
            11..=13 => total = total.saturating_add(10),
            _ => {}
        }
    }

    while total > 21 && aces_as_eleven > 0 {
        total -= 10;
        aces_as_eleven -= 1;
    }

    (total, aces_as_eleven > 0)
}

fn draw_card(rng: &mut impl Rng) -> Card {
    let rank = rng.gen_range(1..=13);
    let suit = match rng.gen_range(0..4) {
        0 => Suit::Spades,
        1 => Suit::Hearts,
        2 => Suit::Diamonds,
        _ => Suit::Clubs,
    };
    Card { rank, suit }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::SmallRng;

    use super::*;

    fn c(rank: u8) -> Card {
        Card {
            rank,
            suit: Suit::Spades,
        }
    }

    #[test]
    fn hand_value_handles_multiple_aces_and_soft_totals() {
        assert_eq!(hand_value(&[c(1), c(6)]), (17, true));
        assert_eq!(hand_value(&[c(1), c(1)]), (12, true));
        assert_eq!(hand_value(&[c(1), c(9), c(10)]), (20, false));
        assert_eq!(hand_value(&[c(13), c(12), c(5)]), (25, false));
    }

    #[test]
    fn natural_blackjack_pays_three_to_two() {
        let (round, settlement) =
            BlackjackRound::from_initial_cards(100, vec![c(1), c(13)], vec![c(9), c(8)]);
        let s = settlement.expect("immediate settlement");
        assert_eq!(s.status, BlackjackStatus::Blackjack);
        assert_eq!(s.payout, 250);
        assert_eq!(s.net_delta, 150);
        assert!(!round.is_active());
    }

    #[test]
    fn active_snapshot_hides_dealer_hole_card() {
        let (round, settlement) =
            BlackjackRound::from_initial_cards(50, vec![c(9), c(7)], vec![c(10), c(8)]);
        assert!(settlement.is_none());
        let snap = round.snapshot(450, None);
        assert_eq!(snap.dealer_cards.len(), 1);
        assert_eq!(snap.dealer_hidden_count, 1);
        assert_eq!(snap.dealer_total, 10);
    }

    #[test]
    fn dealer_hits_on_soft_17_and_settles_deterministically() {
        let mut rng = SmallRng::seed_from_u64(42);
        let (mut round, _) =
            BlackjackRound::from_initial_cards(50, vec![c(10), c(8)], vec![c(1), c(6)]);
        let settlement = round.stand(&mut rng);
        // Dealer started with soft 17 so must have drawn at least 1 card
        assert!(round.dealer_cards.len() >= 3);
        assert!(matches!(
            settlement.status,
            BlackjackStatus::PlayerWin | BlackjackStatus::DealerWin | BlackjackStatus::Push
        ));
    }
}
