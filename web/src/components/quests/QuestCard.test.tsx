import { fireEvent, render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { QuestView } from '../../api/types'
import type { QuestActions } from '../../hooks/useQuestActions'
import { QuestCard } from './QuestCard'

function mutationStub() {
  return {
    mutate: vi.fn(),
    reset: vi.fn(),
    isPending: false,
    isError: false,
    variables: undefined,
    error: null,
  }
}

function actionsStub(): QuestActions {
  return {
    accept: mutationStub(),
    decline: mutationStub(),
    claim: mutationStub(),
    choose: mutationStub(),
    track: mutationStub(),
  } as unknown as QuestActions
}

function quest(overrides: Partial<QuestView> = {}): QuestView {
  return {
    id: 'daily_flip',
    category: 'daily',
    path: null,
    title: 'Quick flip',
    description: 'Make a market trade.',
    giver: 'board',
    chapter: null,
    act: null,
    status: 'available',
    visibility: 'board',
    reset_group: 'daily',
    period_key: 'day:1',
    accepted_at_ms: null,
    completed_at_ms: null,
    claimed_at_ms: null,
    expires_at_ms: null,
    chosen_choice: null,
    objectives: [
      {
        kind: 'trade_count',
        target_count: 1,
        current_count: 0,
        target_value_cents: null,
        current_value_cents: 0,
        completed: false,
        description: 'Complete 1 market trade',
        filters: null,
      },
    ],
    optional_objectives: [],
    choices: [],
    rewards: [{ kind: 'cash', wallet: 'vault', amount_cents: 500 }],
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

describe('QuestCard', () => {
  it('confirms accepting a board contract and calls accept mutation', () => {
    const actions = actionsStub()
    render(<QuestCard quest={quest()} contactNames={{}} nowMs={1_000} actions={actions} />)
    expect(screen.getByText('Daily contract')).toBeInTheDocument()
    expect(screen.getByText('Complete 1 market trade')).toBeInTheDocument()
    expect(screen.getByText('$5.00')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Sign contract' }))
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText(/Accept “Quick flip”/)).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Sign contract' }))
    expect(actions.accept.mutate).toHaveBeenCalledWith(quest(), expect.anything())
  })

  it('confirms claiming a completed quest reward', () => {
    const actions = actionsStub()
    const completed = quest({
      id: 'campaign_1',
      category: 'campaign',
      visibility: 'auto',
      status: 'completed',
      title: 'First steps',
      chapter: 1,
      act: 1,
      rewards: [{ kind: 'xp', xp: 120 }],
    })
    render(<QuestCard quest={completed} contactNames={{}} nowMs={1_000} actions={actions} />)
    fireEvent.click(screen.getByRole('button', { name: 'Claim reward' }))
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText(/Claim rewards for “First steps”/)).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Claim reward' }))
    expect(actions.claim.mutate).toHaveBeenCalledWith(completed, expect.anything())
  })

  it('tracks active quests and opens choice modal for branching quests', () => {
    const actions = actionsStub()
    const active = quest({
      id: 'branch_1',
      category: 'contact',
      visibility: 'auto',
      status: 'choice_required',
      title: 'A favour',
      choices: [
        { id: 'help', prompt: 'Help them', journal: 'You helped.', effects: [{ kind: 'trust', contact: 'mara_voss', delta: 1 }] },
        { id: 'refuse', prompt: 'Refuse', journal: 'You refused.', effects: [] },
      ],
    })
    render(
      <QuestCard
        quest={active}
        contactNames={{ mara_voss: 'Mara Voss' }}
        nowMs={1_000}
        actions={actions}
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: 'Track' }))
    expect(actions.track.mutate).toHaveBeenCalledWith({ quest: active, tracked: true })
    fireEvent.click(screen.getByRole('button', { name: 'Make choice' }))
    expect(screen.getByText('Help them')).toBeInTheDocument()
    expect(screen.getByText('+1 trust with Mara Voss')).toBeInTheDocument()
    fireEvent.click(screen.getByText('Help them').closest('button')!)
    fireEvent.click(screen.getByRole('button', { name: 'Confirm choice' }))
    expect(actions.choose.mutate).toHaveBeenCalledWith(
      { quest: active, choice: 'help' },
      expect.anything(),
    )
  })
})
