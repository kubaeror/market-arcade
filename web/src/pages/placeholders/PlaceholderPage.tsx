import { Link } from 'react-router-dom'
import {
  ArrowLeftRight,
  ArrowRight,
  BookOpen,
  Briefcase,
  ChartSpline,
  History,
  Landmark,
  Newspaper,
  Package,
  PieChart,
  ScrollText,
  Shield,
  Sparkles,
  Store,
  Users,
  Vault,
  type LucideIcon,
} from 'lucide-react'

import { cn } from '../../lib/cn'
import { Badge } from '../../components/ui/Badge'
import { buttonClasses } from '../../components/ui/Button'

interface PlaceholderHighlight {
  title: string
  body: string
}

interface PlaceholderSpec {
  eyebrow: string
  title: string
  accent: 'gold' | 'cyan'
  icon: LucideIcon
  description: string
  highlights: [PlaceholderHighlight, PlaceholderHighlight, PlaceholderHighlight]
  steps: string[]
  primary: { label: string; to: string }
  secondary?: { label: string; to: string }
}

const SPECS: Record<string, PlaceholderSpec> = {
  vault730: {
    eyebrow: 'VAULT730 storefront',
    title: 'The house shop is next in line.',
    accent: 'gold',
    icon: Vault,
    description:
      'A curated CS2 storefront with dynamic pricing, live stock, promos and instant buyback — settled in your Vault Balance. The Vault engine and /api/vault/* endpoints are already live on this server; this page will become the full carousel storefront, cart and intake dashboard in the next build wave.',
    highlights: [
      {
        title: 'Promo hero carousel & flash deals',
        body: 'Active clearance promos with countdowns, stock-left bars and discount-vs-reference badges.',
      },
      {
        title: 'Buy, sell & intake state',
        body: 'SKU quotes, buyback previews, category intake (Open / Limited / Full / Reopening) and daily quota reset timers.',
      },
      {
        title: 'Cart drawer & revalidated checkout',
        body: 'Server-validated cart totals, conflict handling for price/stock changes and all-or-nothing checkout.',
      },
    ],
    steps: ['Category rail & filters', 'Vault item detail', 'Buyback & intake board'],
    primary: { label: 'Browse Market instead', to: '/market' },
    secondary: { label: 'Check live promos API', to: '/market?only_discounted=1' },
  },
  exchange: {
    eyebrow: 'Secondary venues',
    title: 'Exchange, wanted board, OTC, Quiet Desk and Lot House.',
    accent: 'cyan',
    icon: ArrowLeftRight,
    description:
      'The trade-builder will put your inventory beside a partner or contact’s offers with live valuation, commission, top-ups and counter-offers. Wanted ads, private Quiet Desk indications and Bundle/Auction lots share the same escrow engine.',
    highlights: [
      {
        title: 'Three-column trade builder',
        body: 'You give / house valuation / you receive, with commission, balance deltas and partner acceptance logic.',
      },
      {
        title: 'Wanted & Quiet Desks',
        body: 'Browse criteria-based ads and private indications once Cipher is unlocked; Exposure risk stays visible.',
      },
      {
        title: 'Lot House',
        body: 'Bundle Buy-Now lots, Collector Auctions with anti-snipe, and Liquidation lots gated by trust tier.',
      },
    ],
    steps: ['Partner picker', 'Offer builder', 'Wanted / Quiet / Lots tabs'],
    primary: { label: 'Open Market', to: '/market' },
    secondary: { label: 'Visit Network', to: '/network' },
  },
  inventory: {
    eyebrow: 'Inventory & lockers',
    title: 'Your skins, stacks, float and P&L.',
    accent: 'cyan',
    icon: Package,
    description:
      'Group and sort instances and stacks, track average cost basis and unrealized P&L, manage lockers and auto-file rules, and jump into Container Bay, Trade-Up contracts and sticker craft.',
    highlights: [
      {
        title: 'Lockers & auto-file rules',
        body: 'Main Shelf plus custom lockers with colors, icons and first-match auto-file rules.',
      },
      {
        title: 'Container Bay',
        body: 'Open cases and capsules singly or in bulk with key checks, odds preview and EV per open.',
      },
      {
        title: 'Trade-Up & sticker craft',
        body: '10 same-rarity inputs (or 5 Covert) to the next tier, and 1–4 sticker slots with cost-basis updates.',
      },
    ],
    steps: ['Inventory grid', 'Item detail drawer', 'Container Bay'],
    primary: { label: 'Trade on Market', to: '/market' },
    secondary: { label: 'Open Quests', to: '/quests' },
  },
  quests: {
    eyebrow: 'Progression',
    title: 'Campaign, contracts, jobs and The Vault Files.',
    accent: 'gold',
    icon: ScrollText,
    description:
      'Track the four-act campaign across your declared path, pick up daily contracts and weekly missions, claim contact questlines and build trust toward new perks, services and story branches.',
    highlights: [
      {
        title: '4-act campaign',
        body: 'Shared chapters and path-specific variants with choices recorded in The Vault Files journal.',
      },
      {
        title: 'Weekly, daily & jobs boards',
        body: 'Reset-grouped objectives with progress bars, rewards and individual claim confirmations.',
      },
      {
        title: 'Armory challenges',
        body: 'Rotation challenges feed credits toward Armory Pass offers and crate pulls.',
      },
    ],
    steps: ['Campaign tracker', 'Quest cards', 'Choice modal'],
    primary: { label: 'Explore Market', to: '/market' },
    secondary: { label: 'Open Journal', to: '/journal' },
  },
  network: {
    eyebrow: 'Contacts & trust',
    title: 'Twelve contacts. Five trust levels each.',
    accent: 'cyan',
    icon: Users,
    description:
      'Unlock patrons and allies, read their inbox messages, follow questlines and activate perks that shape services across the world — from Mara’s liquidity desk to Iris’s curatorship.',
    highlights: [
      {
        title: 'Trust map',
        body: 'Portraits, roles, firms and patron paths with progress from level 1 to 5.',
      },
      {
        title: 'Perk ladders',
        body: 'Fair-value gauges, intake priority, Quiet Desk cuts and certification access unlocked via trust.',
      },
      {
        title: 'Contact profiles',
        body: 'Bios, active services, offer inboxes and path declaration controls.',
      },
    ],
    steps: ['Contact grid', 'Profile drawer', 'Messages & perks'],
    primary: { label: 'Back to Market', to: '/market' },
    secondary: { label: 'Open Quests', to: '/quests' },
  },
  armory: {
    eyebrow: 'Armory Pass',
    title: 'Credits, rotation offers and Armory Wire.',
    accent: 'gold',
    icon: Shield,
    description:
      'Buy an Armory Pass for $9.99 from Vault Balance, earn credits through XP and challenges, and redeem them for rotating offers with limited redemption slots and revealed odds.',
    highlights: [
      {
        title: 'Rotation banner',
        body: 'Countdown to the next rotation, active passes (0–5) and credit balance.',
      },
      {
        title: 'Offer grid',
        body: 'Credit cost, redemption limits, implied EV hints and one-click redeem with confirmation.',
      },
      {
        title: 'Armory Wire & challenges',
        body: 'Aggregated pass purchases, redemptions and top pulls alongside rotation challenges.',
      },
    ],
    steps: ['Pass purchase flow', 'Offer redemptions', 'Wire feed'],
    primary: { label: 'Return to Market', to: '/market' },
    secondary: { label: 'Read Newsroom', to: '/news' },
  },
  predictions: {
    eyebrow: 'Vault Predictions',
    title: 'Trade event outcomes, not just skins.',
    accent: 'cyan',
    icon: ChartSpline,
    description:
      'Binary prediction markets on world events (regimes, patches, Armory rotations and more) priced by a CPMM engine. Preview stakes, fees and payout scenarios before executing.',
    highlights: [
      {
        title: 'Market cards',
        body: 'Implied probabilities, liquidity, close countdown and your open position.',
      },
      {
        title: 'Trade preview',
        body: '1% fee, share cost, max payout and cap validation shown before confirming.',
      },
      {
        title: 'Positions & resolution',
        body: 'Realized outcomes settle to Market Balance with full history.',
      },
    ],
    steps: ['Market list', 'Trade ticket', 'Portfolio positions'],
    primary: { label: 'Open Market', to: '/market' },
    secondary: { label: 'View Portfolio', to: '/portfolio' },
  },
  news: {
    eyebrow: 'Newsroom & Gazette',
    title: 'Market pulse, headlines, wires and weekly issues.',
    accent: 'gold',
    icon: Newspaper,
    description:
      'The world writes its own news: market pulse and top movers, public tape prints, The Vault Gazette weekly archive, rumor mill with credibility tiers and four live wire feeds.',
    highlights: [
      {
        title: 'Front page & pulse',
        body: 'V730 index chart, regime badge, top movers and editorial headlines from the engine.',
      },
      {
        title: 'Global Tape tab',
        body: 'Every public print across Market, VAULT, Exchange, Lots and OTC — filterable by SKU, venue and size.',
      },
      {
        title: 'Gazette & wires',
        body: 'Weekly issues with top flips, league tables, obituaries and unboxing / armory / liquidation wires.',
      },
    ],
    steps: ['Front page', 'Global Tape table', 'Gazette reader'],
    primary: { label: 'Open Global Tape', to: '/tape' },
    secondary: { label: 'Browse Market', to: '/market' },
  },
  portfolio: {
    eyebrow: 'Portfolio & rankings',
    title: 'Net worth, P&L, leaderboard and leagues.',
    accent: 'gold',
    icon: PieChart,
    description:
      'A complete trader portfolio: net worth history, wallet split, inventory value, realized and unrealized P&L, external inflows, benchmark against V730, plus league divisions and public rankings.',
    highlights: [
      {
        title: 'Net worth & allocation',
        body: 'Market and Vault balances, escrow, inventory FVM, debt and liquidation value.',
      },
      {
        title: 'Leaderboard & league',
        body: 'Division tables with weekly score, ROI and drawdown, join/leave controls and season trophies.',
      },
      {
        title: 'Credit & Lombard',
        body: 'Preview borrowing against collateral with LTV thresholds and margin-call indicators.',
      },
    ],
    steps: ['Portfolio overview', 'Leaderboard filters', 'League tab'],
    primary: { label: 'Back to Market', to: '/market' },
    secondary: { label: 'Open Quests', to: '/quests' },
  },
  tape: {
    eyebrow: 'Global Tape & Replay',
    title: 'Every public print, in chronological order.',
    accent: 'cyan',
    icon: History,
    description:
      'The Global Tape is the public record of the simulated economy: Market fills, VAULT retail and buyback prints, Exchange, Wanted, OTC, Bundle and Auction settlements. Quiet Desk deals never appear here.',
    highlights: [
      {
        title: 'Filterable prints',
        body: 'Filter by SKU, venue, actor or BIG PRINT flag with cursor pagination.',
      },
      {
        title: 'Replay timeline',
        body: 'Scrub price, tape prints and newsroom events side by side to see what moved the market.',
      },
      {
        title: 'Price impact',
        body: 'Each print nudges the simulated Steam reference and FVM within engine caps.',
      },
    ],
    steps: ['Tape table', 'Candles + marks', 'Replay controls'],
    primary: { label: 'Return to Market', to: '/market' },
    secondary: { label: 'Open Newsroom', to: '/news' },
  },
  office: {
    eyebrow: 'Trader HQ',
    title: 'Decorate your private office.',
    accent: 'gold',
    icon: Briefcase,
    description:
      'A cosmetic headquarters with owned furniture, layout presets, guestbook and visits from other profiles. No economic advantage — just a place that shows your progression and style.',
    highlights: [
      {
        title: 'Room layout',
        body: 'Drag-and-drop owned items across slots with saved layouts.',
      },
      {
        title: 'Guestbook',
        body: 'Leave notes on other traders’ offices and read public visits.',
      },
      {
        title: 'Office items',
        body: 'Unlock furniture through quests, Armory and league rewards.',
      },
    ],
    steps: ['Room canvas', 'Item inventory', 'Guestbook'],
    primary: { label: 'Open Market', to: '/market' },
    secondary: { label: 'Open Journal', to: '/journal' },
  },
  journal: {
    eyebrow: 'Trade Journal',
    title: 'Your trades, notes and strategy tags.',
    accent: 'cyan',
    icon: BookOpen,
    description:
      'Review every transaction with strategy tags, thesis notes, per-tag win rate and P&L statistics, holding time, drawdown and CSV export — plus The Vault Files story journal for your campaign choices.',
    highlights: [
      {
        title: 'Trade log',
        body: 'Filters by venue, SKU, tag and outcome with inline note editing.',
      },
      {
        title: 'Per-tag statistics',
        body: 'Win rate, P&L, ROI, holding time and drawdown computed from recorded history.',
      },
      {
        title: 'The Vault Files',
        body: 'Campaign choices, flags and story entries recorded in chronological order.',
      },
    ],
    steps: ['Trade log', 'Tag analytics', 'Story journal'],
    primary: { label: 'Open Market', to: '/market' },
    secondary: { label: 'Open Portfolio', to: '/portfolio' },
  },
}

export function PlaceholderPage({ id }: { id: string }) {
  const spec = SPECS[id] ?? SPECS.portfolio
  const Icon = spec.icon
  const accent = spec.accent === 'gold' ? 'gold' : 'cyan'
  return (
    <div className="mx-auto max-w-[1320px] px-4 py-8 lg:px-6">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface/80 p-6 shadow-card md:p-10">
        <div className="bg-grid pointer-events-none absolute inset-0 opacity-35" aria-hidden />
        <div
          className="pointer-events-none absolute -top-24 -right-16 size-80 rounded-full opacity-25 blur-3xl"
          style={{
            background: `radial-gradient(circle, ${accent === 'gold' ? '#f5c451' : '#39d0c3'} 0%, transparent 70%)`,
          }}
          aria-hidden
        />
        <div className="relative">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className={cn(
                'flex size-10 items-center justify-center rounded-xl border',
                accent === 'gold'
                  ? 'border-gold/35 bg-gold/10 text-gold'
                  : 'border-cyan/35 bg-cyan/10 text-cyan',
              )}
            >
              <Icon className="size-5" aria-hidden />
            </span>
            <Badge
              tone={accent}
              className="inline-flex items-center gap-1.5"
            >
              <Sparkles className="size-3" aria-hidden /> {spec.eyebrow}
            </Badge>
            <span className="rounded-full border border-line bg-bg/50 px-2 py-0.5 text-[10px] tracking-wide text-text3 uppercase">
              Module in build wave 2
            </span>
          </div>
          <h1 className="mt-4 max-w-3xl font-display text-3xl leading-tight font-bold tracking-tight md:text-4xl">
            {spec.title}
          </h1>
          <p className="mt-3 max-w-3xl text-sm leading-relaxed text-text2">{spec.description}</p>
          <div className="mt-6 flex flex-wrap gap-2">
            <Link to={spec.primary.to} className={buttonClasses(accent === 'gold' ? 'primary' : 'market', 'md')}>
              {spec.primary.label} <ArrowRight className="size-4" aria-hidden />
            </Link>
            {spec.secondary && (
              <Link to={spec.secondary.to} className={buttonClasses('secondary', 'md')}>
                {spec.secondary.label}
              </Link>
            )}
            <Link to="/market" className={buttonClasses('ghost', 'md')}>
              <Store className="size-4" aria-hidden /> Market
            </Link>
          </div>
        </div>
      </section>

      <div className="mt-6 grid gap-4 md:grid-cols-3">
        {spec.highlights.map((highlight, index) => (
          <article key={highlight.title} className="card-surface p-5">
            <span
              className={cn(
                'num inline-flex size-8 items-center justify-center rounded-lg border text-xs font-bold',
                accent === 'gold'
                  ? 'border-gold/30 bg-gold/10 text-gold'
                  : 'border-cyan/30 bg-cyan/10 text-cyan',
              )}
            >
              0{index + 1}
            </span>
            <h2 className="mt-3 font-display text-base font-semibold text-text">{highlight.title}</h2>
            <p className="mt-1.5 text-xs leading-relaxed text-text2">{highlight.body}</p>
          </article>
        ))}
      </div>

      <div className="mt-6 flex flex-col gap-3 rounded-panel border border-line bg-surface/60 p-5 md:flex-row md:items-center md:justify-between">
        <div>
          <p className="micro-label text-text3">Planned sections</p>
          <div className="mt-2 flex flex-wrap gap-2">
            {spec.steps.map((step) => (
              <span
                key={step}
                className="rounded-full border border-line bg-bg/50 px-2.5 py-1 text-xs text-text2"
              >
                {step}
              </span>
            ))}
          </div>
        </div>
        <div className="flex items-center gap-2 text-xs text-text3">
          <Landmark className="size-4 text-gold" aria-hidden />
          Every page shares the same shell: balances, world clock, ticker, palette and notifications.
        </div>
      </div>
    </div>
  )
}

