import { createRef } from 'react'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import { exchangePreviewDecisionMeta } from '../../lib/exchange'
import { PageShell } from '../layout/PageShell'
import { PageHeader, StorefrontPageHeader } from '../layout/PageHeader'
import { ButtonLink } from './ButtonLink'
import { Panel } from './Card'
import { Table, TBody, TD, TH, THead, TR } from './Table'
import { CatalogToolbar } from './CatalogToolbar'
import { DiscountField, FacetCheckboxGroup, FilterChips, FilterDrawer, FilterSection, FilterSidebar, PriceField, FloatField, FacetCheckbox } from './Filters'
import { IconButton } from './IconButton'
import { InstantSellButton } from './InstantSellButton'
import { ItemFrame } from './ItemFrame'
import { clampPage } from '../../lib/pagination'
import { Pagination } from './Pagination'
import { SectionHeading } from './SectionHeading'
import { SkeletonGrid } from './Skeleton'
import { PageLoadingState } from './States'
import { DecisionBadge, StatusBadge } from './StatusBadge'
import { PageTabs, SegmentedControl, Tabs } from './Tabs'
import { ViewToggle } from './ViewToggle'

describe('PageShell and headers', () => {
  it('maps the three approved page widths and shared padding/rhythm', () => {
    const { rerender, container } = render(<PageShell width="wide">content</PageShell>)
    const root = container.firstElementChild as HTMLElement
    expect(root.className).toContain('max-w-[1720px]')
    expect(root.className).toContain('px-4')
    expect(root.className).toContain('space-y-4')
    rerender(<PageShell width="reading">content</PageShell>)
    expect((container.firstElementChild as HTMLElement).className).toContain('max-w-[1320px]')
    rerender(<PageShell width="public">content</PageShell>)
    expect((container.firstElementChild as HTMLElement).className).toContain('max-w-[1200px]')
  })

  it('renders compact PageHeader/StorefrontPageHeader with heading, eyebrow, badges and actions', () => {
    render(
      <PageHeader
        eyebrow="Market"
        title="Catalog"
        subtitle="Live quotes"
        badges={<span>badge</span>}
        actions={<button type="button">Action</button>}
      />,
    )
    expect(screen.getByRole('heading', { level: 1, name: 'Catalog' })).toBeInTheDocument()
    expect(screen.getByText('Market')).toBeInTheDocument()
    expect(screen.getByText('badge')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Action' })).toBeInTheDocument()

    const { container } = render(<StorefrontPageHeader title="VAULT730 Storefront" />)
    expect(container.querySelector('.hero-surface')).toBeTruthy()
  })

  it('PageHeader supports aria-label and aria-labelledby region wiring', () => {
    const { rerender } = render(
      <PageHeader ariaLabel="Hall of Fame overview" title="Hall of Fame" />,
    )
    expect(screen.getByRole('region', { name: 'Hall of Fame overview' })).toBeInTheDocument()
    rerender(
      <PageHeader
        ariaLabelledBy="quests-title"
        titleId="quests-title"
        title="Quests"
      />,
    )
    const heading = screen.getByRole('heading', { name: 'Quests' })
    expect(heading).toHaveAttribute('id', 'quests-title')
    expect(screen.getByRole('region', { name: 'Quests' })).toBeInTheDocument()
  })

  it('renders PageHeader supporting children below the compact header', () => {
    render(
      <PageHeader hero title="Quests" subtitle="Progress">
        <p>Hero stats</p>
      </PageHeader>,
    )
    expect(screen.getByRole('heading', { level: 1, name: 'Quests' })).toBeInTheDocument()
    expect(screen.getByText('Hero stats')).toBeInTheDocument()
  })

  it('ItemFrame renders a token-backed rarity frame with overlay children and focus-within ring', async () => {
    const user = userEvent.setup()
    const { container } = render(
      <ItemFrame image="skin.png" alt="AK-47 | Test" color="#ff0000" className="size-20">
        <a href="#media" className="absolute inset-0">
          Open media
        </a>
      </ItemFrame>,
    )
    expect((container.firstElementChild as HTMLElement).className).toContain(
      'has-[:focus-visible]:ring-2',
    )
    expect(screen.getByAltText('AK-47 | Test')).toHaveAttribute('src', '/images/skin.png')
    await user.tab()
    expect(screen.getByRole('link', { name: 'Open media' })).toHaveFocus()
  })

  it('Table compact density overrides the default body font size explicitly', () => {
    const { rerender } = render(
      <Table>
        <THead><TR><TH>Head</TH></TR></THead>
        <TBody><TR><TD>Cell</TD></TR></TBody>
      </Table>,
    )
    expect(document.querySelector('table')?.className).toContain('text-xs')
    rerender(
      <Table compact>
        <THead><TR><TH>Head</TH></TR></THead>
        <TBody><TR><TD>Cell</TD></TR></TBody>
      </Table>,
    )
    expect(document.querySelector('table')?.className).toContain('text-micro')
    expect(document.querySelector('table')?.className).not.toContain('text-xs')
  })

  it('SectionHeading renders the shared scale, count and action', () => {
    render(
      <SectionHeading
        size="lg"
        title="Best Deals"
        count={12}
        subtitle="Deep discounts"
        action={<button type="button">See all</button>}
      />,
    )
    const heading = screen.getByRole('heading', { level: 2, name: /Best Deals/ })
    expect(heading.className).toContain('text-xl')
    expect(screen.getByText('12')).toBeInTheDocument()
    expect(screen.getByText('Deep discounts')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'See all' })).toBeInTheDocument()
  })
})

describe('Panel header variants', () => {
  it('renders feature intro headers with icon, description and action and omits an empty body', () => {
    const { container } = render(
      <Panel
        headerVariant="feature"
        tone="lavender"
        title="Wanted Board"
        subtitle="Post escrowed buy orders."
        icon={<span>icon</span>}
        action={<button type="button">New wanted ad</button>}
      />,
    )
    expect(screen.getByRole('heading', { level: 2, name: 'Wanted Board' })).toBeInTheDocument()
    expect(screen.getByText('Post escrowed buy orders.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'New wanted ad' })).toBeInTheDocument()
    expect(container.querySelector('section > div')).toBeNull()
  })
})

describe('Pagination', () => {
  it('clamps page bounds and disables boundary controls', () => {
    expect(clampPage(0, 5)).toBe(1)
    expect(clampPage(9, 5)).toBe(5)
    expect(clampPage(Number.NaN, 5)).toBe(1)
    expect(clampPage(1, 0)).toBe(1)

    const onPageChange = vi.fn()
    const { rerender } = render(
      <Pagination page={1} totalPages={3} total={48} perPage={24} onPageChange={onPageChange} />,
    )
    expect(screen.getByRole('button', { name: 'First page' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Previous page' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Next page' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Last page' })).toBeEnabled()
    expect(screen.getByText(/Page/)).toHaveTextContent('Page 1 of 3 · 48 SKUs · 24 per page')

    rerender(
      <Pagination page={3} totalPages={3} total={48} perPage={24} onPageChange={onPageChange} />,
    )
    expect(screen.getByRole('button', { name: 'Next page' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Last page' })).toBeDisabled()
  })

  it('navigates within bounds and ignores out-of-range clicks', async () => {
    const user = userEvent.setup()
    const onPageChange = vi.fn()
    render(<Pagination page={2} totalPages={3} onPageChange={onPageChange} />)
    await user.click(screen.getByRole('button', { name: 'Next page' }))
    expect(onPageChange).toHaveBeenLastCalledWith(3)
    await user.click(screen.getByRole('button', { name: 'First page' }))
    expect(onPageChange).toHaveBeenLastCalledWith(1)
    await user.click(screen.getByRole('button', { name: 'Previous page' }))
    expect(onPageChange).toHaveBeenLastCalledWith(1)
  })

  it('renders nothing when there is only one page', () => {
    const { container } = render(
      <Pagination page={1} totalPages={1} onPageChange={vi.fn()} />,
    )
    expect(container).toBeEmptyDOMElement()
  })
})

describe('ViewToggle, sections and filter primitives', () => {
  it('toggles grid/list view state with pressed semantics', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(<ViewToggle value="grid" onChange={onChange} />)
    expect(screen.getByRole('button', { name: 'Grid view' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByRole('button', { name: 'List view' })).toHaveAttribute('aria-pressed', 'false')
    await user.click(screen.getByRole('button', { name: 'List view' }))
    expect(onChange).toHaveBeenCalledWith('list')
  })

  it('parses and commits price/float filter controls', async () => {
    const user = userEvent.setup()
    const onPrice = vi.fn()
    const onFloat = vi.fn()
    render(
      <div>
        <PriceField label="Min price" cents="" onCommit={onPrice} />
        <FloatField label="Float min" micro="" onCommit={onFloat} />
      </div>,
    )
    const price = screen.getByLabelText('Min price')
    await user.type(price, '12.34')
    await user.tab()
    expect(onPrice).toHaveBeenLastCalledWith('1234')

    const float = screen.getByLabelText('Float min')
    await user.type(float, '0.25')
    await user.tab()
    expect(onFloat).toHaveBeenLastCalledWith('250000')
  })

  it('shows count-bearing facet checkboxes and emits toggles', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <FacetCheckbox
        label="Stickers"
        count={1234}
        checked={false}
        onChange={onChange}
      />,
    )
    expect(screen.getByText('1234')).toBeInTheDocument()
    await user.click(screen.getByRole('checkbox', { name: /Stickers/ }))
    expect(onChange).toHaveBeenCalledWith(true)
  })

  it('CatalogToolbar and FilterSidebar expose shared layout slots and sticky rail offset', () => {
    render(
      <div>
        <CatalogToolbar title="Catalog" meta="42 SKUs" actions={<button type="button">Sort</button>} chips={<span>chips</span>} />
        <FilterSidebar ariaLabel="Market filters"><span>rail</span></FilterSidebar>
      </div>,
    )
    expect(screen.getByRole('heading', { level: 2, name: 'Catalog' })).toBeInTheDocument()
    expect(screen.getByText('42 SKUs')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Sort' })).toBeInTheDocument()
    expect(screen.getByText('chips')).toBeInTheDocument()
    const aside = screen.getByRole('complementary', { name: 'Market filters' })
    expect(aside.className).toContain('hidden')
    expect(aside.querySelector('.sticky')?.className).toContain('top-[var(--shell-sticky-top)]')
  })

  it('renders count-bearing facet groups and shared discount parsing', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    const onDiscount = vi.fn()
    render(
      <div>
        <FacetCheckboxGroup
          ariaLabel="Rarity"
          options={[
            { value: 'rare', label: 'Rare', count: 12, color: '#4b69ff' },
            { value: 'mythical', label: 'Mythical', count: 6 },
          ]}
          selected={(value) => value === 'rare'}
          onToggle={onToggle}
        />
        <DiscountField label="Min discount" bps="" onCommit={onDiscount} />
      </div>,
    )
    expect(screen.getByRole('group', { name: 'Rarity' })).toBeInTheDocument()
    expect(screen.getByText('12')).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: /Rare/ })).toBeChecked()
    await user.click(screen.getByRole('checkbox', { name: /Mythical/ }))
    expect(onToggle).toHaveBeenLastCalledWith('mythical', true)
    const discount = screen.getByLabelText('Min discount')
    await user.type(discount, '15')
    await user.tab()
    expect(onDiscount).toHaveBeenLastCalledWith('1500')
  })

  it('FilterSection toggles content and renders active chips with clear buttons', async () => {
    const user = userEvent.setup()
    const onRemove = vi.fn()
    render(
      <div>
        <FilterSection title="Price" defaultOpen>
          <span>fields</span>
        </FilterSection>
        <FilterChips
          chips={[{ key: 'cat', label: 'Stickers', onRemove }]}
          onClearAll={vi.fn()}
        />
      </div>,
    )
    expect(screen.getByText('fields')).toBeVisible()
    await user.click(screen.getByRole('button', { name: 'Clear filter Stickers' }))
    expect(onRemove).toHaveBeenCalledTimes(1)
    expect(screen.getByText('Active')).toBeInTheDocument()
  })

  it('FilterChips keeps the single-clear affordance when exactly one chip is active', async () => {
    const user = userEvent.setup()
    const onClearAll = vi.fn()
    render(
      <FilterChips
        chips={[{ key: 'cat', label: 'Stickers', onRemove: vi.fn() }]}
        onClearAll={onClearAll}
      />,
    )
    await user.click(screen.getByRole('button', { name: 'Clear all' }))
    expect(onClearAll).toHaveBeenCalledTimes(1)
  })

  it('FilterDrawer shares bottom sheet shell and Reset + Show results footer', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    const onReset = vi.fn()
    render(
      <FilterDrawer
        open
        onClose={onClose}
        title="Market filters"
        total={1234}
        onReset={onReset}
      >
        <div>filter body</div>
      </FilterDrawer>,
    )
    const dialog = screen.getByRole('dialog', { name: 'Market filters' })
    expect(dialog).toHaveTextContent('filter body')
    await user.click(screen.getByRole('button', { name: 'Reset' }))
    expect(onReset).toHaveBeenCalledTimes(1)
    await user.click(screen.getByRole('button', { name: 'Show 1,234 results' }))
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})

describe('Buttons, icon buttons and badges', () => {
  it('ButtonLink renders router links with the shared button contract', () => {
    render(
      <MemoryRouter>
        <ButtonLink to="/vault" variant="market" size="sm" leftIcon={<span>i</span>}>
          Open Vault
        </ButtonLink>
      </MemoryRouter>,
    )
    const link = screen.getByRole('link', { name: /Open Vault/ })
    expect(link).toHaveAttribute('href', '/vault')
    expect(link.className).toContain('gradient-market')
  })

  it('InstantSellButton renders the single mint gradient CTA', async () => {
    const user = userEvent.setup()
    const onClick = vi.fn()
    render(<InstantSellButton onClick={onClick} />)
    const button = screen.getByRole('button', { name: /Instant Sell/ })
    expect(button.className).toContain('gradient-instant-sell')
    await user.click(button)
    expect(onClick).toHaveBeenCalledTimes(1)
  })

  it('InstantSellButton collapses its label responsively while keeping the accessible name', () => {
    render(<InstantSellButton responsiveLabel />)
    const button = screen.getByRole('button', { name: 'Instant Sell' })
    expect(button.querySelector('.hidden.sm\\:inline')).toHaveTextContent('Instant Sell')
  })

  it('IconButton standardizes xs/sm/md sizes and round shape', () => {
    const ref = createRef<HTMLButtonElement>()
    render(
      <IconButton ref={ref} label="Close" size="xs" shape="round">
        <span>x</span>
      </IconButton>,
    )
    const button = screen.getByRole('button', { name: 'Close' })
    expect(button.className).toContain('size-6')
    expect(button.className).toContain('rounded-full')
    expect(button).toHaveAttribute('title', 'Close')
    expect(ref.current).toBe(button)
  })

  it('StatusBadge and DecisionBadge centralize tone semantics', () => {
    expect(exchangePreviewDecisionMeta('counter').tone).toBe('warn')
    const { rerender } = render(<StatusBadge tone="positive">Accepted</StatusBadge>)
    expect(screen.getByText('Accepted').className).toContain('text-profit')
    rerender(<DecisionBadge decision="counter" />)
    const inline = screen.getByText('Partner will counter')
    expect(inline).toHaveAttribute('data-decision-tone', 'warn')
    expect(inline.className).toContain('text-warn')
    rerender(<DecisionBadge decision="accept" block />)
    const block = screen.getByText('Partner will accept').closest('[data-decision-tone]')
    expect(block).toHaveAttribute('data-decision-tone', 'profit')
  })
})

describe('Tabs variants and keyboard contract', () => {

  it('supports Home and End roving focus, and has no dead segment marker', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const { container } = render(
      <MemoryRouter>
        <Tabs
          ariaLabel="Sections"
          variant="segment"
          value="two"
          onChange={onChange}
          items={[
            { id: 'one', label: 'One' },
            { id: 'two', label: 'Two' },
            { id: 'three', label: 'Three' },
          ]}
        />
      </MemoryRouter>,
    )
    const two = screen.getByRole('tab', { name: 'Two' })
    two.focus()
    await user.keyboard('{End}')
    expect(screen.getByRole('tab', { name: 'Three' })).toHaveFocus()
    await user.keyboard('{Home}')
    expect(screen.getByRole('tab', { name: 'One' })).toHaveFocus()
    expect(container.querySelector('[data-segment-marker]')).toBeNull()
  })

  it('PageTabs uses pills by default and SegmentedControl uses segment variant', () => {
    const { rerender } = render(
      <PageTabs
        ariaLabel="Page"
        value="a"
        onChange={vi.fn()}
        items={[
          { id: 'a', label: 'A' },
          { id: 'b', label: 'B' },
        ]}
      />,
    )
    expect(screen.getByRole('tab', { name: 'A' }).className).toContain('rounded-full')
    rerender(
      <SegmentedControl
        ariaLabel="Segmented"
        value="a"
        onChange={vi.fn()}
        items={[
          { id: 'a', label: 'A' },
          { id: 'b', label: 'B' },
        ]}
      />,
    )
    expect(screen.getByRole('tablist', { name: 'Segmented' }).className).toContain('rounded-panel')
    rerender(
      <SegmentedControl
        ariaLabel="Compact segmented"
        segmentAppearance="control"
        value="a"
        onChange={vi.fn()}
        items={[
          { id: 'a', label: 'A' },
          { id: 'b', label: 'B' },
        ]}
      />,
    )
    const compactTrack = screen.getByRole('tablist', { name: 'Compact segmented' })
    expect(compactTrack.className).toContain('rounded-control')
    expect(compactTrack.className).not.toContain('rounded-panel')
  })
})

describe('Shared loading skeletons', () => {
  it('SkeletonGrid and PageLoadingState expose one status label without duplicate aria-label', () => {
    const { rerender } = render(<SkeletonGrid count={2} label="Loading SKUs" />)
    const gridStatus = screen.getByRole('status')
    expect(gridStatus).toHaveAttribute('aria-busy', 'true')
    expect(gridStatus).not.toHaveAttribute('aria-label')
    expect(within(gridStatus).getByText('Loading SKUs')).toHaveClass('sr-only')
    rerender(<PageLoadingState count={3} label="Loading vault" />)
    const status = screen.getByRole('status')
    expect(status).toHaveAttribute('aria-busy', 'true')
    expect(status).not.toHaveAttribute('aria-label')
    expect(within(status).getByText('Loading vault')).toHaveClass('sr-only')
  })
})
