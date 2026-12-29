import { useEffect, useState } from 'react'
import { FolderPlus, Plus, RotateCcw, Save, Shield, Sliders, Trash2, X } from 'lucide-react'
import type { CategoryRule, TidySettings } from '../types'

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
  const [draft, setDraft] = useState<TidySettings | null>(settings)
  const [saving, setSaving] = useState(false)
  const [newFolder, setNewFolder] = useState('')
  const [newDesc, setNewDesc] = useState('')
  const [newKeywords, setNewKeywords] = useState('')

  useEffect(() => {
    if (open && settings) {
      setDraft(JSON.parse(JSON.stringify(settings)))
    }
  }, [open, settings])

  if (!open || !draft) return null

  const weightSum =
    draft.weights.content +
    draft.weights.filename +
    draft.weights.path +
    draft.weights.filetype +
    draft.weights.recency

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
      await onSave(draft)
      onClose()
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm p-4">
      <div className="w-full max-w-3xl max-h-[88vh] flex flex-col rounded-2xl border border-slate-800 bg-slate-900 shadow-2xl overflow-hidden">
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-4">
          <div className="flex items-center gap-2">
            <Sliders className="w-4 h-4 text-indigo-400" />
            <h3 className="text-base font-semibold text-white">
              Smart Finder 설정 (프로필: {draft.profile})
            </h3>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white"
          >
            <X className="w-5 h-5" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-6 text-xs">
          {/* 내 프로젝트 폴더 (Taxonomy) 편집기 */}
          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <h4 className="font-semibold text-slate-200 flex items-center gap-1.5">
                <FolderPlus className="w-3.5 h-3.5 text-indigo-400" />
                내 프로젝트 분류 폴더 (Taxonomy · {draft.categories.length}개)
              </h4>
            </div>

            <div className="rounded-xl border border-slate-800 bg-slate-950/60 p-3 space-y-2 max-h-56 overflow-y-auto">
              {draft.categories.map((cat, idx) => (
                <div
                  key={`${cat.folder}-${idx}`}
                  className="rounded-lg border border-slate-800/80 bg-slate-900/80 p-2.5 space-y-1.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold text-indigo-300 truncate">{cat.folder}</span>
                    <button
                      onClick={() => handleRemoveCategory(idx)}
                      title="카테고리 삭제"
                      className="text-slate-500 hover:text-rose-400 p-0.5"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                  <input
                    defaultValue={cat.keywords.join(', ')}
                    onBlur={(e) => handleUpdateCategoryKeywords(idx, e.target.value)}
                    placeholder="키워드 (쉼표 구분)"
                    className="w-full rounded border border-slate-800 bg-slate-950 px-2 py-1 text-[11px] text-slate-300 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
              ))}
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-12 gap-2">
              <input
                value={newFolder}
                onChange={(e) => setNewFolder(e.target.value)}
                placeholder="새 폴더 경로 (예: 01. ThunderSoft/Samsung/NewProj)"
                className="sm:col-span-5 rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-slate-100 focus:border-indigo-500 focus:outline-none"
              />
              <input
                value={newKeywords}
                onChange={(e) => setNewKeywords(e.target.value)}
                placeholder="키워드 (쉼표 구분: exynos, npu, 보고서)"
                className="sm:col-span-5 rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-slate-100 focus:border-indigo-500 focus:outline-none"
              />
              <button
                type="button"
                disabled={!newFolder.trim()}
                onClick={handleAddCategory}
                className="sm:col-span-2 inline-flex items-center justify-center gap-1 rounded-lg bg-slate-800 border border-slate-700 px-2.5 py-1.5 text-slate-200 hover:bg-indigo-600 hover:border-indigo-500 disabled:opacity-40"
              >
                <Plus className="w-3.5 h-3.5" /> 추가
              </button>
            </div>
          </section>

          {/* Hybrid Scoring 가중치 */}
          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <h4 className="font-semibold text-slate-200">
                Hybrid Scoring 분류 가중치 (정규화 합계: {Math.round(weightSum * 100)}%)
              </h4>
              <button
                onClick={() => setDraft({ ...draft, weights: { ...DEFAULT_WEIGHTS } })}
                className="inline-flex items-center gap-1 text-[11px] text-indigo-400 hover:text-indigo-300"
              >
                <RotateCcw className="w-3 h-3" /> 기본값 초기화
              </button>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4">
              {(
                [
                  ['content', '본문 의미 유사도'],
                  ['filename', '파일명 유사도'],
                  ['path', '기존 경로 연관성'],
                  ['filetype', '파일 형식'],
                  ['recency', '시간 연관성'],
                ] as const
              ).map(([key, label]) => (
                <div key={key}>
                  <div className="flex justify-between mb-1">
                    <span className="text-slate-400">{label}</span>
                    <span className="font-mono text-indigo-300">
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
                    className="w-full accent-indigo-500"
                  />
                </div>
              ))}
            </div>
          </section>

          {/* Local AI 엔진 설정 */}
          <section className="space-y-3">
            <h4 className="font-semibold text-slate-200">로컬 AI 모델 &amp; OCR 설정</h4>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 rounded-xl border border-slate-800 bg-slate-950/60 p-4">
              <div>
                <label className="block text-slate-400 mb-1">임베딩 백엔드</label>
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
                  className="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-slate-100"
                >
                  <option value="auto">Auto (로컬 Ollama 감지 → 내장 하이브리드)</option>
                  <option value="builtin">Builtin (초고속 다국어 512d 오프라인)</option>
                  <option value="ollama">Ollama (BGE-M3 등 로컬/RTX4070 서버)</option>
                  <option value="sentence_transformers">Sentence-Transformers (로컬 모델)</option>
                </select>
              </div>
              <div>
                <label className="block text-slate-400 mb-1">Local LLM 백엔드</label>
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
                  className="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-slate-100"
                >
                  <option value="auto">Auto (로컬 Ollama → 내장 라벨러)</option>
                  <option value="builtin">Builtin (초고속 키워드 폴더명 생성)</option>
                  <option value="ollama">Ollama (Qwen3 4B/8B)</option>
                </select>
              </div>
              <div>
                <label className="block text-slate-400 mb-1">Ollama 서버 주소 (로컬/Tailscale)</label>
                <input
                  value={draft.ai.ollama_base_url}
                  onChange={(e) =>
                    setDraft({ ...draft, ai: { ...draft.ai, ollama_base_url: e.target.value } })
                  }
                  className="w-full rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 font-mono text-slate-100"
                />
              </div>
              <div>
                <label className="block text-slate-400 mb-1">임베딩 / LLM 모델명</label>
                <div className="flex gap-1.5">
                  <input
                    value={draft.ai.embedding_model}
                    onChange={(e) =>
                      setDraft({ ...draft, ai: { ...draft.ai, embedding_model: e.target.value } })
                    }
                    placeholder="bge-m3"
                    className="w-1/2 rounded-lg border border-slate-700 bg-slate-900 px-2 py-1.5 font-mono text-slate-100"
                  />
                  <input
                    value={draft.ai.llm_model}
                    onChange={(e) =>
                      setDraft({ ...draft, ai: { ...draft.ai, llm_model: e.target.value } })
                    }
                    placeholder="qwen3:4b"
                    className="w-1/2 rounded-lg border border-slate-700 bg-slate-900 px-2 py-1.5 font-mono text-slate-100"
                  />
                </div>
              </div>
              <label className="sm:col-span-2 flex items-center gap-2 text-slate-300 cursor-pointer pt-1">
                <input
                  type="checkbox"
                  checked={draft.enable_filename_standardization}
                  onChange={(e) =>
                    setDraft({ ...draft, enable_filename_standardization: e.target.checked })
                  }
                  className="rounded border-slate-600 bg-slate-900 text-indigo-500"
                />
                파일명 자동 표준화 추천을 기본 활성화 (날짜·버전 근거가 확인될 때만 삽입)
              </label>
            </div>
          </section>

          {/* 안전장치 정책 */}
          <section className="space-y-3">
            <h4 className="font-semibold text-slate-200 flex items-center gap-1.5">
              <Shield className="w-3.5 h-3.5 text-emerald-400" /> 개발자 PC 안전장치 정책
            </h4>
            <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-950/60 p-4">
              {(
                [
                  ['protect_git_repos', '.git 포함 프로젝트 내부 파일 이동 금지'],
                  ['exclude_sensitive_content', '.env, 인증키(.pem/.key), 인증서 내용 분석 제외'],
                  ['protect_sync_folders', 'OneDrive / Google Drive / Dropbox / iCloud 기본 읽기 전용'],
                  ['dry_run_default', '최초 실행 시 Dry Run 미리보기 기본 적용'],
                ] as const
              ).map(([key, label]) => (
                <label key={key} className="flex items-center gap-2 text-slate-300 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={draft.safety[key]}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        safety: { ...draft.safety, [key]: e.target.checked },
                      })
                    }
                    className="rounded border-slate-600 bg-slate-900 text-emerald-500"
                  />
                  {label}
                </label>
              ))}
              <div className="pt-1 text-[11px] text-emerald-400/90">
                • 외부 AI API 호출 기본 비활성화 · 원본 자동 삭제 영구 금지 · 파일 덮어쓰기 금지
              </div>
            </div>
          </section>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-800 px-5 py-3.5 bg-slate-900/90">
          <button
            onClick={onClose}
            className="rounded-lg px-4 py-2 text-xs text-slate-400 hover:text-white"
          >
            취소
          </button>
          <button
            disabled={saving}
            onClick={handleSave}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
          >
            <Save className="w-3.5 h-3.5" /> {saving ? '저장 중...' : '설정 저장'}
          </button>
        </div>
      </div>
    </div>
  )
}
