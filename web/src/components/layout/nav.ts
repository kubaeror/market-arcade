import {
  ArrowLeftRight,
  BookOpen,
  Briefcase,
  ChartSpline,
  Gem,
  History,
  Landmark,
  Network,
  Newspaper,
  Package,
  PieChart,
  ScrollText,
  Shield,
  Store,
  TerminalSquare,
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
  { label: 'VAULT730', to: '/vault730', icon: Vault, tone: 'vault' },
  { label: 'Exchange', to: '/exchange', icon: ArrowLeftRight },
  { label: 'Inventory', to: '/inventory', icon: Package },
  { label: 'Quests', to: '/quests', icon: ScrollText },
  { label: 'Network', to: '/network', icon: Network },
  { label: 'Armory', to: '/armory', icon: Shield },
  { label: 'Predictions', to: '/predictions', icon: ChartSpline },
  { label: 'News', to: '/news', icon: Newspaper },
  { label: 'Portfolio', to: '/portfolio', icon: PieChart },
]

export const SECONDARY_NAV: NavItem[] = [
  { label: 'Global Tape', to: '/tape', icon: History },
  { label: 'Office', to: '/office', icon: Briefcase },
  { label: 'Journal', to: '/journal', icon: BookOpen },
  { label: 'Control Center', to: '/operator', icon: TerminalSquare },
]

export const EXTRA_PAGE_NAV: NavItem[] = [
  { label: 'Global Tape', to: '/tape', icon: History },
  { label: 'Office', to: '/office', icon: Briefcase },
  { label: 'Journal', to: '/journal', icon: BookOpen },
]

export const ALL_PAGE_SHORTCUTS: Array<{ label: string; to: string; hint: string; icon: LucideIcon }> = [
  ...PRIMARY_NAV.map((item) => ({ label: item.label, to: item.to, hint: 'Page', icon: item.icon })),
  { label: 'Global Tape', to: '/tape', hint: 'Replay & prints', icon: History },
  { label: 'Office', to: '/office', hint: 'Trader HQ', icon: Briefcase },
  { label: 'Journal', to: '/journal', hint: 'Trade notes', icon: BookOpen },
  { label: 'Trader Profiles', to: '/profiles', hint: 'Switch profile', icon: Landmark },
  { label: 'Gem Vault', to: '/portfolio', hint: 'Leaderboard', icon: Gem },
]
