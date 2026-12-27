import {
  ArrowLeftRight,
  BookOpen,
  Briefcase,
  ChartSpline,
  CreditCard,
  Filter,
  Flame,
  Gamepad2,
  History,
  Landmark,
  Layers,
  Network,
  Newspaper,
  Package,
  PieChart,
  PlayCircle,
  ScrollText,
  Shield,
  Store,
  TerminalSquare,
  Trophy,
  Vault,
  type LucideIcon,
} from 'lucide-react'

export interface NavItem {
  label: string
  to: string
  icon: LucideIcon
  tone?: 'market' | 'vault'
}

export const PRIMARY_NAV: NavItem[] = [
  { label: 'Market', to: '/market', icon: Store, tone: 'market' },
  { label: 'Collections', to: '/collections', icon: Layers },
  { label: 'Hall of Fame', to: '/hall-of-fame', icon: Trophy },
  { label: 'VAULT730', to: '/vault', icon: Vault, tone: 'vault' },
  { label: 'Games', to: '/games', icon: Gamepad2 },
  { label: 'Trade', to: '/trade', icon: ArrowLeftRight },
  { label: 'Inventory', to: '/inventory', icon: Package },
  { label: 'Quests', to: '/quests', icon: ScrollText },
  { label: 'Network', to: '/network', icon: Network },
  { label: 'Armory', to: '/armory', icon: Shield },
  { label: 'Predictions', to: '/predictions', icon: ChartSpline },
  { label: 'News', to: '/news', icon: Newspaper },
  { label: 'Portfolio', to: '/portfolio', icon: PieChart },
]

export const SECONDARY_NAV: NavItem[] = [
  { label: 'Agent directory', to: '/directory', icon: Network },
  { label: 'Legacy hall', to: '/legacy-hall', icon: ScrollText },
  { label: 'Sticker Boom', to: '/sticker-boom', icon: Flame },
  { label: 'Exchange desks', to: '/exchange?tab=offers', icon: ArrowLeftRight },
  { label: 'Global Tape', to: '/news?tab=tape', icon: History },
  { label: 'Screener', to: '/screener', icon: Filter },
  { label: 'Replay', to: '/replay', icon: PlayCircle },
  { label: 'Credit', to: '/credit', icon: CreditCard },
  { label: 'Office', to: '/office', icon: Briefcase },
  { label: 'Journal', to: '/journal', icon: BookOpen },
  { label: 'Control Center', to: '/operator', icon: TerminalSquare },
]

export const ALL_PAGE_SHORTCUTS: Array<{ label: string; to: string; hint: string; icon: LucideIcon }> = [
  ...PRIMARY_NAV.map((item) => ({ label: item.label, to: item.to, hint: 'Page', icon: item.icon })),
  { label: 'Agent directory', to: '/directory', hint: 'Generated firms & public profiles', icon: Network },
  { label: 'Legacy hall', to: '/legacy-hall', hint: 'Archived firms, obituaries, factions & arcs', icon: ScrollText },
  { label: 'Sticker Boom', to: '/sticker-boom', hint: 'Booms, countdowns, movers', icon: Flame },
  { label: 'Exchange desks', to: '/exchange?tab=offers', hint: 'Offers, wanted, quiet, lots', icon: ArrowLeftRight },
  { label: 'Global Tape', to: '/news?tab=tape', hint: 'Prints & tape', icon: History },
  { label: 'Screener', to: '/screener', hint: 'Saved screens & alerts', icon: Filter },
  { label: 'Replay', to: '/replay', hint: 'Scrub the tape', icon: PlayCircle },
  { label: 'Credit', to: '/credit', hint: 'Lombard & LTV', icon: CreditCard },
  { label: 'Office', to: '/office', hint: 'Trader HQ', icon: Briefcase },
  { label: 'Journal', to: '/journal', hint: 'Trade notes', icon: BookOpen },
  { label: 'Trader Profiles', to: '/profiles', hint: 'Switch profile', icon: Landmark },
  { label: 'Vault Gazette', to: '/news?tab=gazette', hint: 'Weekly issues', icon: Newspaper },
]
