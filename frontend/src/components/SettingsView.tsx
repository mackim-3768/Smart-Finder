import { useEffect, useState } from 'react'
import {
  AlertTriangle,
  CheckCircle2,
  FolderPlus,
  FolderSearch,
  GitBranch,
  Globe,
  Loader2,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Shield,
  Sliders,
  Sparkles,
  Trash2,
} from 'lucide-react'
import { api } from '../api'
import { useI18n } from '../i18n'
import type {
  AppLanguage,
  CategoryRule,
  CountAuditResponse,
  RootAuditReport,
  TidySettings,
} from '../types'

type SettingsTab = 'audit' | 'tuning' | 'taxonomy' | 'general'

interface Props {
  profile: 'work' | 'personal'
  settings: TidySettings | null
  onChangeProfile: (p: 'work' | 'personal') => void
  onSave: (updated: TidySettings, resyncAfter: boolean) => Promise<void>
  onAddWatchedFolder: () => void
  onNotify: (msg: string, tone?: 'info' | 'error') => void
}

const DEFAULT_WEIGHTS = {
  content: 0.6,
  filename: 0.2,
  path: 0.1,
  filetype: 0.05,
  recency: 0.05,
}

export function SettingsView({
  profile,
  settings,
  onChangeProfile,
  onSave,
  onAddWatchedFolder,
  onNotify,
}: Props) {
  const { lang, setLang, t } = useI18n()
  const [tab, setTab] = useState<SettingsTab>('audit')
  const [draft, setDraft] = useState<TidySettings | null>(settings)
  const [saving, setSaving] = useState(false)
  const [audit, setAudit] = useState<CountAuditResponse | null>(null)
  const [auditLoading, setAuditLoading] = useState(false)

  const [newFolder, setNewFolder] = useState('')
  const [newKeywords, setNewKeywords] = useState('')

  useEffect(() => {
    if (settings) {
      const cloned: TidySettings = JSON.parse(JSON.stringify(settings))
      cloned.language = cloned.language ?? lang
      cloned.max_indexed_files = cloned.max_indexed_files ?? 10000
      cloned.cluster_granularity = cloned.cluster_granularity ?? 'balanced'
      cloned.min_cluster_size = cloned.min_cluster_size ?? 3
      cloned.group_git_projects = cloned.group_git_projects ?? true
      cloned.evolution_interval_minutes = cloned.evolution_interval_minutes ?? 3
      cloned.watched_source_dirs = cloned.watched_source_dirs ?? []
      setDraft(cloned)
    }
  }, [settings])

  const loadAudit = async () => {
    setAuditLoading(true)
    try {
      const res = await api.auditCounts(profile)
      setAudit(res)
    } catch (e) {
      onNotify(e instanceof Error ? e.message : 'Audit failed', 'error')
    } finally {
      setAuditLoading(false)
    }
  }

  useEffect(() => {
    void loadAudit()
  }, [profile])

  if (!draft) {
    return (
      <div className="h-full flex items-center justify-center text-xs text-[#86868b]">
        {t.loading}
      </div>
    )
  }

  const currentLang: AppLanguage = draft.language ?? lang
  const weightSum =
    draft.weights.content +
    draft.weights.filename +
    draft.weights.path +
    draft.weights.filetype +
    draft.weights.recency

  const handleLanguagePick = (nextLang: AppLanguage) => {
    setDraft({ ...draft, language: nextLang })
    setLang(nextLang)
  }

  const handleRemoveWatchedDir = (pathToRemove: string) => {
    const baseList =
      draft.watched_source_dirs && draft.watched_source_dirs.length > 0
        ? draft.watched_source_dirs
        : (audit?.roots.map((r) => r.path) ?? [])
    const next = baseList.filter((p) => p !== pathToRemove)
    setDraft({ ...draft, watched_source_dirs: next })
  }

  const handleAddCategory = () => {
    const folder = newFolder.trim()
    if (!folder) return
    const rule: CategoryRule = {
      folder,
      description: folder,
      keywords: newKeywords
        .split(',')
        .map((k) => k.trim())
        .filter(Boolean),
      extensions: [],
    }
    setDraft({ ...draft, categories: [...draft.categories, rule] })
    setNewFolder('')
    setNewKeywords('')
  }

  const handleRemoveCategory = (idx: number) => {
    setDraft({ ...draft, categories: draft.categories.filter((_, i) => i !== idx) })
  }

  const handleUpdateCategoryKeywords = (idx: number, raw: string) => {
    const next = [...draft.categories]
    next[idx] = {
      ...next[idx],
      keywords: raw
        .split(',')
        .map((k) => k.trim())
        .filter(Boolean),
    }
    setDraft({ ...draft, categories: next })
  }

  const handleSave = async (resyncAfter: boolean) => {
    setSaving(true)
    try {
      const toSave: TidySettings = { ...draft, language: currentLang }
      await onSave(toSave, resyncAfter)
      setLang(currentLang)
      window.setTimeout(() => void loadAudit(), 1200)
    } finally {
      setSaving(false)
    }
  }

  const handleOpenMacPrivacy = () => {
    const desktopApi = (
      window as unknown as {
        tidyDesktop?: { openMacPrivacySettings?: () => Promise<void> }
      }
    ).tidyDesktop
    if (desktopApi?.openMacPrivacySettings) {
      void desktopApi.openMacPrivacySettings()
    } else {
      onNotify(
        'Open macOS System Settings → Privacy & Security → Files and Folders → Smart Finder',
      )
    }
  }

  const renderStatusBadge = (r: RootAuditReport) => {
    if (r.status === 'ok') {
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 border border-emerald-200 px-2 py-0.5 text-[11px] font-medium text-emerald-700">
          <CheckCircle2 className="w-3 h-3" /> {t.auditStatusOk}
        </span>
      )
    }
    if (r.status === 'permission_blocked') {
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-rose-50 border border-rose-200 px-2 py-0.5 text-[11px] font-medium text-rose-700">
          <AlertTriangle className="w-3 h-3" /> {t.auditStatusBlocked}
        </span>
      )
    }
    if (r.status === 'cap_reached') {
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-sky-50 border border-sky-200 px-2 py-0.5 text-[11px] font-medium text-sky-700">
          {t.auditStatusCap}
        </span>
      )
    }
    if (r.status === 'sync_needed') {
      return (
        <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 border border-amber-200 px-2 py-0.5 text-[11px] font-medium text-amber-700">
          {t.auditStatusSync}
        </span>
      )
    }
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-slate-100 border border-slate-200 px-2 py-0.5 text-[11px] text-[#6e6e73]">
        {t.auditStatusMissing}
      </span>
    )
  }

  const tabs: [SettingsTab, typeof Sliders, string][] = [
    ['audit', FolderSearch, t.tabFoldersAudit],
    ['tuning', Sliders, t.tabTuning],
    ['taxonomy', FolderPlus, t.tabTaxonomy],
    ['general', Globe, t.tabGeneralAi],
  ]

  return (
    <div className="h-full flex flex-col bg-white text-[#1d1d1f] min-h-0">
      {/* 상단 탭 바 (macOS System Settings 스타일) */}
      <div className="shrink-0 border-b border-[#e5e5ea] bg-[#fbfbfd] px-6 pt-4 pb-3 flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-1.5">
          {tabs.map(([id, Icon, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[12px] font-medium transition ${
                tab === id
                  ? 'bg-[#007aff] text-white shadow-sm'
                  : 'text-[#6e6e73] hover:bg-black/[0.05] hover:text-[#1d1d1f]'
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              {label}
              {id === 'audit' && audit && audit.permission_blocked_count > 0 && (
                <span className="ml-1 rounded-full bg-rose-500 text-white text-[10px] px-1.5">
                  !
                </span>
              )}
            </button>
          ))}
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleSave(false)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-black/10 bg-white px-3 py-1.5 text-xs font-medium text-[#1d1d1f] hover:bg-black/[0.04] disabled:opacity-40"
          >
            <Save className="w-3.5 h-3.5" /> {saving ? t.saving : t.saveSettings}
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={() => void handleSave(true)}
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#007aff] px-3.5 py-1.5 text-xs font-semibold text-white hover:bg-[#0063e1] disabled:opacity-40"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${saving ? 'animate-spin' : ''}`} /> {t.saveAndResync}
          </button>
        </div>
      </div>

      {/* 본문 영역 */}
      <div className="flex-1 overflow-y-auto p-6">
        <div className="max-w-4xl mx-auto space-y-6 text-xs">
          {/* ========== TAB 1: 감시 폴더 · 실제 파일 수 대조 ========== */}
          {tab === 'audit' && (
            <>
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h2 className="text-[16px] font-semibold text-[#1d1d1f]">{t.tabFoldersAudit}</h2>
                  <p className="text-[12px] text-[#6e6e73] mt-0.5">{t.auditSubtitle}</p>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={onAddWatchedFolder}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-black/10 bg-[#f5f5f7] px-3 py-1.5 text-xs font-medium text-[#1d1d1f] hover:bg-black/5"
                  >
                    <FolderPlus className="w-3.5 h-3.5 text-[#007aff]" /> {t.addFolderBtn}
                  </button>
                  <button
                    type="button"
                    disabled={auditLoading}
                    onClick={() => void loadAudit()}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-black/10 bg-white px-3 py-1.5 text-xs font-medium text-[#1d1d1f] hover:bg-black/5 disabled:opacity-40"
                  >
                    {auditLoading ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin text-[#007aff]" />
                    ) : (
                      <RefreshCw className="w-3.5 h-3.5 text-[#007aff]" />
                    )}
                    {t.auditRefreshBtn}
                  </button>
                </div>
              </div>

              {audit && audit.permission_blocked_count > 0 && (
                <div className="rounded-xl border border-rose-200 bg-rose-50/90 p-4 flex flex-wrap items-center justify-between gap-3">
                  <div className="flex items-start gap-2.5 min-w-0 flex-1">
                    <AlertTriangle className="w-4 h-4 text-rose-600 shrink-0 mt-0.5" />
                    <p className="text-[12px] text-rose-800 leading-relaxed">
                      {t.auditPermissionBanner}
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={handleOpenMacPrivacy}
                    className="shrink-0 rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-rose-700"
                  >
                    {t.openMacPrivacyBtn}
                  </button>
                </div>
              )}

              {/* 요약 지표 4카드 */}
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
                <div className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-3.5">
                  <div className="text-[11px] text-[#86868b]">{t.auditTotalDb}</div>
                  <div className="text-xl font-semibold text-[#1d1d1f] mt-1">
                    {audit ? audit.total_db_files.toLocaleString() : '—'}
                  </div>
                </div>
                <div className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-3.5">
                  <div className="text-[11px] text-[#86868b]">{t.auditTotalTree}</div>
                  <div className="text-xl font-semibold text-[#007aff] mt-1">
                    {audit ? audit.total_virtual_tree_files.toLocaleString() : '—'}
                  </div>
                </div>
                <div className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-3.5">
                  <div className="text-[11px] text-[#86868b]">{t.auditCapLabel}</div>
                  <div className="text-xl font-semibold text-[#1d1d1f] mt-1">
                    {(draft.max_indexed_files ?? 10000).toLocaleString()}
                  </div>
                </div>
                <div className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-3.5">
                  <div className="text-[11px] text-[#86868b]">{t.auditBlockedLabel}</div>
                  <div
                    className={`text-xl font-semibold mt-1 ${
                      audit && audit.permission_blocked_count > 0
                        ? 'text-rose-600'
                        : 'text-emerald-600'
                    }`}
                  >
                    {audit ? audit.permission_blocked_count : '—'}
                  </div>
                </div>
              </div>

              {/* 루트별 실제 디스크 vs Smart Finder 대조표 */}
              <div className="rounded-xl border border-[#e5e5ea] overflow-x-auto bg-white">
                {auditLoading && !audit ? (
                  <div className="p-8 text-center text-xs text-[#86868b] flex items-center justify-center gap-2">
                    <Loader2 className="w-4 h-4 animate-spin text-[#007aff]" /> {t.auditChecking}
                  </div>
                ) : (
                  <table className="w-full text-left border-collapse text-[12px]">
                    <thead className="bg-[#f5f5f7] border-b border-[#e5e5ea] text-[11px] text-[#6e6e73] whitespace-nowrap">
                      <tr>
                        <th className="py-2.5 pl-4 pr-3 font-semibold">{t.auditColRoot}</th>
                        <th className="py-2.5 px-3 font-semibold text-right">
                          {t.auditColDiskTop}
                        </th>
                        <th className="py-2.5 px-3 font-semibold text-right">
                          {t.auditColDiskIndexable}
                        </th>
                        <th className="py-2.5 px-3 font-semibold text-right">
                          {t.auditColIndexed}
                        </th>
                        <th className="py-2.5 px-3 font-semibold text-right">{t.auditColGit}</th>
                        <th className="py-2.5 px-3 font-semibold">{t.auditColStatus}</th>
                        <th className="py-2.5 pr-4 pl-2"></th>
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-[#f0f0f3]">
                      {audit?.roots.map((r) => {
                        const exclEntries = Object.entries(r.excluded_breakdown || {})
                        return (
                          <tr key={r.path} className="hover:bg-[#fbfbfd]">
                            <td className="py-2.5 pl-4 pr-3">
                              <div className="font-semibold text-[#1d1d1f]">{r.name}</div>
                              <div className="text-[10px] font-mono text-[#86868b] truncate max-w-xs">
                                {r.path}
                              </div>
                              {exclEntries.length > 0 && (
                                <div className="mt-1 flex flex-wrap gap-1">
                                  {exclEntries.map(([k, v]) => (
                                    <span
                                      key={k}
                                      className="rounded bg-[#f5f5f7] px-1.5 py-0.5 text-[10px] text-[#6e6e73]"
                                    >
                                      {k}: {v}
                                    </span>
                                  ))}
                                </div>
                              )}
                            </td>
                            <td className="py-2.5 px-3 text-right font-mono text-[#1d1d1f]">
                              {r.status === 'permission_blocked' ? '—' : r.disk_top_items.toLocaleString()}
                            </td>
                            <td className="py-2.5 px-3 text-right font-mono text-[#1d1d1f]">
                              {r.status === 'permission_blocked'
                                ? '—'
                                : `${r.disk_indexable_files.toLocaleString()}${r.truncated ? '+' : ''}`}
                            </td>
                            <td className="py-2.5 px-3 text-right font-mono">
                              <span className="font-semibold text-[#007aff]">
                                {r.indexed_in_db.toLocaleString()}
                              </span>
                              <span className="text-[#86868b]">
                                {' '}
                                / {r.in_virtual_tree.toLocaleString()}
                              </span>
                            </td>
                            <td className="py-2.5 px-3 text-right font-mono text-[#6e6e73]">
                              {r.status === 'permission_blocked' ? '—' : r.disk_git_projects}
                            </td>
                            <td className="py-2.5 px-3 whitespace-nowrap">{renderStatusBadge(r)}</td>
                            <td className="py-2.5 pr-4 pl-2 text-right">
                              <button
                                type="button"
                                onClick={() => handleRemoveWatchedDir(r.path)}
                                title={t.removeRootTitle}
                                className="rounded p-1 text-[#86868b] hover:bg-rose-50 hover:text-rose-600"
                              >
                                <Trash2 className="w-3.5 h-3.5" />
                              </button>
                            </td>
                          </tr>
                        )
                      })}
                    </tbody>
                  </table>
                )}
              </div>
            </>
          )}

          {/* ========== TAB 2: AI · 군집 · 인덱싱 튜닝 ========== */}
          {tab === 'tuning' && (
            <>
              <section className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-5 space-y-5">
                <h3 className="text-[14px] font-semibold text-[#1d1d1f] flex items-center gap-1.5">
                  <Sparkles className="w-4 h-4 text-[#007aff]" /> {t.tabTuning}
                </h3>

                {/* Max Indexed Files Cap */}
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between">
                    <span className="font-medium text-[#1d1d1f]">{t.tuningMaxFiles}</span>
                    <span className="font-mono font-semibold text-[#007aff]">
                      {(draft.max_indexed_files ?? 10000).toLocaleString()}
                    </span>
                  </div>
                  <input
                    type="range"
                    min={500}
                    max={20000}
                    step={500}
                    value={draft.max_indexed_files ?? 10000}
                    onChange={(e) =>
                      setDraft({ ...draft, max_indexed_files: Number(e.target.value) })
                    }
                    className="w-full accent-[#007aff]"
                  />
                  <p className="text-[11px] text-[#86868b]">{t.tuningMaxFilesHint}</p>
                </div>

                {/* Auto-Classification Threshold */}
                <div className="space-y-1.5 border-t border-[#e5e5ea] pt-4">
                  <div className="flex items-center justify-between">
                    <span className="font-medium text-[#1d1d1f]">{t.tuningAutoThreshold}</span>
                    <span className="font-mono font-semibold text-[#007aff]">
                      {Math.round(draft.auto_threshold)}
                    </span>
                  </div>
                  <input
                    type="range"
                    min={50}
                    max={95}
                    step={1}
                    value={Math.round(draft.auto_threshold)}
                    onChange={(e) =>
                      setDraft({ ...draft, auto_threshold: Number(e.target.value) })
                    }
                    className="w-full accent-[#007aff]"
                  />
                  <p className="text-[11px] text-[#86868b]">{t.tuningAutoThresholdHint}</p>
                </div>

                {/* Auto-Cluster Granularity + Min Cluster Size */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 border-t border-[#e5e5ea] pt-4">
                  <div className="space-y-1.5">
                    <label className="block font-medium text-[#1d1d1f]">
                      {t.tuningGranularity}
                    </label>
                    <select
                      value={draft.cluster_granularity ?? 'balanced'}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          cluster_granularity: e.target.value as TidySettings['cluster_granularity'],
                        })
                      }
                      className="w-full rounded-lg border border-[#d1d1d6] bg-white px-2.5 py-1.5 text-[#1d1d1f]"
                    >
                      <option value="compact">{t.tuningCompact}</option>
                      <option value="balanced">{t.tuningBalanced}</option>
                      <option value="detailed">{t.tuningDetailed}</option>
                    </select>
                  </div>

                  <div className="space-y-1.5">
                    <div className="flex items-center justify-between">
                      <label className="font-medium text-[#1d1d1f]">{t.tuningMinCluster}</label>
                      <span className="font-mono font-semibold text-[#007aff]">
                        {draft.min_cluster_size ?? 3}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={2}
                      max={15}
                      value={draft.min_cluster_size ?? 3}
                      onChange={(e) =>
                        setDraft({ ...draft, min_cluster_size: Number(e.target.value) })
                      }
                      className="w-full accent-[#007aff]"
                    />
                    <p className="text-[11px] text-[#86868b]">{t.tuningMinClusterHint}</p>
                  </div>
                </div>

                {/* Large file threshold + Evolution interval */}
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 border-t border-[#e5e5ea] pt-4">
                  <div className="space-y-1.5">
                    <div className="flex items-center justify-between">
                      <label className="font-medium text-[#1d1d1f]">{t.tuningLargeMb}</label>
                      <span className="font-mono font-semibold text-[#007aff]">
                        {draft.safety.max_file_size_mb} MB
                      </span>
                    </div>
                    <input
                      type="range"
                      min={50}
                      max={1000}
                      step={50}
                      value={draft.safety.max_file_size_mb}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          safety: { ...draft.safety, max_file_size_mb: Number(e.target.value) },
                        })
                      }
                      className="w-full accent-[#007aff]"
                    />
                  </div>

                  <div className="space-y-1.5">
                    <label className="block font-medium text-[#1d1d1f]">
                      {t.tuningEvoInterval}
                    </label>
                    <select
                      value={draft.evolution_interval_minutes ?? 3}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          evolution_interval_minutes: Number(e.target.value),
                        })
                      }
                      className="w-full rounded-lg border border-[#d1d1d6] bg-white px-2.5 py-1.5 text-[#1d1d1f]"
                    >
                      <option value={0}>{t.tuningEvoManual}</option>
                      <option value={3}>{t.tuningEvoMins(3)}</option>
                      <option value={10}>{t.tuningEvoMins(10)}</option>
                      <option value={30}>{t.tuningEvoMins(30)}</option>
                      <option value={60}>{t.tuningEvoMins(60)}</option>
                    </select>
                  </div>
                </div>

                {/* Git Project Grouping */}
                <label className="flex items-center gap-2.5 border-t border-[#e5e5ea] pt-4 text-[#1d1d1f] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={draft.group_git_projects ?? true}
                    onChange={(e) =>
                      setDraft({ ...draft, group_git_projects: e.target.checked })
                    }
                    className="rounded border-[#d1d1d6] accent-[#007aff]"
                  />
                  <GitBranch className="w-3.5 h-3.5 text-[#007aff] shrink-0" />
                  <span>{t.tuningGroupGit}</span>
                </label>
              </section>

              {/* Hybrid Scoring Weights */}
              <section className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-5 space-y-3">
                <div className="flex items-center justify-between">
                  <h4 className="font-semibold text-[#1d1d1f]">
                    {t.weightsSection(Math.round(weightSum * 100))}
                  </h4>
                  <button
                    type="button"
                    onClick={() => setDraft({ ...draft, weights: { ...DEFAULT_WEIGHTS } })}
                    className="inline-flex items-center gap-1 text-[11px] text-[#007aff] hover:underline"
                  >
                    <RotateCcw className="w-3 h-3" /> {t.resetDefaults}
                  </button>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                  {(
                    [
                      ['content', t.weightContent],
                      ['filename', t.weightFilename],
                      ['path', t.weightPath],
                      ['filetype', t.weightFiletype],
                      ['recency', t.weightRecency],
                    ] as const
                  ).map(([key, label]) => (
                    <div key={key}>
                      <div className="flex justify-between mb-1">
                        <span className="text-[#6e6e73]">{label}</span>
                        <span className="font-mono text-[#007aff] font-medium">
                          {Math.round(draft.weights[key] * 100)}%
                        </span>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={100}
                        value={Math.round(draft.weights[key] * 100)}
                        onChange={(e) =>
                          setDraft({
                            ...draft,
                            weights: { ...draft.weights, [key]: Number(e.target.value) / 100 },
                          })
                        }
                        className="w-full accent-[#007aff]"
                      />
                    </div>
                  ))}
                </div>
              </section>
            </>
          )}

          {/* ========== TAB 3: 프로젝트 폴더 규칙 (Taxonomy) ========== */}
          {tab === 'taxonomy' && (
            <section className="space-y-4">
              <div className="flex items-center justify-between">
                <h3 className="text-[15px] font-semibold text-[#1d1d1f] flex items-center gap-1.5">
                  <FolderPlus className="w-4 h-4 text-[#007aff]" />
                  {t.taxonomySection(draft.categories.length)}
                </h3>
              </div>

              <div className="rounded-xl border border-[#e5e5ea] bg-[#f5f5f7]/60 p-3 space-y-2">
                {draft.categories.map((cat, idx) => (
                  <div
                    key={`${cat.folder}-${idx}`}
                    className="rounded-lg border border-[#e5e5ea] bg-white p-3 space-y-1.5"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-semibold text-[#007aff] truncate">{cat.folder}</span>
                      <button
                        type="button"
                        onClick={() => handleRemoveCategory(idx)}
                        title={t.deleteCategoryTitle}
                        className="text-[#86868b] hover:text-rose-500 p-0.5"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                    <input
                      defaultValue={cat.keywords.join(', ')}
                      onBlur={(e) => handleUpdateCategoryKeywords(idx, e.target.value)}
                      placeholder={t.keywordsPlaceholder}
                      className="w-full rounded border border-[#e5e5ea] bg-[#fbfbfd] px-2.5 py-1.5 text-[11px] text-[#1d1d1f] focus:border-[#007aff] focus:outline-none"
                    />
                  </div>
                ))}
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
                <input
                  value={newFolder}
                  onChange={(e) => setNewFolder(e.target.value)}
                  placeholder={t.newFolderPlaceholder}
                  className="sm:col-span-5 rounded-lg border border-[#d1d1d6] bg-white px-2.5 py-1.5 text-[#1d1d1f] focus:border-[#007aff] focus:outline-none"
                />
                <input
                  value={newKeywords}
                  onChange={(e) => setNewKeywords(e.target.value)}
                  placeholder={t.newKeywordsPlaceholder}
                  className="sm:col-span-5 rounded-lg border border-[#d1d1d6] bg-white px-2.5 py-1.5 text-[#1d1d1f] focus:border-[#007aff] focus:outline-none"
                />
                <button
                  type="button"
                  disabled={!newFolder.trim()}
                  onClick={handleAddCategory}
                  className="sm:col-span-2 inline-flex items-center justify-center gap-1 rounded-lg bg-[#007aff] px-2.5 py-1.5 text-white font-medium hover:bg-[#0063e1] disabled:opacity-40"
                >
                  <Plus className="w-3.5 h-3.5" /> {t.add}
                </button>
              </div>
            </section>
          )}

          {/* ========== TAB 4: 일반 · 언어 · AI 모델 · 보안 ========== */}
          {tab === 'general' && (
            <>
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                {/* Language */}
                <section className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-4 space-y-2.5">
                  <h4 className="font-semibold text-[#1d1d1f] flex items-center gap-1.5">
                    <Globe className="w-3.5 h-3.5 text-[#007aff]" /> {t.languageSection}
                  </h4>
                  <p className="text-[11px] text-[#86868b]">{t.languageHint}</p>
                  <div className="inline-flex rounded-xl border border-[#e5e5ea] bg-white p-1 gap-1">
                    <button
                      type="button"
                      onClick={() => handleLanguagePick('en')}
                      className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition ${
                        currentLang === 'en'
                          ? 'bg-[#007aff] text-white shadow-sm'
                          : 'text-[#6e6e73] hover:text-[#1d1d1f]'
                      }`}
                    >
                      English (en)
                    </button>
                    <button
                      type="button"
                      onClick={() => handleLanguagePick('ko')}
                      className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition ${
                        currentLang === 'ko'
                          ? 'bg-[#007aff] text-white shadow-sm'
                          : 'text-[#6e6e73] hover:text-[#1d1d1f]'
                      }`}
                    >
                      한국어 (ko)
                    </button>
                  </div>
                </section>

                {/* Active Profile */}
                <section className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-4 space-y-2.5">
                  <h4 className="font-semibold text-[#1d1d1f]">{t.profileSection}</h4>
                  <div className="inline-flex rounded-xl border border-[#e5e5ea] bg-white p-1 gap-1">
                    <button
                      type="button"
                      onClick={() => onChangeProfile('work')}
                      className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition ${
                        profile === 'work'
                          ? 'bg-[#007aff] text-white shadow-sm'
                          : 'text-[#6e6e73] hover:text-[#1d1d1f]'
                      }`}
                    >
                      {t.profileWork}
                    </button>
                    <button
                      type="button"
                      onClick={() => onChangeProfile('personal')}
                      className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition ${
                        profile === 'personal'
                          ? 'bg-[#007aff] text-white shadow-sm'
                          : 'text-[#6e6e73] hover:text-[#1d1d1f]'
                      }`}
                    >
                      {t.profilePersonal}
                    </button>
                  </div>
                </section>
              </div>

              {/* Local AI Engine */}
              <section className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-4 space-y-3">
                <h4 className="font-semibold text-[#1d1d1f]">{t.localAiSection}</h4>
                <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <label className="block text-[#6e6e73] mb-1">{t.embeddingBackend}</label>
                    <select
                      value={draft.ai.embedding_backend}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          ai: {
                            ...draft.ai,
                            embedding_backend: e.target
                              .value as TidySettings['ai']['embedding_backend'],
                          },
                        })
                      }
                      className="w-full rounded-lg border border-[#d1d1d6] bg-white px-2.5 py-1.5 text-[#1d1d1f]"
                    >
                      <option value="auto">{t.embeddingOptAuto}</option>
                      <option value="builtin">{t.embeddingOptBuiltin}</option>
                      <option value="ollama">{t.embeddingOptOllama}</option>
                      <option value="sentence_transformers">{t.embeddingOptSt}</option>
                    </select>
                  </div>
                  <div>
                    <label className="block text-[#6e6e73] mb-1">{t.llmBackend}</label>
                    <select
                      value={draft.ai.llm_backend}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          ai: {
                            ...draft.ai,
                            llm_backend: e.target.value as TidySettings['ai']['llm_backend'],
                          },
                        })
                      }
                      className="w-full rounded-lg border border-[#d1d1d6] bg-white px-2.5 py-1.5 text-[#1d1d1f]"
                    >
                      <option value="auto">{t.llmOptAuto}</option>
                      <option value="builtin">{t.llmOptBuiltin}</option>
                      <option value="ollama">{t.llmOptOllama}</option>
                    </select>
                  </div>
                  <div>
                    <label className="block text-[#6e6e73] mb-1">{t.ollamaUrlLabel}</label>
                    <input
                      value={draft.ai.ollama_base_url}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          ai: { ...draft.ai, ollama_base_url: e.target.value },
                        })
                      }
                      className="w-full rounded-lg border border-[#d1d1d6] bg-white px-2.5 py-1.5 font-mono text-[#1d1d1f]"
                    />
                  </div>
                  <div>
                    <label className="block text-[#6e6e73] mb-1">{t.modelNamesLabel}</label>
                    <div className="flex gap-1.5">
                      <input
                        value={draft.ai.embedding_model}
                        onChange={(e) =>
                          setDraft({
                            ...draft,
                            ai: { ...draft.ai, embedding_model: e.target.value },
                          })
                        }
                        placeholder="bge-m3"
                        className="w-1/2 rounded-lg border border-[#d1d1d6] bg-white px-2 py-1.5 font-mono text-[#1d1d1f]"
                      />
                      <input
                        value={draft.ai.llm_model}
                        onChange={(e) =>
                          setDraft({ ...draft, ai: { ...draft.ai, llm_model: e.target.value } })
                        }
                        placeholder="qwen3:4b"
                        className="w-1/2 rounded-lg border border-[#d1d1d6] bg-white px-2 py-1.5 font-mono text-[#1d1d1f]"
                      />
                    </div>
                  </div>
                  <label className="sm:col-span-2 flex items-center gap-2 text-[#1d1d1f] cursor-pointer pt-1">
                    <input
                      type="checkbox"
                      checked={draft.enable_filename_standardization}
                      onChange={(e) =>
                        setDraft({ ...draft, enable_filename_standardization: e.target.checked })
                      }
                      className="rounded border-[#d1d1d6] accent-[#007aff]"
                    />
                    {t.filenameStdLabel}
                  </label>
                </div>
              </section>

              {/* Safety Guardrails */}
              <section className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-4 space-y-2.5">
                <h4 className="font-semibold text-[#1d1d1f] flex items-center gap-1.5">
                  <Shield className="w-3.5 h-3.5 text-emerald-600" /> {t.safetySection}
                </h4>
                {(
                  [
                    ['protect_git_repos', t.safetyGit],
                    ['exclude_sensitive_content', t.safetySensitive],
                    ['protect_sync_folders', t.safetySync],
                    ['dry_run_default', t.safetyDryRun],
                  ] as const
                ).map(([key, label]) => (
                  <label
                    key={key}
                    className="flex items-center gap-2 text-[#1d1d1f] cursor-pointer"
                  >
                    <input
                      type="checkbox"
                      checked={draft.safety[key]}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          safety: { ...draft.safety, [key]: e.target.checked },
                        })
                      }
                      className="rounded border-[#d1d1d6] accent-emerald-600"
                    />
                    {label}
                  </label>
                ))}
                <div className="pt-1 text-[11px] text-emerald-700">{t.safetyFooter}</div>
              </section>
            </>
          )}
        </div>
      </div>
    </div>
  )
}
