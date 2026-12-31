import type {
  GameResultSellPreview,
  GameResultSellResult,
} from '../../api/games'
import type { InventoryItem } from '../../api/types'

export function makeSellPreview(
  overrides: Partial<GameResultSellPreview> = {},
): GameResultSellPreview {
  return {
    lines: [
      {
        kind: 'instance',
        item_id: 'inst_1',
        sku: 'skin-ak47-redline_ft_normal',
        qty: 1,
        current_intrinsic_value_cents: 2_000,
        selected: true,
        skip_reason: null,
        buyback_unit_cents: 1_500,
        buyback_total_cents: 1_500,
        error: null,
      },
      {
        kind: 'instance',
        item_id: 'inst_2',
        sku: 'skin-target',
        qty: 1,
        current_intrinsic_value_cents: 8_000,
        selected: false,
        skip_reason: 'threshold_not_met',
        buyback_unit_cents: null,
        buyback_total_cents: null,
        error: null,
      },
    ],
    selected_count: 1,
    total_proceeds_cents: 1_500,
    wallet_vault_cents: 100_000,
    can_execute: true,
    ...overrides,
  }
}

export function makeInventoryItem(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'skin-ak47-redline_ft_normal',
    base_id: 'skin-ak47-redline',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'skin-ak47-redline.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_classified',
    rarity_name: 'Classified',
    rarity_color: '#d32ce6',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 123_456,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 1_000,
    unit_cost_cents: 1_000,
    value_cents: 1_000,
    unit_value_cents: 1_000,
    pnl_cents: 0,
    acquired_at_ms: 1,
    source: 'market',
    locker_id: null,
    effective_locker_id: null,
    tags: [],
    provenance_eligible: false,
    promo_purchase: false,
    ...overrides,
  }
}

export function makeStackInventoryItem(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return makeInventoryItem({
    kind: 'stack',
    id: 'stk_1',
    instance_id: null,
    stack_id: 'stk_1',
    sku: 'sticker-34_stack',
    base_id: 'sticker-34',
    name: 'Sticker | Mystery',
    base_name: 'Sticker | Mystery',
    image: 'sticker-34.png',
    category: 'stickers',
    category_name: 'Stickers',
    rarity: 'rarity_rare',
    rarity_name: 'High Grade',
    rarity_color: '#4b69ff',
    qty: 5,
    float_micro: null,
    wear: null,
    wear_name: null,
    edition: null,
    value_cents: 500,
    unit_value_cents: 100,
    cost_basis_cents: 250,
    unit_cost_cents: 50,
    ...overrides,
  })
}

export function makeSellResult(
  overrides: Partial<GameResultSellResult> = {},
): GameResultSellResult {
  return {
    sold: [
      {
        kind: 'instance',
        item_id: 'inst_1',
        sku: 'skin-ak47-redline_ft_normal',
        qty: 1,
        current_intrinsic_value_cents: 2_000,
        proceeds_cents: 1_500,
        ledger_entry_id: 77,
      },
    ],
    skipped: [
      {
        kind: 'instance',
        item_id: 'inst_2',
        sku: 'skin-target',
        qty: 1,
        current_intrinsic_value_cents: 8_000,
        selected: false,
        skip_reason: 'threshold_not_met',
        buyback_unit_cents: null,
        buyback_total_cents: null,
        error: null,
      },
    ],
    total_proceeds_cents: 1_500,
    wallet_vault_after_cents: 101_500,
    sold_groups: [
      {
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        qty: 1,
        proceeds_cents: 1_500,
      },
    ],
    skipped_groups: [
      {
        sku: 'skin-target',
        display_name: 'AK-47 | Target',
        qty: 1,
        reason: 'threshold_not_met',
      },
    ],
    ...overrides,
  }
}
