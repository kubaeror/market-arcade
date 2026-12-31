import type {
  GameRecord,
  UpgradeInputSummary,
  UpgradePreview,
  UpgradePreviewResult,
  UpgradeResult,
  UpgradeStepPreview,
  UpgradeStepResult,
  UpgraderTargetPage,
  UpgraderTargetView,
} from '../../api/games'
import { GAME_NOW, makeOutcome } from './shared'

export function makeUpgradeRecord(
  overrides: Partial<Extract<GameRecord, { kind: 'upgrade' }>> = {},
): Extract<GameRecord, { kind: 'upgrade' }> {
  return {
    kind: 'upgrade',
    id: 'game_000008',
    serial: 8,
    at_ms: GAME_NOW,
    world_time_ms: GAME_NOW,
    input_summaries: [
      {
        kind: 'instance',
        item_id: 'inst_old',
        sku: 'skin-input',
        qty: 1,
        total_intrinsic_value_cents: 1_000,
        cost_basis_cents: 900,
      },
    ],
    stake_value_cents: 1_000,
    consumed_basis_cents: 900,
    steps: [
      {
        step: 1,
        target_sku: 'skin-target',
        stake_value_cents: 1_000,
        target_expected_value_cents: 2_400,
        raw_chance_bps: 3_958,
        chance_bps: 3_958,
        roll_bps: 1_200,
        won: true,
      },
    ],
    won: true,
    terminal_step: 1,
    delivered: ['i', 'inst_new', 'skin-target', 5_000, 1_200, 222_222, 'doppler', 7],
    delivered_expected_value_cents: 5_000,
    delivered_actual_value_cents: 5_100,
    ...overrides,
  }
}

export function makeUpgraderTarget(
  overrides: Partial<UpgraderTargetView> = {},
): UpgraderTargetView {
  return {
    sku: 'skin-awp-dragon-lore_fn_normal',
    name: 'AWP | Dragon Lore',
    category: 'rifles',
    rarity: 'rarity_ancient_weapon',
    image: 'skin-awp-dragon-lore.png',
    stackable: false,
    expected_value_cents: 20_000,
    advisory_chance_bps: 4_750,
    favorite: false,
    ...overrides,
  }
}

export function makeUpgraderTargetPage(
  overrides: Partial<UpgraderTargetPage> = {},
): UpgraderTargetPage {
  return {
    items: [makeUpgraderTarget()],
    total: 1,
    next_cursor: null,
    ...overrides,
  }
}

export function makeUpgradeInputSummary(
  overrides: Partial<UpgradeInputSummary> = {},
): UpgradeInputSummary {
  return {
    kind: 'instance',
    item_id: 'inst_1',
    sku: 'skin-ak47-redline_ft_normal',
    qty: 1,
    unit_intrinsic_value_cents: 10_000,
    total_intrinsic_value_cents: 10_000,
    cost_basis_cents: 9_000,
    ...overrides,
  }
}

export function makeUpgradeStepPreview(
  overrides: Partial<UpgradeStepPreview> = {},
): UpgradeStepPreview {
  return {
    step: 1,
    target_sku: 'skin-awp-dragon-lore_fn_normal',
    target_name: 'AWP | Dragon Lore',
    target_category: 'rifles',
    target_rarity: 'rarity_ancient_weapon',
    target_image: 'skin-awp-dragon-lore.png',
    target_expected_value_cents: 20_000,
    stake_value_cents: 10_000,
    raw_chance_bps: 4_750,
    chance_bps: 4_750,
    capped: false,
    expected_prize_value_cents: 9_500,
    ...overrides,
  }
}

export function makeUpgradePreview(overrides: Partial<UpgradePreview> = {}): UpgradePreview {
  return {
    input_summaries: [makeUpgradeInputSummary()],
    stake_value_cents: 10_000,
    expected_basis_cents: 9_000,
    eligible_units: 1,
    requested_units: 1,
    steps: [makeUpgradeStepPreview()],
    cumulative_success_bps: 4_750,
    cumulative_expected_prize_value_cents: 9_500,
    ...overrides,
  }
}

export function makeUpgradePreviewResult(
  overrides: Partial<UpgradePreviewResult> = {},
): UpgradePreviewResult {
  return {
    valid: true,
    errors: [],
    preview: makeUpgradePreview(),
    ...overrides,
  }
}

export function makeUpgradeStepResult(
  overrides: Partial<UpgradeStepResult> = {},
): UpgradeStepResult {
  return {
    step: 1,
    target_sku: 'skin-awp-dragon-lore_fn_normal',
    stake_value_cents: 10_000,
    target_expected_value_cents: 20_000,
    raw_chance_bps: 4_750,
    chance_bps: 4_750,
    expected_prize_value_cents: 9_500,
    roll_bps: 1_200,
    won: true,
    ...overrides,
  }
}

export function makeUpgradeResult(overrides: Partial<UpgradeResult> = {}): UpgradeResult {
  return {
    record_id: 'game_000010',
    serial: 10,
    won: true,
    input_summaries: [makeUpgradeInputSummary()],
    stake_value_cents: 10_000,
    expected_basis_cents: 9_000,
    consumed_basis_cents: 9_000,
    steps: [makeUpgradeStepResult()],
    terminal_step: 1,
    delivered: makeOutcome({
      item_id: 'inst_new',
      sku: 'skin-awp-dragon-lore_fn_normal',
      estimated_value_cents: 21_000,
      roll_bps: 1_200,
    }),
    delivered_expected_value_cents: 20_000,
    delivered_actual_intrinsic_value_cents: 21_000,
    message: 'Upgrade won: AWP | Dragon Lore',
    ...overrides,
  }
}
