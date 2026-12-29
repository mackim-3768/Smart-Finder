import { useEffect, useRef, useState } from 'react'
import { FolderPlus, Globe, Plus, RotateCcw, Save, Shield, Sliders, Trash2, X } from 'lucide-react'
import { useI18n } from '../i18n'
import type { AppLanguage, CategoryRule, TidySettings } from '../types'

interface Props {
  open: boolean
  settings: TidySettings | null
  onSave: (updated: TidySettings) => Promise<void>
  onClose: () => void
}

const DEFAULT_WEIGHTS = {
  content: 0.6,
  filename: 0.2,
  path: 0.1,
  filetype: 0.05,
  recency: 0.05,
}

export function SettingsModal({ open, settings, onSave, onClose }: Props) {
  const { lang, setLang, t } = useI18n()
  const [draft, setDraft] = useState<TidySettings | null>(settings)
  const [saving, setSaving] = useState(false)
  const [newFolder, setNewFolder] = useState('')
  const [newDesc, setNewDesc] = useState('')
  const [newKeywords, setNewKeywords] = useState('')
  const initialLangRef = useRef<AppLanguage>(lang)

  useEffect(() => {
    if (open && settings) {
      const cloned: TidySettings = JSON.parse(JSON.stringify(settings))
      cloned.language = cloned.language ?? lang
      setDraft(cloned)
      initialLangRef.current = lang
    }
  }, [open, settings])

  if (!open || !draft) return null

  const currentDraftLang: AppLanguage = draft.language ?? lang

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

  const handleCancel = () => {
    if (initialLangRef.current !== lang) {
      setLang(initialLangRef.current)
    }
    onClose()
  }

  const handleAddCategory = () => {
    const folder = newFolder.trim()
    if (!folder) return
    const rule: CategoryRule = {
      folder,
      description: newDesc.trim() || folder,
      keywords: newKeywords
        .split(',')
        .map((k) => k.trim())
        .filter(Boolean),
      extensions: [],
    }
    setDraft({ ...draft, categories: [...draft.categories, rule] })
    setNewFolder('')
    setNewDesc('')
    setNewKeywords('')
  }

  const handleRemoveCategory = (idx: number) => {
    setDraft({
      ...draft,
      categories: draft.categories.filter((_, i) => i !== idx),
    })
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

  const handleSave = async () => {
    setSaving(true)
    try {
      const toSave: TidySettings = { ...draft, language: currentDraftLang }
      await onSave(toSave)
      setLang(currentDraftLang)
      initialLangRef.current = currentDraftLang
      onClose()
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm p-4">
      <div className="w-full max-w-3xl max-h-[88vh] flex flex-col rounded-2xl border border-black/10 bg-white shadow-2xl overflow-hidden text-[#1d1d1f]">
        <div className="flex items-center justify-between border-b border-[#e5e5ea] bg-[#fbfbfd] px-5 py-3.5">
          <div className="flex items-center gap-2">
            <Sliders className="w-4 h-4 text-[#007aff]" />
            <h3 className="text-[15px] font-semibold text-[#1d1d1f]">
              {t.settingsTitle(draft.profile)}
            </h3>
          </div>
          <button
            type="button"
            onClick={handleCancel}
            className="rounded-lg p-1.5 text-[#86868b] hover:bg-black/5 hover:text-[#1d1d1f]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-6 text-xs">
          {/* Language / 언어 */}
          <section className="space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <h4 className="font-semibold text-[#1d1d1f] flex items-center gap-1.5">
                <Globe className="w-3.5 h-3.5 text-[#007aff]" />
                {t.languageSection}
              </h4>
              <span className="text-[11px] text-[#86868b]">{t.languageHint}</span>
            </div>
            <div className="inline-flex rounded-xl border border-[#e5e5ea] bg-[#f5f5f7] p-1 gap-1">
              <button
                type="button"
                onClick={() => handleLanguagePick('en')}
                className={`rounded-lg px-4 py-1.5 text-xs font-medium transition ${
                  currentDraftLang === 'en'
                    ? 'bg-[#007aff] text-white shadow-sm'
                    : 'text-[#6e6e73] hover:text-[#1d1d1f]'
                }`}
              >
                English (en)
              </button>
              <button
                type="button"
                onClick={() => handleLanguagePick('ko')}
                className={`rounded-lg px-4 py-1.5 text-xs font-medium transition ${
                  currentDraftLang === 'ko'
                    ? 'bg-[#007aff] text-white shadow-sm'
                    : 'text-[#6e6e73] hover:text-[#1d1d1f]'
                }`}
              >
                한국어 (ko)
              </button>
            </div>
          </section>

          {/* Project Classification Folders (Taxonomy) */}
          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <h4 className="font-semibold text-[#1d1d1f] flex items-center gap-1.5">
                <FolderPlus className="w-3.5 h-3.5 text-[#007aff]" />
                {t.taxonomySection(draft.categories.length)}
              </h4>
            </div>

            <div className="rounded-xl border border-[#e5e5ea] bg-[#f5f5f7]/70 p-3 space-y-2 max-h-52 overflow-y-auto">
              {draft.categories.map((cat, idx) => (
                <div
                  key={`${cat.folder}-${idx}`}
                  className="rounded-lg border border-[#e5e5ea] bg-white p-2.5 space-y-1.5"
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
                    className="w-full rounded border border-[#e5e5ea] bg-[#fbfbfd] px-2 py-1 text-[11px] text-[#1d1d1f] focus:border-[#007aff] focus:outline-none"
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
                className="sm:col-span-2 inline-flex items-center justify-center gap-1 rounded-lg bg-[#f5f5f7] border border-[#d1d1d6] px-2.5 py-1.5 text-[#1d1d1f] hover:bg-[#007aff] hover:text-white hover:border-[#007aff] disabled:opacity-40"
              >
                <Plus className="w-3.5 h-3.5" /> {t.add}
              </button>
            </div>
          </section>

          {/* Hybrid Scoring Weights */}
          <section className="space-y-3">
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

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-4">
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

          {/* Local AI Engine Settings */}
          <section className="space-y-3">
            <h4 className="font-semibold text-[#1d1d1f]">{t.localAiSection}</h4>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-4">
              <div>
                <label className="block text-[#6e6e73] mb-1">{t.embeddingBackend}</label>
                <select
                  value={draft.ai.embedding_backend}
                  onChange={(e) =>
                    setDraft({
                      ...draft,
                      ai: {
                        ...draft.ai,
                        embedding_backend: e.target.value as TidySettings['ai']['embedding_backend'],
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
                    setDraft({ ...draft, ai: { ...draft.ai, ollama_base_url: e.target.value } })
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
                      setDraft({ ...draft, ai: { ...draft.ai, embedding_model: e.target.value } })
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

          {/* Safety Policies */}
          <section className="space-y-3">
            <h4 className="font-semibold text-[#1d1d1f] flex items-center gap-1.5">
              <Shield className="w-3.5 h-3.5 text-emerald-600" /> {t.safetySection}
            </h4>
            <div className="space-y-2 rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-4">
              {(
                [
                  ['protect_git_repos', t.safetyGit],
                  ['exclude_sensitive_content', t.safetySensitive],
                  ['protect_sync_folders', t.safetySync],
                  ['dry_run_default', t.safetyDryRun],
                ] as const
              ).map(([key, label]) => (
                <label key={key} className="flex items-center gap-2 text-[#1d1d1f] cursor-pointer">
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
            </div>
          </section>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[#e5e5ea] px-5 py-3 bg-[#fbfbfd]">
          <button
            type="button"
            onClick={handleCancel}
            className="rounded-lg px-4 py-1.5 text-xs font-medium text-[#6e6e73] hover:bg-black/5 hover:text-[#1d1d1f]"
          >
            {t.cancel}
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={handleSave}
            className="inline-flex items-center gap-1.5 rounded-lg bg-[#007aff] px-4 py-1.5 text-xs font-semibold text-white hover:bg-[#0063e1] disabled:opacity-40"
          >
            <Save className="w-3.5 h-3.5" /> {saving ? t.saving : t.saveSettings}
          </button>
        </div>
      </div>
    </div>
  )
}
