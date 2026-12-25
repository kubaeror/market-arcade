import type { PartnerInfo } from '../../api/types'
import { Avatar } from '../ui/Avatar'

export interface PartnerAvatarProps {
  partner: PartnerInfo
  size?: 'xs' | 'sm' | 'md'
}

/** Shared partner identity avatar (trade desk, contacts, bot firms, local profiles). */
export function PartnerAvatar({ partner, size = 'sm' }: PartnerAvatarProps) {
  if (partner.kind === 'contact' && partner.contact) {
    return (
      <Avatar
        initials={partner.name
          .split(/\s+/)
          .map((part) => part[0] ?? '')
          .join('')
          .slice(0, 2)}
        color="#2e5d8f"
        accent="#7fb2e5"
        size={size}
        label={`${partner.name} avatar`}
      />
    )
  }
  const palette =
    partner.model === 'trade_desk'
      ? { color: '#8a6a1f', accent: '#806cf5' }
      : partner.model === 'sniper'
        ? { color: '#5a2a2a', accent: '#f05f75' }
        : partner.model === 'collector'
          ? { color: '#4b2e7a', accent: '#c084fc' }
          : partner.model === 'whale'
            ? { color: '#1f5570', accent: '#b7a7ff' }
            : { color: '#374151', accent: '#9ca3af' }
  const initials =
    partner.kind === 'trade_desk'
      ? 'TD'
      : partner.name
          .split(/\s+/)
          .map((part) => part[0] ?? '')
          .join('')
          .slice(0, 2)
  return (
    <Avatar
      initials={initials || 'P'}
      color={palette.color}
      accent={palette.accent}
      size={size}
      label={`${partner.name} avatar`}
    />
  )
}
