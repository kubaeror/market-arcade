import { fireEvent, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { MarketFacetsResponse } from '../../api/types'
import { DEFAULT_MARKET_FILTERS, parseMarketFilters } from '../../lib/filters'
import { FilterPanel } from './FilterPanel'
import { ActiveFilterChips } from './MarketToolbar'

const facets: MarketFacetsResponse = {
  categories: [],
  rarities: [],
  collections: [],
  wears: [
    { id: 'fn', name: 'Factory New', count: 100 },
    { id: 'ft', name: 'Field-Tested', count: 80 },
  ],
  editions: [
    { id: 'normal', name: 'Normal', count: 150 },
    { id: 'stattrak', name: 'StatTrak™', count: 30 },
  ],
  sticker_types: [
    { id: 'autograph', name: 'Autograph', count: 8635 },
    { id: 'team', name: 'Team', count: 2228 },
    { id: 'other', name: 'Other', count: 959 },
    { id: 'event', name: 'Event', count: 105 },
  ],
  sticker_effects: [
    { id: 'gold', name: 'Gold', count: 3060 },
    { id: 'holo', name: 'Holo', count: 2235 },
  ],
  tournaments: [
    { id: 'iem_rio_2022', name: 'Iem Rio 2022', count: 600 },
    { id: 'pgl_copenhagen_2024', name: 'Pgl Copenhagen 2024', count: 600 },
  ],
  teams: [
    { id: 'natus_vincere', name: 'Natus Vincere', count: 479 },
    { id: '00_nation', name: '00 Nation', count: 24 },
  ],
  total_skus: 38_346,
  catalog_version: '1.0.0',
}

function renderPanel(
  filters = { ...DEFAULT_MARKET_FILTERS, category: 'stickers' },
  onChange = vi.fn(),
) {
  render(
    <FilterPanel
      filters={filters}
      categories={[]}
      facets={facets}
      savedViews={[]}
      activeCount={0}
      onChange={onChange}
      onReset={vi.fn()}
      onApplyView={vi.fn()}
      onSaveView={vi.fn()}
      onDeleteView={vi.fn()}
    />,
  )
  return onChange
}

describe('Market sticker taxonomy filter controls', () => {
  it('populates controls dynamically from API facets and selects values', async () => {
    const user = userEvent.setup()
    const onChange = renderPanel()
    const typeCombobox = screen.getByRole('combobox', { name: 'Sticker type' })
    expect(typeCombobox).toHaveAttribute('placeholder', 'All sticker types')
    await user.click(typeCombobox)
    expect(screen.getByRole('option', { name: 'Autograph' })).toBeInTheDocument()
    expect(screen.getByRole('option', { name: 'Team' })).toBeInTheDocument()
    await user.click(screen.getByRole('option', { name: 'Team' }))
    expect(onChange).toHaveBeenLastCalledWith({ stickerType: 'team' })

    const effectCombobox = screen.getByRole('combobox', { name: 'Sticker effect' })
    await user.click(effectCombobox)
    await user.click(screen.getByRole('option', { name: 'Gold' }))
    expect(onChange).toHaveBeenLastCalledWith({ stickerEffect: 'gold' })

    const tournamentCombobox = screen.getByRole('combobox', { name: 'Tournament' })
    await user.click(tournamentCombobox)
    await user.click(screen.getByRole('option', { name: 'Iem Rio 2022' }))
    expect(onChange).toHaveBeenLastCalledWith({ tournament: 'iem_rio_2022' })
  })

  it('filters the team list by typed search and supports clearing/all', async () => {
    const user = userEvent.setup()
    const onChange = renderPanel({
      ...DEFAULT_MARKET_FILTERS,
      category: 'stickers',
      team: 'natus_vincere',
    })
    const teamCombobox = screen.getByRole('combobox', { name: 'Team' })
    expect(teamCombobox).toHaveValue('Natus Vincere')
    await user.click(screen.getByRole('button', { name: 'Clear Team' }))
    expect(onChange).toHaveBeenLastCalledWith({ team: '' })

    await user.click(teamCombobox)
    fireEvent.change(teamCombobox, { target: { value: 'nation' } })
    expect(screen.getByRole('option', { name: /00 Nation/ })).toBeInTheDocument()
    expect(screen.queryByRole('option', { name: /Natus Vincere/ })).toBeNull()
    await user.click(screen.getByRole('option', { name: /00 Nation/ }))
    expect(onChange).toHaveBeenLastCalledWith({ team: '00_nation' })

    await user.click(teamCombobox)
    await user.click(screen.getByRole('option', { name: 'All teams' }))
    expect(onChange).toHaveBeenLastCalledWith({ team: '' })
  })

  it('shows active sticker chips with labels and clears each dimension', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <ActiveFilterChips
        filters={{
          ...DEFAULT_MARKET_FILTERS,
          stickerType: 'team',
          stickerEffect: 'gold',
          tournament: 'iem_rio_2022',
          team: '00_nation',
        }}
        categories={[]}
        facets={facets}
        onChange={onChange}
      />,
    )
    expect(screen.getByText('Type: Team')).toBeInTheDocument()
    expect(screen.getByText('Effect: Gold')).toBeInTheDocument()
    expect(screen.getByText('Tournament: Iem Rio 2022')).toBeInTheDocument()
    expect(screen.getByText('Team: 00 Nation')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Clear filter Team: 00 Nation' }))
    expect(onChange).toHaveBeenLastCalledWith({ team: '' })
    await user.click(screen.getByRole('button', { name: 'Clear filter Tournament: Iem Rio 2022' }))
    expect(onChange).toHaveBeenLastCalledWith({ tournament: '' })
  })
})


describe('SearchableSelect keyboard, focus and normalization behavior', () => {
  it('omits All while searching, renders No matches, and Enter picks the first real match', async () => {
    const user = userEvent.setup()
    const onChange = renderPanel()
    const combobox = screen.getByRole('combobox', { name: 'Sticker type' })
    await user.click(combobox)
    expect(screen.getByRole('option', { name: 'All sticker types' })).toBeInTheDocument()
    expect(screen.getByRole('option', { name: 'Team' })).toHaveAttribute('tabindex', '-1')

    fireEvent.change(combobox, { target: { value: 'team' } })
    expect(screen.queryByRole('option', { name: 'All sticker types' })).toBeNull()
    expect(screen.getByRole('option', { name: 'Team' })).toBeInTheDocument()
    expect(combobox).toHaveAttribute(
      'aria-activedescendant',
      screen.getByRole('option', { name: 'Team' }).id,
    )
    fireEvent.keyDown(combobox, { key: 'Enter' })
    expect(onChange).toHaveBeenLastCalledWith({ stickerType: 'team' })
    expect(screen.queryByRole('listbox')).toBeNull()

    await user.click(combobox)
    fireEvent.change(combobox, { target: { value: 'zzz' } })
    expect(screen.getByText('No matches')).toBeInTheDocument()
    expect(
      within(screen.getByRole('listbox', { name: 'Sticker type options' })).queryAllByRole(
        'option',
      ),
    ).toHaveLength(0)
    onChange.mockClear()
    fireEvent.keyDown(combobox, { key: 'Enter' })
    expect(onChange).not.toHaveBeenCalled()
  })

  it('initializes the active option to the selected value and closes when focus leaves the root', async () => {
    const user = userEvent.setup()
    const onChange = renderPanel({
      ...DEFAULT_MARKET_FILTERS,
      category: 'stickers',
      stickerType: 'team',
    })
    const combobox = screen.getByRole('combobox', { name: 'Sticker type' })
    expect(combobox).toHaveValue('Team')
    fireEvent.focus(combobox)
    const teamOption = screen.getByRole('option', { name: 'Team' })
    expect(combobox).toHaveAttribute('aria-activedescendant', teamOption.id)
    fireEvent.keyDown(combobox, { key: 'Enter' })
    expect(onChange).toHaveBeenLastCalledWith({ stickerType: 'team' })

    await user.click(combobox)
    expect(screen.getByRole('listbox', { name: 'Sticker type options' })).toBeInTheDocument()
    // Focus moves from the combobox to the clear button (inside root), then
    // out to the next field; leaving the root closes the listbox.
    await user.tab()
    await user.tab()
    expect(screen.queryByRole('listbox', { name: 'Sticker type options' })).toBeNull()
  })

  it('resolves selections and chips from raw mixed-case URL values via normalization', () => {
    const filters = parseMarketFilters(
      'sticker_type=TEAM&sticker_effect=Gold&tournament=IEM-Rio-2022&team=00%20Nation',
    )
    renderPanel({ ...filters, category: 'stickers' })
    expect(screen.getByRole('combobox', { name: 'Sticker type' })).toHaveValue('Team')
    expect(screen.getByRole('combobox', { name: 'Sticker effect' })).toHaveValue('Gold')
    expect(screen.getByRole('combobox', { name: 'Tournament' })).toHaveValue('Iem Rio 2022')
    expect(screen.getByRole('combobox', { name: 'Team' })).toHaveValue('00 Nation')
  })
})

describe('ActiveFilterChips normalization behavior', () => {
  it('labels and clears normalized taxonomy chips from parsed URLs', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const filters = parseMarketFilters(
      'sticker_type=TEAM&sticker_effect=Gold&tournament=IEM-Rio-2022&team=00%20Nation',
    )
    render(
      <ActiveFilterChips
        filters={filters}
        categories={[]}
        facets={facets}
        onChange={onChange}
      />,
    )
    expect(screen.getByText('Type: Team')).toBeInTheDocument()
    expect(screen.getByText('Tournament: Iem Rio 2022')).toBeInTheDocument()
    expect(screen.getByText('Team: 00 Nation')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Clear filter Type: Team' }))
    expect(onChange).toHaveBeenLastCalledWith({ stickerType: '' })
  })
})
