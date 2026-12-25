import { CheckCircle2, Lock } from 'lucide-react'

import type { ContactDetail } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, pluralize } from '../../lib/format'
import { humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'

export function ContactPerksTab({ contact }: { contact: ContactDetail }) {
  return (
                  <section className="space-y-2">
                    <p className="text-[11px] text-text3">
                      Perks unlock automatically as trust rises. Active perks apply across the world and never lock
                      mechanics away.
                    </p>
                    <div className="overflow-hidden rounded-xl border border-line">
                      <div className="hidden grid-cols-[90px_minmax(0,1fr)_100px] gap-3 border-b border-line bg-bg/50 px-3 py-2 text-[10px] tracking-[0.12em] text-text3 uppercase sm:grid">
                        <span>Level</span>
                        <span>Perk</span>
                        <span className="text-right">Status</span>
                      </div>
                      <ul className="divide-y divide-line/70">
                        {[...contact.perks]
                          .sort((a, b) => a.level - b.level)
                          .map((perk) => (
                            <li
                              key={`${perk.level}-${perk.id}`}
                              className={cn(
                                'grid gap-2 px-3 py-3 sm:grid-cols-[90px_minmax(0,1fr)_100px] sm:gap-3',
                                perk.unlocked ? 'bg-profit/[0.03]' : 'opacity-80',
                              )}
                            >
                              <div className="flex items-center gap-1.5 sm:flex-col sm:items-start">
                                <Badge tone={perk.unlocked ? 'lavender-dim' : 'outline'}>L{perk.level}</Badge>
                                <span className="text-[10px] text-text3">Trust L{perk.level}</span>
                              </div>
                              <div className="min-w-0">
                                <p className="font-display text-xs font-semibold text-text">{perk.name}</p>
                                <p className="mt-0.5 text-[11px] leading-relaxed text-text2">{perk.description}</p>
                                <div className="mt-1.5 flex flex-wrap gap-1">
                                  {perk.feature_tags.map((tag) => (
                                    <Badge key={tag} tone="neutral" className="px-1.5 py-0 text-[9px] font-normal">
                                      {humanizeKey(tag)}
                                    </Badge>
                                  ))}
                                  {perk.params.cut_bps != null && (
                                    <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
                                      cut {formatPercentBps(perk.params.cut_bps, { signed: false, decimals: 1 })}
                                    </Badge>
                                  )}
                                </div>
                              </div>
                              <div className="flex items-start sm:justify-end">
                                {perk.unlocked ? (
                                  <Badge tone="profit" className="gap-1">
                                    <CheckCircle2 className="size-3" aria-hidden /> Active
                                  </Badge>
                                ) : (
                                  <Badge tone="outline" className="gap-1">
                                    <Lock className="size-3" aria-hidden /> Locked
                                  </Badge>
                                )}
                              </div>
                            </li>
                          ))}
                      </ul>
                    </div>
                    <div className="flex flex-wrap gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2 text-[10px] text-text3">
                      {contact.trust_thresholds.map((threshold) => (
                        <span key={threshold.level}>
                          L{threshold.level}: <span className="num text-text2">{threshold.xp_required}</span> XP
                        </span>
                      ))}
                      {contact.effective_perks.length > 0 && (
                        <span className="ml-auto text-profit">
                          {pluralize(contact.effective_perks.length, 'effective perk')} active from this contact
                        </span>
                      )}
                    </div>
                  </section>
  )
}
