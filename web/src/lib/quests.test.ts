import { describe, expect, it } from 'vitest'

import type { ObjectiveView, QuestView, RewardDef } from '../api/types'
import { passProgress } from './armory'
import {
  choiceConsequenceHints,
  formatObjectiveObjective,
  formatReward,
  objectiveKindLabel,
  prerequisiteSummary,
  questCategoryLabel,
  questIsBoardCategory,
  questStatusMeta,
  romanAct,
} from './quests'
import {
  clampTrustLevel,
  consignmentEligible,
  contactServiceActions,
  nextPerkFor,
  serviceAction,
  trustPips,
  trustProgress,
} from './network'

function objective(overrides: Partial<ObjectiveView> = {}): ObjectiveView {
  return {
    kind: 'trade_count',
    target_count: 5,
    current_count: 3,
    target_value_cents: null,
    current_value_cents: 0,
    completed: false,
    description: null,
    filters: null,
    ...overrides,
  }
}

function quest(overrides: Partial<QuestView> = {}): QuestView {
  return {
    id: 'q_1',
    category: 'campaign',
    path: null,
    title: 'Test Quest',
    description: 'Description',
    giver: 'mara_voss',
    chapter: 1,
    act: 1,
    status: 'active',
    visibility: 'auto',
    reset_group: null,
    period_key: null,
    accepted_at_ms: null,
    completed_at_ms: null,
    claimed_at_ms: null,
    expires_at_ms: null,
    chosen_choice: null,
    objectives: [],
    optional_objectives: [],
    choices: [],
    rewards: [],
    prerequisites: {},
    time_limit_ms: null,
    repeatable: false,
    precomplete_on_activate: false,
    requires_active_path: false,
    contact_questline: null,
    milestone: null,
    journal: '',
    tags: [],
    tracked: false,
    optional_done: false,
    in_current_pool: true,
    ...overrides,
  }
}

describe('quest objective formatters', () => {
  it('labels all representative objective kinds', () => {
    expect(objectiveKindLabel('trade_count')).toBe('Complete market trades')
    expect(objectiveKindLabel('quiet_trade')).toBe('Complete Quiet Desk deals')
    expect(objectiveKindLabel('net_worth')).toBe('Reach net worth')
    expect(objectiveKindLabel('unknown_kind_here')).toBe('Unknown kind here')
  })

  it('formats count objectives with percent', () => {
    const display = formatObjectiveObjective(objective())
    expect(display).toEqual({
      title: 'Complete market trades',
      current: '3',
      target: '5',
      percent: 60,
      detail: '3 / 5',
    })
  })

  it('formats cents value objectives and marks completed at 100%', () => {
    const display = formatObjectiveObjective(
      objective({
        kind: 'trade_volume',
        target_count: 1,
        current_count: 0,
        target_value_cents: 100_000,
        current_value_cents: 25_000,
        description: 'Trade $1,000 volume',
      }),
    )
    expect(display.title).toBe('Trade $1,000 volume')
    expect(display.current).toBe('$250.00')
    expect(display.target).toBe('$1,000.00')
    expect(display.percent).toBe(25)
    const done = formatObjectiveObjective(
      objective({
        kind: 'realized_profit',
        target_value_cents: 10_000,
        current_value_cents: 12_000,
        completed: true,
      }),
    )
    expect(done.percent).toBe(100)
  })

  it('formats float share and contact trust objectives', () => {
    const floatObj = formatObjectiveObjective(
      objective({ kind: 'hold_float_percent', target_count: 10, current_value_cents: 550 }),
    )
    expect(floatObj.current).toBe('5.5%')
    expect(floatObj.target).toBe('10%')
    expect(floatObj.percent).toBe(55)
    const trust = formatObjectiveObjective(
      objective({ kind: 'contact_trust', target_count: 3, current_count: 2 }),
    )
    expect(trust.detail).toBe('Level 2 / Level 3')
    expect(trust.percent).toBe(67)
  })
})

describe('quest reward formatters', () => {
  const rewards: RewardDef[] = [
    { kind: 'cash', wallet: 'vault', amount_cents: 2_500 },
    { kind: 'xp', xp: 500 },
    { kind: 'trust', contact: 'mara_voss', trust_amount: 25 },
    { kind: 'armory_credits', credits: 10 },
    { kind: 'title', title_id: 'title_first_flip' },
    { kind: 'unlock_contact', contact: 'cipher_nowak' },
    { kind: 'loot', loot: { sku: 'sticker-34_stack', quantity: 3 } },
  ]

  it('formats each reward kind with label and detail', () => {
    expect(formatReward(rewards[0], {})).toEqual({
      kind: 'cash',
      label: '$25.00',
      detail: 'Vault Balance',
    })
    expect(formatReward(rewards[1], {}).label).toBe('500 XP')
    expect(formatReward(rewards[2], { mara_voss: 'Mara Voss' })).toMatchObject({
      label: '+25 trust',
      detail: 'Mara Voss',
    })
    expect(formatReward(rewards[3], {}).label).toBe('10 Armory credits')
    expect(formatReward(rewards[4], {}).label).toBe('Title first flip')
    expect(formatReward(rewards[5], { cipher_nowak: 'Cipher' }).label).toBe('Unlock Cipher')
    expect(formatReward(rewards[6], {}).label).toContain('3×')
  })

  it('derives choice consequence hints and default reward fallback', () => {
    const hints = choiceConsequenceHints(
      {
        id: 'c1',
        prompt: 'Help Mara',
        journal: 'Mara nods.',
        effects: [
          { kind: 'trust', contact: 'mara_voss', delta: 2 },
          { kind: 'set_flag', flag: 'helped_mara' },
          { kind: 'reward', reward: { kind: 'cash', wallet: 'market', amount_cents: 500 } },
        ],
      },
      { mara_voss: 'Mara Voss' },
    )
    expect(hints[0]).toBe('+2 trust with Mara Voss')
    expect(hints[1]).toBe('Sets story flag: Helped mara')
    expect(hints[2]).toContain('Immediate reward: $5.00')
    expect(formatReward({ kind: 'mystery' }, {}).label).toBe('Mystery')
  })
})

describe('quest metadata helpers', () => {
  it('maps statuses, categories, acts and board categories', () => {
    expect(questStatusMeta('completed')).toMatchObject({ label: 'Ready to claim', tone: 'profit' })
    expect(questStatusMeta('choice_required').tone).toBe('warn')
    expect(questCategoryLabel('daily')).toBe('Daily contract')
    expect(questCategoryLabel('contact')).toBe('Contact questline')
    expect(romanAct(1)).toBe('I')
    expect(romanAct(4)).toBe('IV')
    expect(romanAct(9)).toBe('9')
    expect(questIsBoardCategory('weekly')).toBe(false)
    expect(questIsBoardCategory('daily')).toBe(true)
    expect(questIsBoardCategory('job')).toBe(true)
    expect(questIsBoardCategory('legacy')).toBe(true)
  })

  it('summarizes prerequisites', () => {
    const summary = prerequisiteSummary({
      quests: ['a', 'b'],
      flags: ['met_cipher'],
      trust: [{ contact: 'mara_voss', min_level: 2 }],
    })
    expect(summary).toEqual(['2 prerequisite quests', 'Flags: Met cipher', 'Mara voss trust L2'])
    expect(quest({ id: 'x' }).category).toBe('campaign')
  })
})

describe('network and armory display helpers', () => {
  it('computes trust pips, progress and next perk teaser', () => {
    expect(trustPips(3)).toEqual(['filled', 'filled', 'filled', 'empty', 'empty'])
    expect(clampTrustLevel(9)).toBe(5)
    expect(trustProgress({ level: 2, xp: 500, next_level_xp: 2000 })).toEqual({
      percent: 25,
      label: '500 / 2000 trust XP',
    })
    expect(trustProgress({ level: 5, xp: 0, next_level_xp: null })).toEqual({
      percent: 100,
      label: 'Max trust',
    })
    const contact = {
      unlocked: true,
      level: 1,
      perks: [
        { level: 1, id: 'a', name: 'First', description: '', feature_tags: [], params: {}, unlocked: true },
        { level: 2, id: 'b', name: 'Second', description: '', feature_tags: [], params: {}, unlocked: false },
      ],
    }
    expect(nextPerkFor(contact).label).toBe('Next L2: Second')
    expect(nextPerkFor({ ...contact, unlocked: false }).label).toBe('L1 perk: First')
  })

  it('maps services and consignment eligibility', () => {
    expect(serviceAction('quiet_desk').to).toBe('/exchange?tab=quiet')
    const actions = contactServiceActions({ id: 'mara_voss', services: ['exchange_partner', 'liquidity_desk'] })
    expect(actions[0].to).toBe('/exchange?tab=trade&partner=contact_mara_voss')
    expect(actions).toHaveLength(2)
    expect(consignmentEligible({ id: 'iris_chen', unlocked: true, level: 3 })).toBe(true)
    expect(consignmentEligible({ id: 'iris_chen', unlocked: true, level: 2 })).toBe(false)
    expect(consignmentEligible({ id: 'mira_okafor', unlocked: true, level: 4 })).toBe(true)
    expect(consignmentEligible({ id: 'mara_voss', unlocked: true, level: 5 })).toBe(false)
  })

  it('computes Armory pass credit progress', () => {
    const progress = passProgress(
      {
        id: 'apass_1',
        activated_at_ms: 0,
        xp_credit_progress: 1_250,
        completed: false,
        completed_at_ms: null,
        rotation_index: 0,
        credits_earned: 12,
      },
      40,
      4_000,
    )
    expect(progress.creditsEarned).toBe(12)
    expect(progress.remainingCredits).toBe(28)
    expect(progress.percent).toBe(31)
    const completed = passProgress(
      {
        id: 'apass_2',
        activated_at_ms: 0,
        xp_credit_progress: 4_000,
        completed: true,
        completed_at_ms: 99,
        rotation_index: 0,
        credits_earned: 40,
      },
      40,
      4_000,
    )
    expect(completed.percent).toBe(100)
    expect(completed.remainingCredits).toBe(0)
  })
})
