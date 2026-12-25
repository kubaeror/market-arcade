import { act, fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { PromoCampaignView } from '../../api/types'
import { CampaignCarousel } from './CampaignCarousel'

function campaign(overrides: Partial<PromoCampaignView> = {}): PromoCampaignView {
  return {
    id: 'camp_1',
    template_id: 'camp_sticker_boom',
    kind: 'sticker_boom',
    state: 'active',
    title: 'Sticker Boom',
    subtitle: 'Up to -50% on stickers across the Vault.',
    eyebrow: 'LIVE BOOM',
    badge: 'UP TO -50%',
    cta: {
      label: 'Shop stickers',
      link: '/vault?campaign=camp_1&promo_only=true',
      filter: {
        categories: ['stickers'],
        category: 'stickers',
        collection: null,
        promo_only: true,
        max_price_cents: null,
        sort: 'discount',
      },
    },
    discount_bps: { min_bps: 3000, max_bps: 5500, actual_bps: 5120 },
    starts_at_ms: 1,
    ends_at_ms: 10_000_000,
    countdown_ms: 9_000_000,
    theme: 'sticker_boom',
    accent: '#38bdf8',
    gradient: 'linear-gradient(135deg,#0ea5e9,#6366f1)',
    banner_art: 'campaigns/sticker-boom',
    category: 'stickers',
    collection: null,
    categories: ['stickers'],
    collections: [],
    stock_total: 100,
    stock_left: 64,
    promo_available_units: 40,
    featured_skus: ['sticker-34_stack'],
    items: [
      {
        sku: 'sticker-34_stack',
        base_id: 'sticker-34',
        name: 'Sticker | Banana',
        base_name: 'Sticker | Banana',
        image: 'sticker-34.png',
        category: 'stickers',
        rarity: 'rarity_common',
        collection: null,
        stackable: true,
        reference_price_cents: 99,
        fvm_cents: 95,
        price_cents: 115,
        sale_price_cents: 48,
        discount_bps: 5151,
        promo_id: 'promo_1',
        promo_discount_bps: 5151,
        stock_units: 12,
        promo_remaining: 12,
        promo_available_units: 12,
        promo_qty_limit: 16,
      },
    ],
    boom_kinds: ['sticker_boom'],
    ...overrides,
  }
}

describe('CampaignCarousel', () => {
  afterEach(() => {
    vi.useRealTimers()
  })

  it('renders server campaign copy, montage items, chips and CTA', async () => {
    const onShop = vi.fn()
    const onViewItem = vi.fn()
    const user = userEvent.setup()
    render(
      <CampaignCarousel
        campaigns={[campaign()]}
        worldTimeMs={1_000}
        fallback={[]}
        onShop={onShop}
        onViewItem={onViewItem}
      />,
    )

    expect(screen.getByRole('heading', { name: 'Sticker Boom' })).toBeInTheDocument()
    expect(screen.getByText('Up to -50% on stickers across the Vault.')).toBeInTheDocument()
    expect(screen.getByText('UP TO -50%')).toBeInTheDocument()
    expect(screen.getByText('LIVE BOOM')).toBeInTheDocument()
    expect(screen.getByText('40 of 100 left at promo price')).toBeInTheDocument()
    expect(screen.queryByText(/64 \/ 100/)).not.toBeInTheDocument()
    expect(screen.getByText(/Up to -51%/i)).toBeInTheDocument()
    expect(screen.getByText(/\d{2}:\d{2}:\d{2}/)).toBeInTheDocument()
    const slide = document.querySelector('[data-hero-gradient="purple"]') as HTMLElement
    expect(slide).toBeTruthy()
    expect(slide.getAttribute('style')).toContain('rgb(75, 46, 216)')
    expect(slide.getAttribute('style')).not.toContain('rgb(14, 165, 233)')

    await user.click(screen.getByRole('button', { name: /Shop stickers/i }))
    expect(onShop).toHaveBeenCalledWith('/vault?campaign=camp_1&promo_only=true')

    await user.click(screen.getByRole('button', { name: /View deal: Sticker \| Banana/i }))
    expect(onViewItem).toHaveBeenCalledWith(expect.objectContaining({ sku: 'sticker-34_stack' }))
  })

  it('paginates multiple campaigns with dots and wraps around with arrows', async () => {
    const user = userEvent.setup()
    render(
      <CampaignCarousel
        campaigns={[
          campaign(),
          campaign({
            id: 'camp_2',
            title: 'Knife & Glove Deals',
            subtitle: 'High-tier knives and gloves up to -40%.',
            badge: 'UP TO -40%',
            cta: {
              label: 'Browse knives',
              link: '/vault?campaign=camp_2&promo_only=true',
              filter: {
                categories: ['knives', 'gloves'],
                category: null,
                collection: null,
                promo_only: true,
                max_price_cents: null,
                sort: 'discount',
              },
            },
          }),
        ]}
        worldTimeMs={1_000}
        fallback={[]}
        onShop={vi.fn()}
        onViewItem={vi.fn()}
      />,
    )

    expect(screen.getByRole('heading', { name: 'Sticker Boom' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Show campaign 2: Knife & Glove Deals' }))
    expect(screen.getByRole('heading', { name: 'Knife & Glove Deals' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Browse knives/i })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Next campaign' }))
    expect(screen.getByRole('heading', { name: 'Sticker Boom' })).toBeInTheDocument()
  })

  it('keeps the purple hero base for every slide even when campaign data carries a green/orange gradient', () => {
    render(
      <CampaignCarousel
        campaigns={[
          campaign({
            id: 'camp_green',
            title: 'Green Campaign',
            accent: '#22c55e',
            gradient: 'linear-gradient(135deg,#16a34a,#f97316)',
          }),
        ]}
        worldTimeMs={1_000}
        fallback={[]}
        onShop={vi.fn()}
        onViewItem={vi.fn()}
      />,
    )
    const slide = document.querySelector('[data-hero-gradient="purple"]') as HTMLElement
    expect(slide).toBeTruthy()
    expect(slide.getAttribute('style')).toContain('rgb(75, 46, 216)')
    expect(slide.getAttribute('style')).toContain('rgb(183, 167, 255)')
    expect(slide.getAttribute('style')).not.toContain('rgb(22, 163, 74)')
    expect(slide.getAttribute('style')).not.toContain('rgb(249, 115, 22)')
  })

  it('offers an explicit Pause/Play autoplay control (WCAG 2.2.2)', () => {
    vi.useFakeTimers()
    render(
      <CampaignCarousel
        campaigns={[
          campaign(),
          campaign({
            id: 'camp_2',
            title: 'Knife & Glove Deals',
            subtitle: 'High-tier knives and gloves up to -40%.',
          }),
        ]}
        worldTimeMs={1_000}
        fallback={[]}
        onShop={vi.fn()}
        onViewItem={vi.fn()}
      />,
    )

    const pauseButton = screen.getByRole('button', { name: 'Pause carousel autoplay' })
    expect(pauseButton).toHaveAttribute('aria-pressed', 'false')
    fireEvent.click(pauseButton)
    expect(
      screen.getByRole('button', { name: 'Play carousel autoplay' }),
    ).toHaveAttribute('aria-pressed', 'true')

    act(() => {
      vi.advanceTimersByTime(7_000)
    })
    expect(screen.getByRole('heading', { name: 'Sticker Boom' })).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Play carousel autoplay' }))
    act(() => {
      vi.advanceTimersByTime(7_000)
    })
    expect(screen.getByRole('heading', { name: 'Knife & Glove Deals' })).toBeInTheDocument()
  })

  it('uses fallback slides when no campaign is active', () => {
    render(
      <CampaignCarousel
        campaigns={[]}
        worldTimeMs={0}
        fallback={[
          {
            id: 'fallback',
            eyebrow: 'WELCOME',
            title: 'Buy, sell and trade CS2 skins.',
            subtitle: 'Fallback storefront copy.',
            ctaLabel: 'Play now',
            ctaLink: '/market',
          },
        ]}
        onShop={vi.fn()}
        onViewItem={vi.fn()}
      />,
    )
    expect(screen.getByRole('heading', { name: 'Buy, sell and trade CS2 skins.' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Play now/i })).toBeInTheDocument()
  })

  it('shows Promo sold out when the effective campaign promo units reach zero', () => {
    render(
      <CampaignCarousel
        campaigns={[campaign({ stock_left: 50, promo_available_units: 0 })]}
        worldTimeMs={1_000}
        fallback={[]}
        onShop={vi.fn()}
        onViewItem={vi.fn()}
      />,
    )
    expect(screen.getByText('Promo sold out')).toBeInTheDocument()
    expect(screen.queryByText(/left at promo price/)).not.toBeInTheDocument()
  })

  it('uses stock-capped item fallback instead of raw stock_left when effective units are absent', () => {
    const legacy = campaign({
      stock_left: 50,
      stock_total: 100,
      promo_available_units: undefined,
      items: [
        {
          ...campaign().items[0],
          stock_units: 12,
          promo_remaining: 30,
          promo_available_units: undefined,
        },
      ],
    })
    const { container } = render(
      <CampaignCarousel
        campaigns={[legacy]}
        worldTimeMs={1_000}
        fallback={[]}
        onShop={vi.fn()}
        onViewItem={vi.fn()}
      />,
    )
    expect(screen.getByText('12 of 100 left at promo price')).toBeInTheDocument()
    expect(screen.queryByText(/50 \/ 100|50 of 100/)).not.toBeInTheDocument()
    expect(container).not.toBeEmptyDOMElement()
  })

})
