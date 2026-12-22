import {
  Archive,
  Coins,
  Crown,
  Flame,
  Folder,
  Gem,
  Mountain,
  Package,
  Shield,
  Star,
  Tag,
  Zap,
  type LucideIcon,
} from 'lucide-react'

export const LOCKER_ICON_OPTIONS: Array<{ value: string; label: string; icon: LucideIcon }> = [
  { value: 'shelf', label: 'Shelf', icon: Archive },
  { value: 'lightning', label: 'Lightning', icon: Zap },
  { value: 'mountain', label: 'Mountain', icon: Mountain },
  { value: 'star', label: 'Star', icon: Star },
  { value: 'box', label: 'Box', icon: Package },
  { value: 'gem', label: 'Gem', icon: Gem },
  { value: 'crown', label: 'Crown', icon: Crown },
  { value: 'flame', label: 'Flame', icon: Flame },
  { value: 'tag', label: 'Tag', icon: Tag },
  { value: 'shield', label: 'Shield', icon: Shield },
  { value: 'coins', label: 'Coins', icon: Coins },
  { value: 'folder', label: 'Folder', icon: Folder },
]


export const LOCKER_COLORS = [
  '#8b5a2b',
  '#3aa17e',
  '#4a6fa5',
  '#6f59ea',
  '#a34d7a',
  '#d2694b',
  '#5b7a9e',
  '#7a5ca8',
  '#3f9b9b',
  '#9e5c5c',
]

