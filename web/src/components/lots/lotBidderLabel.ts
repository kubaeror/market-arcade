import { humanizeKey } from '../../lib/format'

export function bidderLabel(bidderId: string, profileId: string): string {
  if (bidderId === profileId) {
    return 'You'
  }
  if (bidderId.startsWith('profile_')) {
    return `Profile ${bidderId.slice(8)}`
  }
  if (bidderId.startsWith('bot_')) {
    return humanizeKey(bidderId.slice(4))
  }
  return humanizeKey(bidderId)
}
