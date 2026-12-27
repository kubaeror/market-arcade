import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { GameCaseDropView } from '../api/games'
import type { OwnedInstance } from './market/ticket/useOwnedInventory'
import { GameCaseOddsTable } from './games/GameCaseOddsTable'
import { OwnedInstancesPicker } from './market/ticket/TicketParts'
import { ApplyRulesPreviewModal } from './inventory/ApplyRulesPreviewModal'

describe('P2 raw-id and ARIA hygiene', () => {
  it('keeps the raw SKU out of the primary odds row and in the technical title only', () => {
    const entry: GameCaseDropView = {
      sku: 'crate-4669_stack',
      name: 'CS20 Case',
      image: '',
      category: 'cases',
      rarity: 'rare',
      stackable: true,
      probability_bps: 100,
      is_top_tier: true,
      expected_intrinsic_value_cents: 100,
      live_intrinsic_value_cents: 120,
    }
    render(<GameCaseOddsTable entries={[entry]} />)
    expect(screen.getByText('CS20 Case')).toBeInTheDocument()
    expect(screen.queryByText('crate-4669_stack')).not.toBeInTheDocument()
    expect(screen.getByTitle('CS20 Case · SKU crate-4669_stack')).toBeInTheDocument()
  })

  it('labels owned instance checkboxes with catalog name and compact instance ref', () => {
    const instance: OwnedInstance = {
      id: 'inst_ab12cd34ef56',
      name: 'AK-47 | Redline',
      locked: false,
      status: 'available',
      floatMicro: 100,
      wearName: 'Field-Tested',
      valueCents: 1_200,
      unlockAtMs: null,
      lockLabel: null,
      blockedReason: null,
      lockAriaLabel: null,
    }
    render(
      <OwnedInstancesPicker
        instances={[instance]}
        selectedIds={[]}
        onChange={vi.fn()}
        loading={false}
      />,
    )
    const checkbox = screen.getByRole('checkbox', {
      name: 'AK-47 | Redline (instance #ab12cd34)',
    })
    expect(checkbox).toBeEnabled()
    expect(screen.queryByRole('checkbox', { name: /inst_ab12/ })).not.toBeInTheDocument()
    expect(screen.getByTitle(/Instance ID: inst_ab12cd34ef56/)).toBeInTheDocument()
  })

  it('uses compact refs in auto-file move rows and keeps raw ids in technical tooltips', () => {
    render(
      <ApplyRulesPreviewModal
        preview={
          {
            moves: [
              {
                kind: 'instance',
                item_id: 'inst_ab12cd34ef56',
                sku: 'skin-ak47-redline_ft_normal',
                from_locker_id: null,
                to_locker_id: 'locker_1',
                rule_id: 'rule_1',
              },
            ],
            moved_instances: 1,
            moved_stacks: 0,
          } as never
        }
        applyError={null}
        applying={false}
        lockerName={(id) => id ?? 'Main'}
        skuNames={new Map([['skin-ak47-redline_ft_normal', 'AK-47 | Redline (Field-Tested)']])}
        onClose={vi.fn()}
        onConfirm={vi.fn()}
      />,
    )
    expect(screen.getByText('AK-47 | Redline (Field-Tested)')).toBeInTheDocument()
    expect(screen.getByText('instance #ab12cd34')).toBeInTheDocument()
    expect(screen.queryByText(/Instance ID|inst_ab12/)).not.toBeInTheDocument()
    expect(screen.getByTitle('Instance ID: inst_ab12cd34ef56')).toBeInTheDocument()
  })
})
