import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { AutoFileRule } from '../../api/types'
import { AutoFileRuleRow } from './AutoFileRuleRow'

const rule: AutoFileRule = {
  id: 'rule_1',
  name: 'Knives to Shelf',
  enabled: true,
  locker_id: 'locker_1',
  conditions: { category: 'knives' },
}

describe('AutoFileRuleRow', () => {
  it('renders the rule summary and forwards enable/reorder/delete actions', () => {
    const onToggle = vi.fn()
    const onReorder = vi.fn()
    const onDelete = vi.fn()
    render(
      <ol>
        <AutoFileRuleRow
          rule={rule}
          index={0}
          total={2}
          lockerLabel="Main Shelf"
          busyRuleId={null}
          onToggle={onToggle}
          onReorder={onReorder}
          onDelete={onDelete}
        />
      </ol>,
    )

    expect(screen.getByText('Knives to Shelf')).toBeInTheDocument()
    expect(screen.getByText('→ Main Shelf')).toBeInTheDocument()
    expect(screen.getByText('Category Knives')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Disable rule 1' }))
    expect(onToggle).toHaveBeenCalledWith(rule, { enabled: false })
    expect(screen.getByRole('button', { name: 'Move rule 1 up' })).toBeDisabled()
    fireEvent.click(screen.getByRole('button', { name: 'Move rule 1 down' }))
    expect(onReorder).toHaveBeenCalledWith(0, 1)
    fireEvent.click(screen.getByRole('button', { name: 'Delete rule 1' }))
    expect(onDelete).toHaveBeenCalledWith(rule)
  })

  it('falls back to a numbered name and disables the enable toggle while busy', () => {
    render(
      <ol>
        <AutoFileRuleRow
          rule={{ ...rule, name: null, enabled: false }}
          index={1}
          total={2}
          lockerLabel="Main Shelf"
          busyRuleId="rule_1"
          onToggle={vi.fn()}
          onReorder={vi.fn()}
          onDelete={vi.fn()}
        />
      </ol>,
    )
    expect(screen.getByText('Rule 2')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Enable rule 2' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Delete rule 2' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Move rule 2 down' })).toBeDisabled()
  })
})
