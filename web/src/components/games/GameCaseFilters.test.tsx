import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { DEFAULT_GAME_FILTERS, type GameFilters } from '../../lib/gameFilters'
import { GameCaseFilters } from './GameCaseFilters'

function Harness({ initial = DEFAULT_GAME_FILTERS, onChange }: { initial?: GameFilters; onChange?: (value: GameFilters) => void }) {
  const [value, setValue] = useState(initial)
  return (
    <GameCaseFilters
      value={value}
      onChange={(next) => {
        setValue(next)
        onChange?.(next)
      }}
      seasonOptions={[
        { value: 'spring', label: 'Spring' },
        { value: 'summer', label: 'Summer' },
      ]}
    />
  )
}

describe('GameCaseFilters', () => {
  it('updates every server filter and local view through accessible controls', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(<Harness onChange={onChange} />)

    await user.selectOptions(screen.getByLabelText('Family'), 'chance_10')
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ family: 'chance_10' }))
    await user.selectOptions(screen.getByLabelText('Rarity'), 'mythic')
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ rarity: 'mythic' }))
    await user.selectOptions(screen.getByLabelText('Pool type'), 'knife_only')
    expect(onChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ pool_type: 'knife_only' }),
    )
    await user.selectOptions(screen.getByLabelText('Season'), 'summer')
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ season: 'summer' }))
    await user.selectOptions(screen.getByLabelText('Availability'), 'false')
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ available: 'false' }))
    await user.selectOptions(screen.getByLabelText('Sort'), 'price')
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ sort: 'price' }))
    await user.selectOptions(screen.getByLabelText('Order'), 'desc')
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ order: 'desc' }))
    await user.click(screen.getByLabelText('Favorites only'))
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ favorites: true }))
    await user.click(screen.getByRole('button', { name: 'List' }))
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ view: 'list' }))
  })

  it('edits the exact event tag filter', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(<Harness onChange={onChange} />)
    const input = screen.getByLabelText('Event tag')
    await user.type(input, 'world_event:major')
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ event_tag: 'world_event:major' }))
  })
})
