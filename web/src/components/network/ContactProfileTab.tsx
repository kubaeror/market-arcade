import { Link } from 'react-router-dom'
import { ArrowUpRight, Award, CheckCircle2, Lock, Route, Shield } from 'lucide-react'

import type { ContactDetail, PathView } from '../../api/types'
import { humanizeKey } from '../../lib/format'
import { consignmentEligible, contactServiceActions } from '../../lib/network'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { InlineError } from '../ui/States'

export function ContactProfileTab({
  contact,
  patronPath,
  pathsUnlocked,
  activePath,
  actionError,
  pathConfirmOpen,
  onDeclarePath,
  onClose,
}: {
  contact: ContactDetail
  patronPath: PathView | null
  pathsUnlocked: boolean
  activePath: string | null
  actionError: unknown
  pathConfirmOpen: boolean
  onDeclarePath: (path: PathView) => void
  onClose: () => void
}) {
  const nextPathLockChapter = 8
  return (
                  <div className="space-y-4">
                    <section className="rounded-xl border border-line bg-bg/40 p-4">
                      <h3 className="micro-label text-text3">Biography</h3>
                      <p className="mt-1.5 text-xs leading-relaxed text-text2">
                        {contact.bio || 'No biography on file.'}
                      </p>
                    </section>

                    <section className="space-y-2">
                      <h3 className="micro-label flex items-center gap-1.5 text-text3">
                        <Shield className="size-3.5" aria-hidden /> Service actions
                      </h3>
                      <div className="grid gap-2 sm:grid-cols-2">
                        {contactServiceActions(contact).map((action) => (
                          <Link
                            key={action.label}
                            to={action.to}
                            onClick={onClose}
                            className="group flex items-start justify-between gap-2 rounded-xl border border-line bg-bg/40 p-3 transition-colors hover:border-lavender-dim/35 hover:bg-lavender-dim/5"
                          >
                            <div>
                              <p className="font-display text-xs font-semibold text-text">{action.label}</p>
                              <p className="mt-0.5 text-[10px] leading-relaxed text-text3">{action.description}</p>
                            </div>
                            <ArrowUpRight className="size-4 shrink-0 text-text3 group-hover:text-lavender-dim" aria-hidden />
                          </Link>
                        ))}
                        {(contact.id === 'iris_chen' || contact.id === 'mira_okafor') && (
                          <div className="flex items-start justify-between gap-2 rounded-xl border border-line bg-bg/40 p-3">
                            <div>
                              <p className="font-display text-xs font-semibold text-text">Consignment</p>
                              <p className="mt-0.5 text-[10px] leading-relaxed text-text3">
                                {contact.id === 'iris_chen'
                                  ? 'Consign Collector Auctions at Iris Chen Trust L3 (Collector Circle).'
                                  : 'Consign Collector Auctions at Mira Okafor Trust L4 (Showcase Brokerage).'}
                              </p>
                            </div>
                            {consignmentEligible(contact) ? (
                              <Link
                                to="/exchange?tab=lots&lot=auctions"
                                onClick={onClose}
                                className={buttonClasses('secondary', 'xs')}
                              >
                                Open auctions
                              </Link>
                            ) : (
                              <Badge tone="warn" className="shrink-0 gap-1">
                                <Lock className="size-2.5" aria-hidden /> Locked
                              </Badge>
                            )}
                          </div>
                        )}
                      </div>
                    </section>

                    {patronPath && (
                      <section className="rounded-xl border border-lavender/25 bg-lavender/5 p-4">
                        <div className="flex flex-wrap items-start justify-between gap-3">
                          <div className="min-w-0">
                            <p className="micro-label flex items-center gap-1.5 text-lavender/80">
                              <Route className="size-3.5" aria-hidden /> Path patron
                            </p>
                            <h3 className="mt-1 font-display text-sm font-semibold text-text">{patronPath.name}</h3>
                            <p className="mt-1 max-w-xl text-[11px] leading-relaxed text-text2">
                              {patronPath.fantasy} Capstone: {patronPath.capstone_quest} · Reward title{' '}
                              {humanizeKey(patronPath.title_reward)}.
                            </p>
                          </div>
                          <div className="shrink-0">
                            {patronPath.active ? (
                              <Badge tone="profit" className="gap-1">
                                <CheckCircle2 className="size-3" aria-hidden /> Your declared path
                              </Badge>
                            ) : pathsUnlocked ? (
                              <Button
                                variant="primary"
                                size="sm"
                                leftIcon={<Award className="size-3.5" />}
                                onClick={() => {
                                  onDeclarePath(patronPath)
                                }}
                              >
                                {activePath ? 'Change path' : 'Declare path'}
                              </Button>
                            ) : (
                              <Button
                                variant="secondary"
                                size="sm"
                                disabled
                                leftIcon={<Lock className="size-3.5" />}
                                title={`Paths unlock at campaign chapter ${nextPathLockChapter}`}
                              >
                                Unlocks at chapter {nextPathLockChapter}
                              </Button>
                            )}
                          </div>
                        </div>
                        {!pathsUnlocked && (
                          <p className="mt-2 text-[10px] text-text3">
                            Reach campaign chapter {nextPathLockChapter} in The Vault Files to declare a path. Declaring is
                            free, and switching later preserves all trust, quests, flags and journal history.
                          </p>
                        )}
                        {actionError != null && !pathConfirmOpen && (
                          <div className="mt-2">
                            <InlineError error={actionError} />
                          </div>
                        )}
                      </section>
                    )}
                  </div>
  )
}
