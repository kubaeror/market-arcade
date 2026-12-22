import { Link } from 'react-router-dom'
import { ScrollText } from 'lucide-react'

import type { ContactDetail, QuestView } from '../../api/types'
import { formatUsd } from '../../lib/format'
import { questStatusMeta } from '../../lib/quests'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/buttonClasses'

export function ContactQuestlineTab({
  contact,
  quests,
  onClose,
}: {
  contact: ContactDetail
  quests: QuestView[]
  onClose: () => void
}) {
  return (
                  <section className="space-y-2">
                    <p className="flex items-center gap-1.5 text-[11px] text-text3">
                      <ScrollText className="size-3.5" aria-hidden />
                      Contact questline missions currently in your pool. Unlock trust milestones and journal entries by
                      completing them.
                    </p>
                    {quests.length === 0 ? (
                      <div className="rounded-xl border border-dashed border-line-strong px-4 py-8 text-center text-xs text-text3">
                        {contact.unlocked
                          ? 'No questline missions are in your current pool yet — advance The Vault Files or check back after the next world tick.'
                          : `${contact.name} joins your network through the campaign or alternative milestones. Their questline appears once unlocked.`}
                      </div>
                    ) : (
                      <ul className="space-y-2">
                        {quests.map((quest) => {
                          const status = questStatusMeta(quest.status)
                          const objective = quest.objectives[0]
                          return (
                            <li key={quest.id} className="rounded-xl border border-line bg-bg/40 p-3">
                              <div className="flex flex-wrap items-start justify-between gap-2">
                                <div>
                                  <div className="flex flex-wrap items-center gap-1.5">
                                    <p className="font-display text-xs font-semibold text-text">{quest.title}</p>
                                    <Badge tone="outline">
                                      {quest.milestone === 0 || quest.milestone == null
                                        ? 'Intro'
                                        : `Milestone ${quest.milestone}`}
                                    </Badge>
                                    <Badge tone={status.tone}>{status.label}</Badge>
                                  </div>
                                  <p className="mt-1 max-w-2xl text-[11px] leading-relaxed text-text2">
                                    {quest.description}
                                  </p>
                                  {objective && (
                                    <p className="mt-1 text-[10px] text-text3">
                                      {objective.description ?? objective.kind}:{' '}
                                      <span className="num text-text2">
                                        {objective.current_count}/{objective.target_count}
                                        {objective.target_value_cents
                                          ? ` · ${formatUsd(objective.current_value_cents)} / ${formatUsd(objective.target_value_cents)}`
                                          : ''}
                                      </span>
                                    </p>
                                  )}
                                </div>
                                <Link
                                  to="/quests?tab=contacts"
                                  onClick={onClose}
                                  className={buttonClasses('secondary', 'xs')}
                                >
                                  Open quests
                                </Link>
                              </div>
                            </li>
                          )
                        })}
                      </ul>
                    )}
                  </section>
  )
}
