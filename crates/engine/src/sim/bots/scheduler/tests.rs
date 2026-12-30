use super::state::{BotSchedulerState, overdue_upper_bound};

#[test]
fn overdue_window_math_ignores_ticks_before_window() {
    assert_eq!(overdue_upper_bound(3, 20), None);
    assert_eq!(overdue_upper_bound(19, 20), None);
    assert_eq!(overdue_upper_bound(20, 20), Some(1));
    let mut state = BotSchedulerState::default();
    state.turn_order.insert((0, "firm_a".to_string()));
    state.last_turns.insert("firm_a".to_string(), 0);
    assert_eq!(state.overdue_count(3, 20), 0);
    assert_eq!(state.overdue_count(19, 20), 0);
    assert_eq!(state.overdue_count(20, 20), 1);
}

#[test]
fn register_agent_reactivation_uses_max_last_turn_and_first_seen() {
    let mut state = BotSchedulerState::default();
    state.last_turns.insert("firm_a".to_string(), 1);
    state.register_agent("firm_a", "flipper", 10);
    assert_eq!(state.last_turns.get("firm_a"), Some(&10));
    assert!(state.turn_order.contains(&(10, "firm_a".to_string())));
    assert!(!state.turn_order.contains(&(1, "firm_a".to_string())));
    let (violations, gap) = state.fairness_snapshot(12, 5);
    assert_eq!(violations, 0);
    assert_eq!(gap, 2);

    state.remove_agent("firm_a", "flipper");
    state.last_turns.insert("firm_a".to_string(), 50);
    state.register_agent("firm_a", "flipper", 10);
    assert_eq!(state.last_turns.get("firm_a"), Some(&50));
    assert!(state.turn_order.contains(&(50, "firm_a".to_string())));
    let (violations, gap) = state.fairness_snapshot(51, 5);
    assert_eq!(violations, 0);
    assert_eq!(gap, 1);
}
