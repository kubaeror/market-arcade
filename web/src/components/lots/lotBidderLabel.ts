import { actorDisplayName, type ActorLabelOptions } from '../../lib/actorLabels'

export function bidderLabel(
  bidderId: string,
  profileId: string,
  options: Omit<ActorLabelOptions, 'meId'> = {},
): string {
  return actorDisplayName(bidderId, {
    ...options,
    meId: profileId,
    fallback: 'Trader',
  })
}
