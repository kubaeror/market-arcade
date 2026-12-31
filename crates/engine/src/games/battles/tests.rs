use super::helpers::select_battle_bots_ranked;
use super::*;
use crate::util::fnv1a;
use domain::games::{BattleMode, GameCaseRarity, GameCaseTheme, PoolType};
use domain::rng::{StreamRng, splitmix64};

fn bot_view(actor_id: &str, vault_balance_cents: i64) -> BattleBotView {
    BattleBotView {
        firm_id: format!("firm_{actor_id}"),
        actor_id: actor_id.to_string(),
        name: format!("Bot {actor_id}"),
        archetype: "flipper".to_string(),
        initials: "BO".to_string(),
        avatar_color: "#000000".to_string(),
        vault_balance_cents,
        weekly_budget_remaining_cents: vault_balance_cents,
    }
}

#[test]
fn battle_winner_seat_highest_underdog_and_vector_comparator() {
    let values = [100, 300, 200];
    let vectors = [vec![100], vec![300], vec![200]];
    let (highest, tie) = battle_winner_seat(BattleMode::Highest, &values, &vectors, None);
    assert_eq!(highest, 1);
    assert!(tie.is_none());
    let (underdog, tie) = battle_winner_seat(BattleMode::Underdog, &values, &vectors, None);
    assert_eq!(underdog, 0);
    assert!(tie.is_none());

    // Same totals; sorted-descending vectors break the tie in opposite
    // directions per mode. Input vectors are sorted internally.
    let tied_values = [20, 20, 20];
    let tied_vectors = [vec![10, 10], vec![20, 0], vec![15, 5]];
    let (highest, tie) = battle_winner_seat(BattleMode::Highest, &tied_values, &tied_vectors, None);
    assert_eq!(highest, 1);
    assert!(tie.is_none());
    let (underdog, tie) =
        battle_winner_seat(BattleMode::Underdog, &tied_values, &tied_vectors, None);
    assert_eq!(underdog, 0);
    assert!(tie.is_none());

    // Mixed zero/large crafted vectors with opposite mode winners.
    let vectors = [vec![0, 50], vec![45, 5], vec![20, 30]];
    let values = [50, 50, 50];
    assert_eq!(
        battle_winner_seat(BattleMode::Highest, &values, &vectors, Some(99)).0,
        0
    );
    assert_eq!(
        battle_winner_seat(BattleMode::Underdog, &values, &vectors, Some(99)).0,
        2
    );
}

#[test]
fn battle_winner_seat_tie_explicit_and_uniform_ascending() {
    for seats in [2usize, 3, 4] {
        let values = vec![100_i64; seats];
        let vectors = vec![vec![100_i64]; seats];
        let expected_tied: Vec<u8> = (0..seats).map(|seat| u8::try_from(seat).unwrap()).collect();
        for roll in 0..seats as u64 {
            let (winner, tie) =
                battle_winner_seat(BattleMode::Highest, &values, &vectors, Some(roll));
            let tie = tie.expect("tie-break metadata");
            assert_eq!(tie.tied_seats, expected_tied);
            assert_eq!(tie.roll_bps, i64::try_from(roll).unwrap());
            assert_eq!(usize::from(tie.winner_seat), usize::try_from(roll).unwrap());
            assert_eq!(winner, tie.winner_seat);
        }
        let (winner, tie) = battle_winner_seat(BattleMode::Underdog, &values, &vectors, None);
        let tie = tie.expect("tie-break metadata");
        assert_eq!(tie.roll_bps, 0);
        assert_eq!(winner, 0);
        assert_eq!(tie.winner_seat, 0);
    }

    // Uniform over many deterministic seeds for 4 tied seats.
    let values = vec![42_i64; 4];
    let vectors = vec![vec![42_i64]; 4];
    let mut counts = [0usize; 4];
    let draws = 4_000u64;
    for seed in 0..draws {
        let roll = StreamRng::derive(seed, "games_tie_test", 0).below(4);
        let (winner, tie) = battle_winner_seat(BattleMode::Underdog, &values, &vectors, Some(roll));
        assert_eq!(winner, u8::try_from(roll).unwrap());
        assert_eq!(tie.expect("tie").roll_bps, i64::try_from(roll).unwrap());
        counts[usize::try_from(roll).unwrap()] += 1;
    }
    for count in counts {
        let count_u64 = u64::try_from(count).unwrap();
        assert!(
            (800..=1_200).contains(&count_u64),
            "tie draw should be uniform, counts={counts:?}"
        );
    }
}

#[test]
fn allocate_battle_basis_largest_remainder_exact() {
    assert!(allocate_battle_basis(0, &[]).is_empty());
    assert_eq!(allocate_battle_basis(100, &[0, 0, 0]), vec![100, 0, 0]);
    assert_eq!(allocate_battle_basis(100, &[1, 1, 1]), vec![34, 33, 33]);
    assert_eq!(allocate_battle_basis(10, &[1, 1, 1]), vec![4, 3, 3]);
    assert_eq!(allocate_battle_basis(10, &[1, 2, 5]), vec![1, 3, 6]);
    assert_eq!(allocate_battle_basis(7, &[1, 2, 4]), vec![1, 2, 4]);
    assert_eq!(allocate_battle_basis(100, &[1, 1, 4]), vec![17, 17, 66]);
    assert_eq!(allocate_battle_basis(5, &[2, 0, 3]), vec![2, 0, 3]);
    let values = [1_i64, 0, 3, 7, 11, 2, 19];
    let bases = allocate_battle_basis(12_345, &values);
    assert_eq!(bases.iter().copied().sum::<i64>(), 12_345);
    assert!(bases.iter().all(|base| *base >= 0));
    let huge_values = [1_i64, i64::MAX / 4, i64::MAX / 4, 0, 9];
    let huge_bases = allocate_battle_basis(999_999_999, &huge_values);
    assert_eq!(huge_bases.iter().copied().sum::<i64>(), 999_999_999);
    assert!(huge_bases.iter().all(|base| *base >= 0));
}

#[test]
fn battle_bot_rank_matches_pinned_hash_formula_and_order() {
    let seed = 730_u64;
    let serial = 12_u64;
    let actor = "bot_firm_alpha";
    let expected = splitmix64(
        seed ^ fnv1a(actor.as_bytes()) ^ splitmix64(serial.wrapping_add(0x9E37_79B9_7F4A_7C15)),
    );
    assert_eq!(battle_bot_rank(seed, serial, actor), expected);

    let eligible = vec![
        bot_view("bot_c", 100),
        bot_view("bot_a", 100),
        bot_view("bot_d", 100),
        bot_view("bot_b", 100),
    ];
    let selected = select_battle_bots_ranked(seed, &eligible, 2, serial);
    assert_eq!(selected.len(), 2);
    let mut expected_order: Vec<BattleBotView> = eligible.clone();
    expected_order.sort_by(|left, right| {
        battle_bot_rank(seed, serial, &left.actor_id)
            .cmp(&battle_bot_rank(seed, serial, &right.actor_id))
            .then_with(|| left.actor_id.cmp(&right.actor_id))
    });
    assert_eq!(selected, expected_order[..2].to_vec());
    let repeated = select_battle_bots_ranked(seed, &eligible, 2, serial);
    assert_eq!(selected, repeated);
    let all = select_battle_bots_ranked(seed, &eligible, 10, serial);
    assert_eq!(all.len(), eligible.len());
    let ranks: Vec<u64> = all
        .iter()
        .map(|bot| battle_bot_rank(seed, serial, &bot.actor_id))
        .collect();
    assert!(ranks.windows(2).all(|pair| pair[0] <= pair[1]));
}

#[test]
fn battle_case_info_is_serializable_shape() {
    // Type/contract smoke check for BattleCaseInfo serialization fields.
    let info = BattleCaseInfo {
        id: "gcase_0001".to_string(),
        name: "Case".to_string(),
        price_cents: 100,
        rarity: GameCaseRarity::Common,
        pool_type: PoolType::Mixed,
        available: true,
        unavailable_reason: None,
        theme: GameCaseTheme {
            palette: "p".to_string(),
            icon: "i".to_string(),
            accent: "#000000".to_string(),
            hero_skus: vec![],
        },
    };
    let value = serde_json::to_value(&info).expect("case info serializes");
    assert_eq!(value["id"], "gcase_0001");
    assert_eq!(value["available"], true);
}
