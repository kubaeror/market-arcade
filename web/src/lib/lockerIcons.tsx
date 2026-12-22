/** Locker icon renderer. */

import { Archive, Coins, Crown, Flame, Folder, Gem, Mountain, Package, Shield, Star, Tag, Zap } from 'lucide-react'

export function LockerIcon({
  icon,
  className,
}: {
  icon: string
  className?: string
}) {
  switch (icon) {
    case 'shelf':
      return <Archive className={className} aria-hidden />
    case 'lightning':
      return <Zap className={className} aria-hidden />
    case 'mountain':
      return <Mountain className={className} aria-hidden />
    case 'star':
      return <Star className={className} aria-hidden />
    case 'box':
      return <Package className={className} aria-hidden />
    case 'gem':
      return <Gem className={className} aria-hidden />
    case 'crown':
      return <Crown className={className} aria-hidden />
    case 'flame':
      return <Flame className={className} aria-hidden />
    case 'tag':
      return <Tag className={className} aria-hidden />
    case 'shield':
      return <Shield className={className} aria-hidden />
    case 'coins':
      return <Coins className={className} aria-hidden />
    default:
      return <Folder className={className} aria-hidden />
  }
}
